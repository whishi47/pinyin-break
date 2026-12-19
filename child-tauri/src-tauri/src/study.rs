use super::*;
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
};
const SS_BLACKRECT: u32 = 4;

/// 学习窗口的 HWND 和 Media Foundation 播放器必须始终在创建它们的主线程操作。
#[derive(Default)]
struct Display {
    active: bool,
    screens: Vec<(i32, i32, i32, i32)>,
    masks: Vec<HWND>,
    surface: HWND,
    fullscreen: bool,
    player: Option<media::Video>,
    last: Value,
    error: bool,
}

thread_local! { static DISPLAY: RefCell<Display> = RefCell::new(Display::default()); }

impl Display {
    unsafe fn clear(&mut self) {
        self.player.take();
        if !self.surface.is_null() {
            DestroyWindow(self.surface);
        }
        for mask in self.masks.drain(..) {
            DestroyWindow(mask);
        }
        *self = Self::default();
    }

    unsafe fn layout(&mut self, w: &WebviewWindow, owner: HWND) -> Result<()> {
        let mut screens = Vec::new();
        for monitor in w.available_monitors()? {
            let p = monitor.position();
            let size = monitor.size();
            screens.push((p.x, p.y, size.width as i32, size.height as i32));
        }
        ensure!(!screens.is_empty(), "未检测到显示器");
        // Windows 虚拟桌面的原点始终是主显示器左上角。
        screens.sort_by_key(|(x, y, ..)| (*x != 0 || *y != 0, *x, *y));
        if self.screens == screens && self.active {
            return Ok(());
        }
        self.clear();
        self.active = true;
        for &(x, y, width, height) in &screens {
            if x == 0 && y == 0 {
                SetWindowPos(owner, HWND_TOPMOST, x, y, width, height, SWP_SHOWWINDOW);
            } else {
                let mask = CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                    native::wide("STATIC").as_ptr(),
                    null(),
                    WS_POPUP | WS_VISIBLE | SS_BLACKRECT,
                    x,
                    y,
                    width,
                    height,
                    owner,
                    null_mut(),
                    null_mut(),
                    null(),
                );
                if !mask.is_null() {
                    self.masks.push(mask);
                }
            }
        }
        self.screens = screens;
        w.show()?;
        w.set_focus()?;
        Ok(())
    }

    unsafe fn protect(&self, owner: HWND) {
        if IsIconic(owner) != 0 || IsWindowVisible(owner) == 0 {
            ShowWindow(owner, SW_RESTORE);
        }
        if GetForegroundWindow() != owner {
            for h in self.masks.iter().copied().chain([owner]) {
                SetWindowPos(
                    h,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            SetForegroundWindow(owner);
        }
    }

    fn surface_rect(&self, fullscreen: bool) -> (i32, i32, i32, i32) {
        let (x, y, width, height) = self.screens[0];
        if fullscreen {
            // 底部预留紧凑控制条，确保退出全屏、音量调节与家长解锁始终可见且可点击。
            let bar = (height * 9 / 100).clamp(68, 96);
            (x, y, width, (height - bar).max(200))
        } else {
            (
                x + width / 12,
                y + height * 14 / 100,
                width * 5 / 6,
                height * 66 / 100,
            )
        }
    }

    unsafe fn playback(&mut self, e: &mut Engine, owner: HWND) -> Result<Value> {
        let s = &mut e.s;
        let volume = if s.video_volume_percent == 0 {
            80
        } else {
            s.video_volume_percent.clamp(10, 100)
        };
        if self.player.is_none() {
            let (sx, sy, sw, sh) = self.surface_rect(e.video_fullscreen);
            // 独立的从属窗口避免 WebView2 的合成层覆盖原生视频。
            self.surface = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                native::wide("STATIC").as_ptr(),
                null(),
                WS_POPUP | SS_BLACKRECT,
                sx,
                sy,
                sw,
                sh,
                owner,
                null_mut(),
                null_mut(),
                null(),
            );
            ensure!(!self.surface.is_null(), "无法创建视频画面");
            self.fullscreen = e.video_fullscreen;
            let mut player = media::Video::start(
                windows::Win32::Foundation::HWND(self.surface),
                &s.active_video,
                s.video_position_milliseconds,
            )?;
            let _ = player.set_volume(volume);
            self.player = Some(player);
        } else if self.fullscreen != e.video_fullscreen {
            let (sx, sy, sw, sh) = self.surface_rect(e.video_fullscreen);
            SetWindowPos(
                self.surface,
                HWND_TOPMOST,
                sx,
                sy,
                sw,
                sh,
                SWP_NOACTIVATE,
            );
            self.fullscreen = e.video_fullscreen;
            if let Some(v) = &self.player {
                v.update_video();
            }
        }
        let v = self.player.as_mut().unwrap();
        if volume != v.volume_percent {
            let _ = v.set_volume(volume);
        }
        if e.pending_audio_reconnect {
            e.pending_audio_reconnect = false;
            let _ = v.reconnect_audio(s.video_position_milliseconds);
        }
        if e.pending_rewind_ms > 0 {
            let delta = std::mem::take(&mut e.pending_rewind_ms);
            if v.rewind(delta, &mut s.video_position_milliseconds).is_ok() {
                e.dirty = true;
            }
        }
        let before = s.video_position_milliseconds;
        let grace_ms = s.settings.face_grace_ms();
        if v.tick(!e.emergency, grace_ms, &mut s.video_position_milliseconds)? {
            s.video_ended();
            e.celebrate_until = Some(Instant::now() + Duration::from_millis(1800));
            return Ok(Value::Null);
        }
        e.dirty |= before != s.video_position_milliseconds;
        let rate = match s.video_rate_percent {
            125 => 125,
            150 => 150,
            _ => 100,
        };
        if v.duration > 0 && rate != v.rate_percent {
            if v.set_rate(rate).is_err() {
                s.video_rate_percent = v.rate_percent;
                e.dirty = true;
            }
        }
        ShowWindow(
            self.surface,
            if v.playing && !e.emergency {
                SW_SHOWNA
            } else {
                SW_HIDE
            },
        );
        Ok(
            json!({"playing":v.playing,"state":if v.playing{"playing"}else{v.state_kind},
            "message":if v.playing{"已检测到人脸"}else{v.message},
            "duration":v.duration,"position":s.video_position_milliseconds,"rate":rate,
            "volume":v.volume_percent,"fullscreen":e.video_fullscreen}),
        )
    }
}

