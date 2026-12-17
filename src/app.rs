use super::*;
use paint::*;
use settings::ERROR;
use settings::*;
use windows::Win32::System::WinRT::*;
use windows_sys::Win32::UI::Controls::EM_SETREADONLY;
const TRAY: u32 = WM_APP + 1;
const OPEN: usize = 301;
const QUIT: usize = 302;
type Event = (HWND, u32, usize, isize);
thread_local! {static QUEUE:RefCell<VecDeque<Event>>=const{RefCell::new(VecDeque::new())};}
unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_ERASEBKGND => return 1,
        WM_DRAWITEM => {
            use windows_sys::Win32::UI::Controls::{
                DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED, ODT_BUTTON,
            };
            let button = &*(l as *const DRAWITEMSTRUCT);
            if button.CtlType != ODT_BUTTON {
                return DefWindowProcW(h, m, w, l);
            }
            let width = button.rcItem.right;
            let height = button.rcItem.bottom;
            let id = button.CtlID as usize;
            let nav = matches!(id, DEVICE | TIME | LESSON | CHAPTERS | LIBRARY);
            let active =
                (nav || matches!(
                    id,
                    TYPE_ONLY | WATCH | MIXED_TASK | SUBJECT_FIRST..=SUBJECT_LAST
                )) && GetWindowLongPtrW(button.hwndItem, GWLP_USERDATA) != 0;
            let primary = matches!(id, SAVE | UNLOCK | CONNECT) || active;
            let selected = button.itemState & ODS_SELECTED != 0;
            let background = if nav && !active && !selected {
                SKY
            } else {
                match (primary, selected) {
                    (true, true) => 0x095c53,
                    (true, false) => BLUE,
                    (false, true) => 0xcee7e0,
                    _ => 0xe9f4ef,
                }
            };
            let c = Canvas {
                dc: button.hDC,
                x: 0,
                y: 0,
                scale: height as f32 / if nav { 48.0 } else { 42.0 },
            };
            let logical = (width as f32 / c.scale) as i32;
            let line = if nav { 48 } else { 42 };
            c.box_at(0, 0, logical, line, 0, if nav { SKY } else { WHITE });
            if button.itemState & ODS_FOCUS != 0 {
                c.box_at(0, 0, logical, line, 13, 0x75beae)
            }
            c.box_at(1, 1, logical - 2, line - 2, 12, background);
            let ink = if primary { WHITE } else { NAVY };
            if nav {
                c.nav_icon(id, ink);
                c.left(&caption(button.hwndItem), 55, 0, 145, line, 17, ink, active);
            } else {
                c.text(
                    &caption(button.hwndItem),
                    0,
                    0,
                    logical,
                    line,
                    16,
                    ink,
                    true,
                );
            }
            return 1;
        }
        WM_PAINT => {
            ValidateRect(h, null());
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            SetTextColor(
                w as _,
                rgb(if GetDlgCtrlID(l as _) == ERROR as i32 {
                    0xb43c3c
                } else {
                    NAVY
                }),
            );
            SetBkColor(w as _, rgb(WHITE));
            return GetStockObject(WHITE_BRUSH) as isize;
        }
        WM_SYSCOMMAND
            if (w as u32 & 0xfff0 == SC_MINIMIZE || w as u32 & 0xfff0 == SC_CLOSE)
                && GetWindowLongW(h, GWL_STYLE) as u32 & WS_POPUP != 0 =>
        {
            return 0
        }
        WM_CLOSE | WM_COMMAND | WM_TIMER | WM_LBUTTONDOWN | WM_KEYDOWN | WM_CHAR | TRAY
        | WM_DISPLAYCHANGE => {}
        _ => return DefWindowProcW(h, m, w, l),
    }
    QUEUE.with(|q| q.borrow_mut().push_back((h, m, w, l)));
    0
}
unsafe extern "system" fn screen(_: HMONITOR, _: HDC, r: *mut RECT, p: isize) -> i32 {
    let list = &mut *(p as *mut Vec<RECT>);
    if (*r).left == 0 && (*r).top == 0 {
        list.insert(0, *r)
    } else {
        list.push(*r)
    }
    1
}
pub(super) unsafe fn init() -> Result<HICON> {
    RoInitialize(RO_INIT_SINGLETHREADED)?;
    let instance = GetModuleHandleW(null());
    let mut icon = LoadIconW(instance, 1 as _);
    if icon.is_null() {
        icon = LoadIconW(null_mut(), IDI_APPLICATION)
    }
    let name = wide("PinyinBreak2");
    let class = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hIcon: icon,
        lpszClassName: name.as_ptr(),
        ..Default::default()
    };
    ensure!(
        RegisterClassW(&class) != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS,
        "窗口初始化失败"
    );
    Ok(icon)
}
struct Lesson {
    art: Art,
    covers: Vec<HWND>,
    typed: String,
    wrong: bool,
    hint: bool,
    choice_feedback: Option<model::ChoiceOutcome>,
    pin: bool,
    screen: HWND,
    video: Option<media::Video>,
    last_frame: (u64, bool, &'static str),
    rate_error: bool,
}
impl Lesson {
    unsafe fn new() -> Self {
        let mut list: Vec<RECT> = Vec::new();
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(screen),
            &mut list as *mut _ as isize,
        );
        let mut covers = vec![];
        for r in list {
            let h = window(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                WS_POPUP | WS_CLIPCHILDREN,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
            );
            if !h.is_null() {
                ImmAssociateContext(h, null_mut());
                ShowWindow(h, SW_SHOWNOACTIVATE);
                covers.push(h);
            }
        }
        if let Some(&h) = covers.first() {
            SetForegroundWindow(h);
            SetFocus(h);
        }
        Self {
            art: Art::load(),
            covers,
            typed: String::new(),
            wrong: false,
            hint: false,
            choice_feedback: None,
            pin: false,
            screen: null_mut(),
            video: None,
            last_frame: (0, false, ""),
            rate_error: false,
        }
    }
    unsafe fn canvas(&self) -> Canvas {
        let mut r = RECT::default();
        GetClientRect(self.covers[0], &mut r);
        Canvas::new(r.right, r.bottom, 1200, 760, null_mut())
    }
    unsafe fn setup_video(&mut self, s: &Session) {
        let r = self.canvas().rect(98, 104, 1004, 562);
        self.screen = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            null(),
            WS_CHILD | WS_VISIBLE | 4,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            self.covers[0],
            null_mut(),
            null_mut(),
            null(),
        );
        #[cfg(not(test))]
        {
            self.video = media::Video::start(
                windows::Win32::Foundation::HWND(self.screen),
                &s.active_video,
                s.video_position_milliseconds,
            )
            .ok();
        }
        #[cfg(test)]
        let _ = s;
    }
    unsafe fn paint(&self, s: &Session) {
        for (i, &h) in self.covers.iter().enumerate() {
            draw(h, (1200, 760), SKY, |c| {
                if i == 0 {
                    lesson(
                        c,
                        &self.art,
                        s,
                        &self.typed,
                        self.wrong,
                        self.hint,
                        self.choice_feedback,
                        self.video.as_ref(),
                        self.pin,
                    )
                } else {
                    c.text("请在主屏幕完成学习", 180, 300, 840, 160, 40, NAVY, true);
                }
            });
        }
    }
    unsafe fn click(&mut self, l: isize, s: &mut Session) -> bool {
        let mut save = false;
        let c = self.canvas();
        let x = ((l as i16 as i32 - c.x) as f32 / c.scale) as i32;
        let y = (((l >> 16) as i16 as i32 - c.y) as f32 / c.scale) as i32;
        if (1010..=1154).contains(&x) && (32..=78).contains(&y) {
            self.toggle()
        } else if !self.pin && s.active_lesson == "Choice" {
            if s.reading_article {
                if (420..=780).contains(&x) && (650..=708).contains(&y) {
                    s.reading_article = false;
                    save = true;
                }
            } else if (864..=998).contains(&x) && (32..=78).contains(&y) {
                s.reading_article = true;
                save = true;
            } else if (100..=1100).contains(&x) {
                for i in 0..4 {
                    let top = 284 + i as i32 * 86;
                    if (top..=top + 72).contains(&y) {
                        if let Some(outcome) = s.submit_choice(i) {
                            self.choice_feedback = Some(outcome);
                            self.wrong = matches!(
                                outcome,
                                model::ChoiceOutcome::WrongRequeued
                                    | model::ChoiceOutcome::WrongPenaltyAdded
                            );
                            save = true;
                        }
                        break;
                    }
                }
            }
        } else if !self.pin
            && s.active_lesson == "Video"
            && (708..=752).contains(&y)
            && (590..=850).contains(&x)
        {
            let index = ((x - 590) / 90).min(2);
            let percent = [100, 125, 150][index as usize];
            if let Some(video) = &mut self.video {
                self.rate_error = video.set_rate(percent).is_err();
                if self.rate_error {
                    video.message = "当前视频不支持该倍速，请选择其他速度";
                }
                if !self.rate_error {
                    s.video_rate_percent = percent
                }
            }
        } else if !self.pin
            && s.active_lesson == "Typing"
            && s.completed_syllables * 2 >= s.settings.practice_length
            && (817..=957).contains(&x)
            && (377..=435).contains(&y)
        {
            self.hint = !self.hint
        }
        SetFocus(self.covers[0]);
        if s.practice_required {
            self.paint(s)
        }
        save
    }
    unsafe fn toggle(&mut self) {
        self.pin = !self.pin;
        self.typed.clear();
        self.wrong = false;
        if !self.screen.is_null() {
            ShowWindow(self.screen, if self.pin { SW_HIDE } else { SW_SHOWNA });
        }
    }
    unsafe fn input_mode(&self, s: &Session) {
        let generic = s.current().is_some_and(|(l, _)| !l.answer.is_empty());
        for &hwnd in &self.covers {
            ImmAssociateContextEx(hwnd, null_mut(), if generic { IACE_DEFAULT } else { 0 });
        }
    }
    unsafe fn character(&mut self, value: u32, s: &Session) {
        if self.pin || !s.current().is_some_and(|(l, _)| !l.answer.is_empty()) {
            return;
        }
        if let Some(c) = char::from_u32(value) {
            if !c.is_control() && self.typed.chars().count() < 60 {
                self.typed.push(c);
                self.wrong = false;
                self.paint(s)
            }
        }
    }
    unsafe fn key(&mut self, k: u16, s: &mut Session) -> bool {
        let mut save = false;
        match k {
            VK_ESCAPE if self.pin => self.toggle(),
            VK_BACK => {
                self.typed.pop();
                self.wrong = false
            }
            VK_RETURN if self.pin => {
                if s.settings.valid(&self.typed) {
                    s.finish();
                    return true;
                }
                self.wrong = true;
                self.typed.clear();
            }
            VK_RETURN | VK_SPACE
                if !self.pin && s.active_lesson == "Choice" && s.reading_article =>
            {
                s.reading_article = false;
                save = true;
            }
            0x52 | 0x48 if !self.pin && s.active_lesson == "Choice" && !s.reading_article => {
                s.reading_article = true;
                save = true;
            }
            0x41..=0x44 | 0x31..=0x34 | 0x61..=0x64
                if !self.pin && s.active_lesson == "Choice" && !s.reading_article =>
            {
                let idx = match k {
                    0x41..=0x44 => (k - 0x41) as usize,
                    0x31..=0x34 => (k - 0x31) as usize,
                    _ => (k - 0x61) as usize,
                };
                if let Some(outcome) = s.submit_choice(idx) {
                    self.choice_feedback = Some(outcome);
                    self.wrong = matches!(
                        outcome,
                        model::ChoiceOutcome::WrongRequeued
                            | model::ChoiceOutcome::WrongPenaltyAdded
                    );
                    save = true;
                }
            }
            VK_RETURN | VK_SPACE
                if !self.pin
                    && s.active_lesson == "Typing"
                    && (k == VK_RETURN
                        || !s.current().is_some_and(|(l, _)| !l.answer.is_empty())) =>
            {
                if s.submit(&self.typed) {
                    save = true;
                    self.hint = false;
                    self.wrong = false;
                    if s.practice_required {
                        self.input_mode(s)
                    }
                } else {
                    self.wrong = true
                }
                self.typed.clear();
            }
            _ => {
                let ch = match k {
                    0x41..=0x5a
                        if !self.pin
                            && s.active_lesson == "Typing"
                            && s.current().is_some_and(|(l, _)| l.answer.is_empty()) =>
                    {
                        (k as u8).to_ascii_lowercase()
                    }
                    0x30..=0x39 if self.pin => k as u8,
                    0x60..=0x69 if self.pin => k as u8 - 0x60 + b'0',
                    _ => return false,
                };
                if self.typed.len() < if self.pin { 12 } else { 6 } {
                    self.typed.push(ch as char);
                    self.wrong = false
                }
            }
        }
        if s.practice_required {
            self.paint(s)
        }
        save
    }
    unsafe fn tick(&mut self, s: &mut Session) {
        if let Some(v) = &mut self.video {
            let rate = if matches!(s.video_rate_percent, 100 | 125 | 150) {
                s.video_rate_percent
            } else {
                100
            };
            if v.duration > 0 && v.rate_percent != rate && !self.rate_error {
                self.rate_error = v.set_rate(rate).is_err();
            }
            match v.tick(!self.pin, &mut s.video_position_milliseconds) {
                Ok(true) => {
                    s.video_ended();
                    return;
                }
                Ok(false) => {}
                Err(_) => {
                    self.video.take();
                    self.paint(s);
                    return;
                }
            }
            let frame = (s.video_position_milliseconds / 1000, v.playing, v.message);
            if frame != self.last_frame {
                self.last_frame = frame;
                self.paint(s)
            }
        }
    }
}
impl Drop for Lesson {
    fn drop(&mut self) {
        self.video.take();
        for &h in &self.covers {
            unsafe {
                DestroyWindow(h);
            }
        }
    }
}
unsafe fn matches_game(h: HWND, cfg: &Settings) -> bool {
    !h.is_null()
        && cfg.enabled
        && !cfg.pin_hash.is_empty()
        && (cfg.title_keyword.is_empty()
            || caption(h)
                .to_lowercase()
                .contains(&cfg.title_keyword.to_lowercase()))
        && process_path(h).is_some_and(|p| p.to_lowercase() == cfg.game_path.to_lowercase())
}
struct App {
    dir: PathBuf,
    s: Session,
    panel: Option<Panel>,
    lesson: Option<Lesson>,
    tray: NOTIFYICONDATAW,
    playing: bool,
    last: Instant,
    saved: Instant,
    dirty: bool,
    save_failed: bool,
    server: String,
    remote: Option<mpsc::Receiver<(String, Result<cloud::Update>)>>,
    next_sync: Instant,
    failed: bool,
    running: bool,
}
impl App {
    unsafe fn new(dir: PathBuf, icon: HICON) -> Result<Self> {
        let s = Session::load(&dir)?;
        let owner = window(WS_EX_TOOLWINDOW, WS_POPUP, 0, 0, 1, 1);
        ensure!(!owner.is_null(), "无法创建托盘窗口");
        let mut tray = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: owner,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: icon,
            ..Default::default()
        };
        let name = wide("学习休息站");
        tray.szTip[..name.len()].copy_from_slice(&name);
        Shell_NotifyIconW(NIM_ADD, &tray);
        SetTimer(owner, 1, 200, None);
        let now = Instant::now();
        Ok(Self {
            dir,
            s,
            panel: None,
            lesson: None,
            tray,
            playing: false,
            last: now,
            saved: now,
            dirty: false,
            save_failed: false,
            server: cloud::SERVER.trim().into(),
            remote: None,
            next_sync: now,
            failed: false,
            running: true,
        })
    }
    unsafe fn panel(&mut self, quit: bool) {
        if self.s.practice_required {
            return;
        }
        if let Some(p) = &self.panel {
            SetForegroundWindow(p.hwnd);
            return;
        }
        if quit && self.s.settings.pin_hash.is_empty() {
            self.running = false;
            return;
        }
        self.panel = Some(Panel::create(
            &self.s,
            !self.s.settings.pin_hash.is_empty(),
            quit,
        ));
    }
    unsafe fn commit(&mut self) -> Result<()> {
        let next = self.panel.as_ref().unwrap().read()?;
        let panel = self.panel.as_ref().unwrap();
        let mut imports = panel.imports.clone();
        if panel.bank_imported {
            let folder = self.dir.join("Outbox");
            std::fs::create_dir_all(&folder)?;
            let file = folder.join(format!("bank-{}.csv", rand::random::<u64>()));
            let mut writer = csv::Writer::from_path(&file)?;
            let pinyin = next.subject == "Pinyin";
            writer.write_record(if pinyin {
                ["汉字", "拼音"]
            } else {
                ["题目", "答案"]
            })?;
            for line in &next.question_bank.rows {
                writer
                    .write_record([&line.text, if pinyin { &line.pinyin } else { &line.answer }])?;
            }
            writer.flush()?;
            imports.push(model::UploadAsset {
                id: String::new(),
                file: file.to_string_lossy().into_owned(),
                name: format!(
                    "{}题库.csv",
                    model::SUBJECTS
                        .iter()
                        .find(|(id, _)| *id == next.subject)
                        .unwrap()
                        .1
                ),
            });
        }
        for item in imports {
            if !self
                .s
                .pending_uploads
                .iter()
                .any(|p| p.file == item.file && p.name == item.name)
            {
                self.s.pending_uploads.push(item);
            }
        }
        self.next_sync = Instant::now();
        let different = next.pairing_code != self.s.settings.pairing_code;
        let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")?
            .0;
        if next.start_with_windows {
            key.set_value(
                "PinyinBreak",
                &format!("\"{}\"", std::env::current_exe()?.display()),
            )?
        } else if let Err(e) = key.delete_value("PinyinBreak") {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(e.into());
            }
        }
        if different {
            self.s.remote_revision = 0;
            self.s.last_remote_command = 0;
            self.next_sync = Instant::now()
        }
        self.s.settings = next;
        self.s.save(&self.dir)?;
        self.panel.take();
        Ok(())
    }
    unsafe fn pair_result(&mut self) {
        let Some(p) = self.panel.as_mut() else { return };
        let Some((rx, save)) = &p.pending else { return };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err(anyhow::anyhow!("配对请求中断，请重试")),
            Ok(value) => value,
        };
        let save = *save;
        p.pending = None;
        p.set(CONNECT, "立即配对");
        SendMessageW(p.item(PAIR), EM_SETREADONLY as u32, 0, 0);
        let code = match result {
            Ok(code) => code,
            Err(e) => {
                p.set(ERROR, &e.to_string());
                return;
            }
        };
        // 单次码已被服务端消费，单独保存连接，不依赖游戏路径、PIN 或开机启动。
        let old = std::mem::replace(&mut self.s.settings.pairing_code, code.clone());
        let previous = (self.s.remote_revision, self.s.last_remote_command);
        if old != code {
            self.s.remote_revision = 0;
            self.s.last_remote_command = 0;
        }
        if self.s.save(&self.dir).is_err() {
            self.s.settings.pairing_code = old;
            (self.s.remote_revision, self.s.last_remote_command) = previous;
            p.set(
                ERROR,
                "无法保存配对，请检查本机数据目录权限后重新生成配对码",
            );
            return;
        }
        self.failed = false;
        self.next_sync = Instant::now();
        p.draft.pairing_code = code;
        p.set(PAIR, "");
        p.set(ERROR, "");
        p.switch(DEVICE);
        p.status(&self.s, false);
        if save {
            self.control(SAVE)
        } else if p.draft.pin_hash.is_empty() {
            SetFocus(p.item(PIN));
        }
    }
    unsafe fn update_result(&mut self) {
        let current_ver = env!("CARGO_PKG_VERSION");
        let default_label = format!("检查更新 v{current_ver}");
        if let Some(p) = self.panel.as_mut() {
            if let Some(rx) = &p.update_check {
                match rx.try_recv() {
                    Err(mpsc::TryRecvError::Empty) => {}
                    Err(_) => {
                        p.update_check = None;
                        p.set(CHECK_UPDATE, &default_label);
                        p.set(ERROR, "检查更新中断，请稍后重试");
                    }
                    Ok(Err(e)) => {
                        p.update_check = None;
                        p.set(CHECK_UPDATE, &default_label);
                        p.set(ERROR, &format!("检查更新失败：{e}"));
                    }
                    Ok(Ok(info)) => {
                        p.update_check = None;
                        p.set(CHECK_UPDATE, &default_label);
                        let short_sha = &info.sha256[..16.min(info.sha256.len())];
                        if !cloud::is_newer_version(&info.version, current_ver) {
                            let msg = format!(
                                "当前已是最新安全版本 v{current_ver}。\n\n已通过服务器证书指纹安全验证。\n最新校验码：{short_sha}…"
                            );
                            MessageBoxW(
                                p.hwnd,
                                wide(&msg).as_ptr(),
                                wide("学习休息站 · 检查更新").as_ptr(),
                                MB_OK | MB_ICONINFORMATION,
                            );
                        } else {
                            let size_mb = info.size as f64 / (1024.0 * 1024.0);
                            let notes = if info.notes.is_empty() {
                                "包含安全优化与体验改进。"
                            } else {
                                info.notes.as_str()
                            };
                            let msg = format!(
                                "发现新的安全版本：v{}（当前 v{current_ver}）\n\n更新说明：{notes}\n安装包大小：{size_mb:.2} MB\nSHA-256：{short_sha}…\n\n是否立即下载并自动更新？（将强制校验 SHA-256 完整性，并保留现有配对和设置）",
                                info.version
                            );
                            if MessageBoxW(
                                p.hwnd,
                                wide(&msg).as_ptr(),
                                wide("发现新版本 · 学习休息站").as_ptr(),
                                MB_YESNO | MB_ICONINFORMATION,
                            ) == IDYES
                            {
                                p.set(CHECK_UPDATE, "正在下载更新…");
                                p.set(ERROR, "正在从安全通道下载并校验新版安装包…");
                                let (tx, rx) = mpsc::channel();
                                p.update_download = Some(rx);
                                let server = self.server.clone();
                                std::thread::spawn(move || {
                                    let _ = tx.send(cloud::download_release(&server, &info));
                                });
                            }
                        }
                    }
                }
            }
        }
        let downloaded = if let Some(p) = self.panel.as_mut() {
            if let Some(rx) = &p.update_download {
                match rx.try_recv() {
                    Err(mpsc::TryRecvError::Empty) => None,
                    Err(_) => {
                        p.update_download = None;
                        p.set(CHECK_UPDATE, &default_label);
                        p.set(ERROR, "下载更新中断，请重试");
                        None
                    }
                    Ok(Err(e)) => {
                        p.update_download = None;
                        p.set(CHECK_UPDATE, &default_label);
                        p.set(ERROR, &format!("更新失败：{e}"));
                        None
                    }
                    Ok(Ok(path)) => {
                        p.update_download = None;
                        Some(path)
                    }
                }
            } else {
                None
            }
        } else {
            None
        };
        if let Some(exe_path) = downloaded {
            self.persist();
            match std::process::Command::new(&exe_path).arg("/silent").spawn() {
                Ok(_) => {
                    self.panel.take();
                    self.running = false;
                }
                Err(e) => {
                    if let Some(p) = self.panel.as_mut() {
                        p.set(CHECK_UPDATE, &default_label);
                        p.set(ERROR, &format!("启动安装程序失败：{e}"));
                    }
                }
            }
        }
    }
    unsafe fn control(&mut self, id: usize) {
        let Some(panel) = self.panel.as_mut() else {
            return;
        };
        if panel.pending.is_some() {
            return;
        }
        if !panel.auth && id == CHECK_UPDATE {
            if panel.update_check.is_some() || panel.update_download.is_some() {
                return;
            }
            panel.set(ERROR, "");
            panel.set(CHECK_UPDATE, "正在检查…");
            let (tx, rx) = mpsc::channel();
            panel.update_check = Some(rx);
            let server = self.server.clone();
            std::thread::spawn(move || {
                let _ = tx.send(cloud::check_release(&server));
            });
            return;
        }
        if !panel.auth && (id == CONNECT || (id == SAVE && !panel.get(PAIR).trim().is_empty())) {
            let value = panel.get(PAIR);
            panel.switch(DEVICE);
            panel.set(ERROR, "");
            if value.trim().is_empty() {
                panel.set(ERROR, "请输入后台生成的 8 位配对码");
                return;
            }
            panel.set(CONNECT, "正在连接…");
            SendMessageW(panel.item(PAIR), EM_SETREADONLY as u32, 1, 0);
            let (tx, rx) = mpsc::channel();
            panel.pending = Some((rx, id == SAVE));
            let server = self.server.clone();
            std::thread::spawn(move || {
                let _ = tx.send(cloud::connect(&server, &value));
            });
            return;
        }
        match id {
            CANCEL => {
                self.panel.take();
            }
            UNLOCK if panel.auth => {
                if self.s.settings.valid(&panel.get(AUTH)) {
                    let quit = panel.quit;
                    self.panel.take();
                    if quit {
                        self.running = false
                    } else {
                        self.panel = Some(Panel::create(&self.s, false, false))
                    }
                } else {
                    panel.set(AUTH, "");
                    panel.set(ERROR, "PIN 有误，请重试")
                }
            }
            SAVE if !panel.auth => {
                panel.set(ERROR, "正在保存…");
                if let Err(e) = self.commit() {
                    if let Some(p) = &self.panel {
                        p.set(ERROR, &e.to_string())
                    }
                }
            }
            _ if !panel.auth => {
                panel.set(ERROR, "");
                if let Err(e) = panel.action(id) {
                    panel.set(ERROR, &e.to_string())
                }
            }
            _ => {}
        }
    }
    fn apply(&mut self, update: cloud::Update) {
        for uploaded in &update.uploaded {
            if let Some(shared) = update.library.iter().find(|asset| asset.id == uploaded.id) {
                for file in &mut self.s.settings.video_paths.files {
                    if *file == uploaded.file {
                        *file = shared.file.clone();
                    }
                }
                for chapter in &mut self.s.chapters {
                    if chapter.file == uploaded.file {
                        chapter.file = shared.file.clone();
                    }
                }
                if self.s.active_video == uploaded.file {
                    self.s.active_video = shared.file.clone();
                }
                self.s
                    .settings
                    .video_titles
                    .retain(|title| title.file != uploaded.file);
                if shared.kind == "video" {
                    self.s.settings.video_titles.push(model::VideoTitle {
                        file: shared.file.clone(),
                        name: shared.name.clone(),
                    });
                }
            }
        }
        self.s.pending_uploads.retain(|p| {
            !update
                .uploaded
                .iter()
                .any(|done| done.file == p.file && done.name == p.name)
        });
        self.s.library = update.library;
        self.s.transfer_error = update.transfer_error;
        self.dirty = true;
        if let Some(policy) = update.policy.filter(|p| {
            !self.s.practice_required && self.panel.is_none() && p.revision > self.s.remote_revision
        }) {
            let settings = &mut self.s.settings;
            settings.limit_minutes = policy.minutes;
            settings.practice_length = policy.practice_length;
            settings.lesson_mode = policy.mode;
            settings.subject = policy.subject;
            settings.selected_tasks = policy.tasks;
            settings.question_bank = policy.questions;
            settings.video_titles = policy
                .videos
                .iter()
                .zip(policy.video_names.iter())
                .map(|(file, name)| model::VideoTitle {
                    file: file.clone(),
                    name: name.clone(),
                })
                .collect();
            settings.video_paths.files = policy.videos;
            self.s.remote_revision = policy.revision;
            self.dirty = true;
        }
        if let Some(cmd) = update.command.filter(|c| {
            c.id > self.s.last_remote_command
                && c.expires > chrono::Utc::now().timestamp() as f64
                && (c.action != "start" || !self.s.settings.pin_hash.is_empty())
        }) {
            self.s.last_remote_command = cmd.id;
            if cmd.action == "release" && self.s.practice_required {
                self.s.finish()
            }
            if cmd.action == "start" {
                self.s.start()
            }
            self.dirty = true;
        }
    }
    fn sync(&mut self) {
        if let Some(rx) = &self.remote {
            match rx.try_recv() {
                Ok((code, result)) => {
                    if self.s.settings.pairing_code == code {
                        self.failed = result.is_err();
                        if let Ok(update) = result {
                            self.apply(update)
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => self.failed = true,
            }
            self.remote = None;
            self.next_sync = Instant::now() + Duration::from_secs(5)
        }
        if self.s.settings.pairing_code.is_empty() || Instant::now() < self.next_sync {
            return;
        }
        let payload = cloud::status(&self.s, self.playing);
        let code = self.s.settings.pairing_code.clone();
        let dir = self.dir.join("Remote");
        let revision = self.s.remote_revision;
        let studying = self.s.practice_required;
        let pending = self.s.pending_uploads.clone();
        let (tx, rx) = mpsc::channel();
        self.remote = Some(rx);
        std::thread::spawn(move || {
            let result = cloud::exchange(&code, &payload, &dir, revision, studying, pending);
            let _ = tx.send((code, result));
        });
    }
    unsafe fn persist(&mut self) {
        self.saved = Instant::now();
        if self.s.save(&self.dir).is_ok() {
            self.dirty = false;
            self.save_failed = false
        } else if !self.save_failed {
            self.save_failed = true;
            MessageBoxW(
                self.tray.hWnd,
                wide("无法保存学习进度，请检查磁盘空间。").as_ptr(),
                wide("学习休息站").as_ptr(),
                MB_ICONWARNING,
            );
        }
    }
    unsafe fn transition(&mut self) {
        if !self.s.practice_required {
            if self.lesson.take().is_some() {
                self.persist();
            }
            return;
        }
        if self.lesson.is_none() {
            self.panel.take();
            self.playing = false;
            self.persist();
            let fg = GetForegroundWindow();
            if matches_game(fg, &self.s.settings) {
                ShowWindowAsync(fg, SW_MINIMIZE);
            }
            let mut lesson = Lesson::new();
            lesson.input_mode(&self.s);
            if lesson.covers.is_empty() {
                return;
            }
            if self.s.active_lesson == "Video" {
                lesson.setup_video(&self.s)
            }
            lesson.paint(&self.s);
            self.lesson = Some(lesson)
        }
    }
    unsafe fn tick(&mut self) {
        let now = Instant::now();
        let ms = (now - self.last).as_millis() as u64;
        self.last = now;
        if self.playing && !self.s.practice_required && ms <= 2000 {
            self.s.record(ms);
            self.dirty = true;
        }
        let fg = GetForegroundWindow();
        self.playing = !self.s.practice_required && matches_game(fg, &self.s.settings);
        self.pair_result();
        self.update_result();
        self.sync();
        if self.s.due() {
            self.s.start()
        }
        if let Some(l) = &mut self.lesson {
            let pos = self.s.video_position_milliseconds;
            l.tick(&mut self.s);
            self.dirty |= pos != self.s.video_position_milliseconds;
            if self.s.practice_required && !l.covers.contains(&fg) {
                for &h in l.covers.iter().rev() {
                    SetWindowPos(
                        h,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
        }
        self.transition();
        if self.dirty && self.saved.elapsed().as_secs() >= 2 {
            self.persist()
        }
        if let Some(p) = &mut self.panel {
            p.status(&self.s, self.failed)
        }
        let tip = wide(&format!(
            "学习休息站  ·  今日 {}  ·  本轮 {}{}",
            clock(self.s.total()),
            clock(self.s.round_milliseconds),
            if self.failed {
                "  ·  同步失败"
            } else {
                ""
            }
        ));
        if !self.tray.szTip.starts_with(&tip) {
            self.tray.szTip[..tip.len()].copy_from_slice(&tip);
            Shell_NotifyIconW(NIM_MODIFY, &self.tray);
        }
    }
    unsafe fn handle(&mut self, (h, m, w, l): Event) {
        if m == WM_TIMER {
            self.tick();
            return;
        }
        if m == WM_DISPLAYCHANGE {
            self.lesson.take();
            self.transition();
            return;
        }
        if let Some(lesson) = &mut self.lesson {
            if !lesson.covers.contains(&h) {
                return;
            }
            match m {
                WM_PAINT => lesson.paint(&self.s),
                WM_LBUTTONDOWN if h == lesson.covers[0] => {
                    if lesson.click(l, &mut self.s) {
                        self.persist();
                        self.transition();
                    } else {
                        self.dirty = true;
                    }
                }
                WM_LBUTTONDOWN => {
                    SetForegroundWindow(lesson.covers[0]);
                }
                WM_CHAR => lesson.character(w as u32, &self.s),
                WM_KEYDOWN if l & (1 << 30) == 0 || w == VK_BACK as usize => {
                    if lesson.key(w as u16, &mut self.s) {
                        self.persist();
                        self.transition()
                    }
                }
                _ => {}
            }
            return;
        }
        if h == self.tray.hWnd && m == TRAY {
            if l as u32 == WM_LBUTTONUP {
                self.panel(false)
            }
            if l as u32 == WM_RBUTTONUP {
                let menu = CreatePopupMenu();
                AppendMenuW(menu, MF_STRING, OPEN, wide("家长设置").as_ptr());
                AppendMenuW(menu, MF_STRING, QUIT, wide("退出").as_ptr());
                let mut pt = POINT::default();
                GetCursorPos(&mut pt);
                SetForegroundWindow(h);
                let result = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                    pt.x,
                    pt.y,
                    0,
                    h,
                    null(),
                ) as usize;
                DestroyMenu(menu);
                if result == OPEN || result == QUIT {
                    self.panel(result == QUIT)
                }
            }
            return;
        }
        if let Some(p) = &self.panel {
            if h != p.hwnd {
                return;
            }
            match m {
                WM_PAINT => p.paint(),
                WM_CLOSE => self.control(CANCEL),
                WM_COMMAND if w >> 16 == 0 && w & 65535 < 200 => self.control(w & 65535),
                WM_COMMAND if w & 65535 == PICK && w >> 16 == CBN_CLOSEUP as usize => {
                    self.control(PICK)
                }
                _ => {}
            }
        }
    }
}
impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            if self.dirty {
                self.persist()
            }
            Shell_NotifyIconW(NIM_DELETE, &self.tray);
            DestroyWindow(self.tray.hWnd);
        }
    }
}
pub unsafe fn run() -> Result<()> {
    let mutex = CreateMutexW(null(), 0, wide(r"Local\PinyinBreak_053c1d").as_ptr());
    ensure!(
        !mutex.is_null() && GetLastError() != ERROR_ALREADY_EXISTS,
        "学习休息站已在运行，请从通知区打开。"
    );
    let icon = init()?;
    let local_test = std::env::args().any(|a| a == "/local-test");
    let dir = if local_test {
        std::env::current_exe()?
            .parent()
            .unwrap()
            .join("local-test")
    } else {
        PathBuf::from(
            std::env::var_os("LOCALAPPDATA").ok_or_else(|| anyhow::anyhow!("缺少用户目录"))?,
        )
        .join("PinyinBreak/Data")
    };
    let identity = if local_test {
        let value = std::fs::read_to_string(dir.join("test-server.txt"))?;
        ensure!(
            value.trim().starts_with("https://127.0.0.1:8876|") && value.trim().ends_with('|'),
            "本机测试服务配置无效"
        );
        Some(value.trim().to_string())
    } else {
        None
    };
    let mut app = App::new(dir, icon)?;
    if let Some(identity) = identity {
        app.server = identity;
    }
    app.transition();
    if app.s.settings.pin_hash.is_empty() || std::env::args().any(|a| a == "/settings") {
        app.panel(false)
    }
    let mut msg = MSG::default();
    while app.running && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        let mut handled = false;
        if let Some(p) = &app.panel {
            if msg.message == WM_KEYDOWN
                && msg.wParam == VK_RETURN as usize
                && !p.auth
                && GetFocus() == p.item(PAIR)
            {
                app.control(CONNECT);
                handled = true
            } else if msg.message == WM_KEYDOWN && msg.wParam == VK_RETURN as usize && p.auth {
                app.control(UNLOCK);
                handled = true
            } else if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize {
                app.control(CANCEL);
                handled = true
            } else {
                handled = IsDialogMessageW(p.hwnd, &msg) != 0;
            }
        }
        if !handled {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        while let Some(event) = QUEUE.with(|q| q.borrow_mut().pop_front()) {
            app.handle(event)
        }
    }
    drop(app);
    CloseHandle(mutex);
    Ok(())
}
#[cfg(test)]
mod checks;
