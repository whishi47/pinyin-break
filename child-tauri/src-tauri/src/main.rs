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
    tracker: native::GameTracker,
    dirty: bool,
    last: Instant,
    saved: Instant,
    remote: sync::Remote,
    emergency: bool,
    video_fullscreen: bool,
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
            tracker: native::GameTracker::new(),
            dirty: false,
            last: now,
            saved: now,
            remote: sync::Remote::new(),
            emergency: false,
            video_fullscreen: false,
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