fn question(s: &Session) -> Value {
    if !s.practice_required {
        return Value::Null;
    }
    let mut q = json!({"mode":s.active_lesson,"done":s.completed_syllables,"total":s.settings.practice_length,
        "subject":model::SUBJECTS.iter().find(|(id,_)|*id==s.active_subject).map(|x|x.1)});
    match s.active_lesson.as_str() {
        "Typing" => {
            if let Some((line, index)) = s.current() {
                q["text"] = json!(line.text);
                q["index"] = json!(index);
                q["pinyin"] = json!(line.answer.is_empty());
                if line.answer.is_empty() {
                    q["sounds"] = json!(line.pinyin.split_whitespace().collect::<Vec<_>>());
                }
            }
        }
        "Choice" => {
            if let Some((number, total, l)) = s.current_article() {
                q["article"] =
                    json!({"number":number,"total":total,"title":l.title,"text":l.article});
            }
            if let Some(item) = s.current_choice() {
                q["text"] = json!(item.prompt);
                q["options"] = json!(item.options);
            }
            q["reading"] = json!(s.reading_article);
            q["total"] = json!(s.choice_target);
            q["wrong"] = json!(s.wrong_attempts);
            q["added"] = json!(s.penalty_added);
        }
        "Video" => q["text"] = json!(s.settings.video_name(&s.active_video)),
        _ => {}
    }
    q
}

pub(super) fn render(e: &mut Engine, app: &AppHandle) {
    DISPLAY.with_borrow_mut(|display| unsafe {
        let celebrating = e.celebrate_until.is_some_and(|t| Instant::now() < t);
        if !celebrating && e.celebrate_until.is_some() {
            e.celebrate_until = None;
        }
        if !display.active && !e.s.practice_required && !celebrating {
            return;
        }
        let w = app.get_webview_window("lesson").unwrap();
        if e.s.practice_required {
            e.celebrate_until = None;
            if !display.active {
                e.panel = None;
                e.emergency = false;
                e.video_fullscreen = false;
                e.pending_rewind_ms = 0;
                e.pending_audio_reconnect = false;
                e.playing = false;
                let _ = app.get_webview_window("main").unwrap().hide();
                let _ = app.emit_to("main", "panel-close", ());
                let _ = e.persist();
            }
            let owner = w.hwnd().unwrap().0;
            if display.layout(&w, owner).is_err() {
                return;
            }
            display.protect(owner);
            let mut q = question(&e.s);
            if e.s.active_lesson == "Video" {
                let video = if display.error {
                    None
                } else {
                    display.playback(e, owner).ok()
                };
                if video.is_none() {
                    display.error = true;
                    display.player.take();
                    if !display.surface.is_null() {
                        ShowWindow(display.surface, SW_HIDE);
                    }
                }
                q["video"] = video
                    .unwrap_or_else(|| json!({"state":"error","message":"视频打开失败，请家长检查文件或解锁"}));
            }
            q["saveError"] = json!(e.saving_failed);
            if q != display.last {
                let _ = w.emit("study", &q);
                display.last = q;
            }
        }
        if !e.s.practice_required {
            if e.celebrate_until.is_some_and(|t| Instant::now() < t) {
                // 正常完成任务时立刻释放摄像头和视频画面，展示 1.8 秒鼓励小动画后再自动关闭。
                display.player.take();
                if !display.surface.is_null() {
                    ShowWindow(display.surface, SW_HIDE);
                }
                let q = json!({"mode": "Done"});
                if q != display.last {
                    let _ = w.emit("study", &q);
                    display.last = q;
                    let _ = e.persist();
                }
                return;
            }
            e.celebrate_until = None;
            e.video_fullscreen = false;
            display.clear();
            let _ = w.hide();
            let _ = w.emit("study", Value::Null);
            let _ = e.persist();
        }
    });
}

