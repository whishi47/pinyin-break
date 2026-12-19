#![windows_subsystem = "windows"]

#[path = "../../../src/cloud.rs"]
#[allow(dead_code)]
mod cloud;
#[path = "../../../src/media.rs"]
mod media;
#[path = "../../../src/model.rs"]
mod model;
#[path = "../../../src/native.rs"]
mod native;
mod panel;
mod study;
mod sync;

use anyhow::{ensure, Context, Result};
use model::Session;
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, WebviewWindow,
};
use windows_sys::Win32::{
    Foundation::*, System::Threading::CreateMutexW, UI::WindowsAndMessaging::*,
};

type Response = Result<Value, String>;
type Shared = Mutex<Engine>;

/// 仅 Rust 持有授权状态、配对凭据及题目答案。
struct Engine {
    s: Session,
    dir: PathBuf,
    panel: Option<panel::Draft>,
    quitting: bool,
    saving_failed: bool,
    playing: bool,
    active_game: Option<String>,
    fg_app: Option<native::OpenAppInfo>,
    tracker: native::GameTracker,
    dirty: bool,
    last: Instant,
    saved: Instant,
    remote: sync::Remote,
    emergency: bool,
    video_fullscreen: bool,
    pending_rewind_ms: u64,
    pending_audio_reconnect: bool,
    celebrate_until: Option<Instant>,
    notice_until: Option<Instant>,
    warned_two_min: bool,
    warned_thirty_sec: bool,
    failures: u32,
    retry: Instant,
}

impl Engine {
    fn load() -> Result<Self> {
        let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("缺少用户目录")?)
            .join("PinyinBreak/Data");
        let s = Session::load(&dir)?;
        let now = Instant::now();
        Ok(Self {
            s,
            dir,
            panel: None,
            quitting: false,
            saving_failed: false,
            playing: false,
            active_game: None,
            fg_app: None,
            tracker: native::GameTracker::new(),
            dirty: false,
            last: now,
            saved: now,
            remote: sync::Remote::new(),
            emergency: false,
            video_fullscreen: false,
            pending_rewind_ms: 0,
            pending_audio_reconnect: false,
            celebrate_until: None,
            notice_until: None,
            warned_two_min: false,
            warned_thirty_sec: false,
            failures: 0,
            retry: now,
        })
    }

    fn persist(&mut self) -> Result<()> {
        self.saved = Instant::now();
        let result = self.s.save(&self.dir);
        self.saving_failed = result.is_err();
        self.dirty = self.saving_failed;
        result.context("无法保存学习进度，请检查磁盘空间与目录权限")
    }

    fn verify(&mut self, pin: &str) -> Result<()> {
        ensure!(Instant::now() >= self.retry, "尝试次数过多，请稍后重试");
        if !self.s.settings.valid(pin) {
            self.failures += 1;
            if self.failures >= 5 {
                self.retry = Instant::now() + Duration::from_secs(30);
            }
            anyhow::bail!("家长 PIN 有误");
        }
        self.failures = 0;
        Ok(())
    }

    fn update_notice(&mut self, app: &AppHandle) {
        let Some(notice) = app.get_webview_window("notice") else {
            return;
        };
        if self.s.practice_required || self.s.round_milliseconds < 5_000 {
            self.warned_two_min = false;
            self.warned_thirty_sec = false;
        }
        if self.s.practice_required {
            if self.notice_until.take().is_some() {
                let _ = notice.hide();
            }
            return;
        }
        if self.playing && self.s.settings.enabled && !self.s.settings.pin_hash.is_empty() {
            let limit_ms = self.s.settings.limit_minutes.saturating_mul(60_000);
            let remaining = limit_ms.saturating_sub(self.s.round_milliseconds);
            let mut prompt: Option<(&str, &str)> = None;
            if self.s.settings.limit_minutes >= 2
                && remaining <= 30_000
                && remaining > 2_000
                && !self.warned_thirty_sec
            {
                self.warned_thirty_sec = true;
                self.warned_two_min = true;
                prompt = Some(("还有 30 秒进入学习时间", "请准备保存进度，等会儿就能继续玩啦～"));
            } else if self.s.settings.limit_minutes >= 5
                && remaining <= 120_000
                && remaining > 35_000
                && !self.warned_two_min
            {
                self.warned_two_min = true;
                prompt = Some(("本轮游戏还剩 2 分钟", "可以开始准备收尾啦，时间到后轻松学一会儿～"));
            }
            if let Some((title, body)) = prompt {
                let _ = notice.emit("notice", json!({"title": title, "body": body}));
                if let Ok(hwnd) = notice.hwnd() {
                    unsafe {
                        let (mut px, mut py, mut pw, mut ph) = (0, 0, 1280, 720);
                        if let Ok(monitors) = notice.available_monitors() {
                            if let Some(m) = monitors
                                .iter()
                                .find(|m| m.position().x == 0 && m.position().y == 0)
                                .or_else(|| monitors.first())
                            {
                                px = m.position().x;
                                py = m.position().y;
                                pw = m.size().width as i32;
                                ph = m.size().height as i32;
                            }
                        }
                        let w_px = (pw * 22 / 100).clamp(340, 460);
                        let h_px = (ph * 10 / 100).clamp(84, 112);
                        let margin_x = 24;
                        let margin_y = 68;
                        let ex = GetWindowLongW(hwnd.0, GWL_EXSTYLE);
                        SetWindowLongW(
                            hwnd.0,
                            GWL_EXSTYLE,
                            ex | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as i32,
                        );
                        SetWindowPos(
                            hwnd.0,
                            HWND_TOPMOST,
                            px + pw - w_px - margin_x,
                            py + ph - h_px - margin_y,
                            w_px,
                            h_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                        ShowWindow(hwnd.0, SW_SHOWNOACTIVATE);
                    }
                }
                self.notice_until = Some(Instant::now() + Duration::from_secs(7));
            }
        }
        if self.notice_until.is_some_and(|t| Instant::now() >= t) {
            self.notice_until = None;
            let _ = notice.hide();
        }
    }

    fn tick(&mut self, app: &AppHandle) {
        let now = Instant::now();
        let ms = (now - self.last).as_millis() as u64;
        self.last = now;
        // 睡眠或调试暂停时间不计入游戏。
        if self.playing && !self.s.practice_required && ms <= 2000 {
            self.s.record(ms);
            self.dirty = true;
        }
        let fg = unsafe { GetForegroundWindow() };
        self.fg_app = unsafe { native::window_app_info(fg) };
        let matched = unsafe { self.tracker.match_foreground(fg, &self.s.settings) };
        let game = matched.is_some();
        self.playing = game && !self.s.practice_required;
        self.active_game = if self.playing { matched } else { None };
        self.sync(app);
        if self.s.due() {
            self.s.start();
        }
        if self.s.practice_required && game {
            unsafe {
                ShowWindowAsync(fg, SW_MINIMIZE);
            }
        }
        self.update_notice(app);
        study::render(self, app);
        if self.dirty && self.saved.elapsed().as_secs() >= 2 {
            let _ = self.persist();
        }
    }

    fn guard(&self, window: &WebviewWindow) -> Result<()> {
        ensure!(
            window.label() == "main" && self.panel.is_some() && !self.s.practice_required,
            "请重新验证家长身份"
        );
        Ok(())
    }
}