#[tauri::command]
pub fn lesson(window: WebviewWindow, action: String, value: Value) -> Response {
    with_engine(window.app_handle(), |e| -> Result<Value> {
        ensure!(window.label() == "lesson", "请使用学习窗口");
        if action == "read" {
            if !e.s.practice_required && e.celebrate_until.is_some_and(|t| Instant::now() < t) {
                return Ok(json!({"mode": "Done"}));
            }
            return Ok(question(&e.s));
        }
        if action == "dismissDone" {
            e.celebrate_until = None;
            return Ok(json!({"message": "", "correct": true, "question": Value::Null}));
        }
        ensure!(e.s.practice_required, "本轮已完成");
        let mut message = String::new();
        let mut correct = true;
        match action.as_str() {
            "emergency" => e.emergency = value.as_bool().context("状态无效")?,
            "unlock" => {
                e.verify(value.as_str().context("请输入 PIN")?)?;
                e.celebrate_until = None;
                e.s.finish();
            }
            "answer" if e.s.active_lesson == "Typing" => {
                let raw = value.as_str().context("请输入答案")?.trim();
                correct = e.s.submit(raw);
                if correct && !e.s.practice_required {
                    e.celebrate_until = Some(Instant::now() + Duration::from_millis(1800));
                }
                message = if correct {
                    "答对了，继续加油！".into()
                } else {
                    format!("「{raw}」不对哦，再想一想试一次吧")
                };
            }
            "begin" if e.s.active_lesson == "Choice" => e.s.reading_article = false,
            "choose" if e.s.active_lesson == "Choice" => {
                let index = value.as_u64().filter(|n| *n < 4).context("请选择答案")?;
                let outcome = e.s.submit_choice(index as usize).context("请先阅读本课")?;
                use model::ChoiceOutcome::*;
                correct = matches!(outcome, Correct | Completed);
                if matches!(outcome, Completed) {
                    e.celebrate_until = Some(Instant::now() + Duration::from_millis(1800));
                }
                message = match outcome {
                    WrongPenaltyAdded => "累计答错 3 次，追加 1 题。错题稍后再练".into(),
                    WrongRequeued => "这道题稍后再练，可以回顾左侧短文".into(),
                    _ => "答对了！".into(),
                };
            }
            "rate" if e.s.active_lesson == "Video" => {
                e.s.video_rate_percent = value
                    .as_u64()
                    .filter(|v| matches!(v, 100 | 125 | 150))
                    .context("倍速无效")? as u32;
            }
            "volume" if e.s.active_lesson == "Video" => {
                e.s.video_volume_percent = value
                    .as_u64()
                    .context("音量无效")?
                    .clamp(10, 100) as u32;
            }
            "fullscreen" if e.s.active_lesson == "Video" => {
                e.video_fullscreen = value.as_bool().context("全屏状态无效")?;
            }
            "rewind" if e.s.active_lesson == "Video" => {
                e.pending_rewind_ms = value.as_u64().unwrap_or(10_000).clamp(1_000, 30_000);
            }
            "reconnectAudio" if e.s.active_lesson == "Video" => {
                e.pending_audio_reconnect = true;
            }
            _ => anyhow::bail!("当前任务不支持该操作"),
        }
        if !matches!(
            action.as_str(),
            "emergency" | "fullscreen" | "rewind" | "reconnectAudio"
        ) {
            e.persist()?;
        }
        let next_q = if !e.s.practice_required && e.celebrate_until.is_some() {
            json!({"mode": "Done"})
        } else {
            question(&e.s)
        };
        Ok(json!({"message":message,"correct":correct,"question":next_q}))
    })
    .map_err(|err| err.to_string())
}