fn with_engine<T>(app: &AppHandle, action: impl FnOnce(&mut Engine) -> T) -> T {
    let state = app.state::<Shared>();
    let mut engine = state.lock().expect("应用状态异常");
    action(&mut engine)
}

fn open(app: &AppHandle, quit: bool) {
    let allowed = with_engine(app, |e| {
        if e.s.practice_required {
            return false;
        }
        if quit && e.s.settings.pin_hash.is_empty() {
            app.exit(0);
            return false;
        }
        e.quitting = quit;
        e.panel = None;
        true
    });
    if allowed {
        let w = app.get_webview_window("main").unwrap();
        let _ = w.emit("panel-open", ());
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn run() -> Result<()> {
    // 与 2.x 共用互斥量，避免两个版本交替写入同一 XML。
    unsafe {
        let handle = CreateMutexW(
            std::ptr::null(),
            0,
            native::wide(r"Local\PinyinBreak_053c1d").as_ptr(),
        );
        ensure!(
            !handle.is_null() && GetLastError() != ERROR_ALREADY_EXISTS,
            "学习端已在运行，请从通知区打开。"
        );
    }
    let engine = Engine::load()?;
    let first = engine.s.settings.pin_hash.is_empty() || std::env::args().any(|a| a == "/settings");
    tauri::Builder::default()
        .manage(Mutex::new(engine))
        .invoke_handler(tauri::generate_handler![
            panel::auth,
            panel::settings,
            panel::pick,
            panel::connection,
            panel::release,
            panel::check_update,
            study::lesson
        ])
        .on_window_event(|w, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if w.label() == "main" {
                    with_engine(w.app_handle(), |e| e.panel = None);
                    let _ = w.hide();
                    let _ = w.emit("panel-close", ());
                }
            }
        })
        .setup(move |app| {
            let settings = MenuItem::with_id(app, "settings", "打开家长设置", true, None::<&str>)?;
            let exit = MenuItem::with_id(app, "exit", "退出", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&settings, &exit])?;
            TrayIconBuilder::with_id("child")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("学习端")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| open(app, event.id.as_ref() == "exit"))
                .on_tray_icon_event(|tray, event| {
                    if matches!(
                        event,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        }
                    ) {
                        open(tray.app_handle(), false);
                    }
                })
                .build(app)?;
            if first {
                open(app.handle(), false);
            }
            let app = app.handle().clone();
            std::thread::spawn(move || loop {
                let handle = app.clone();
                if app
                    .run_on_main_thread(move || with_engine(&handle, |e| e.tick(&handle)))
                    .is_err()
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(200));
            });
            Ok(())
        })
        .build(tauri::generate_context!())?
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                with_engine(app, |e| {
                    if e.dirty {
                        let _ = e.persist();
                    }
                })
            }
        });
    Ok(())
}

fn main() {
    if let Err(err) = run() {
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                native::wide(&err.to_string()).as_ptr(),
                native::wide("学习端").as_ptr(),
                MB_ICONERROR,
            );
        }
    }
}
