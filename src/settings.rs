use super::*;
use anyhow::{ensure, Context, Result};
use std::path::Path;
use windows::{
    core::{Interface, PCWSTR},
    Win32::{System::Com::*, UI::Shell::*},
};
use windows_sys::Win32::{Graphics::Gdi::*, UI::Controls::Dialogs::*};
pub const DEVICE: usize = 111;
pub const TIME: usize = 112;
pub const LESSON: usize = 113;
pub const CONNECT: usize = 114;
pub const CHAPTERS: usize = 122;
pub const FOLDER: usize = 131;
pub const LIBRARY: usize = 132;
pub const USE_SHARED: usize = 133;
pub const CHECK_UPDATE: usize = 135;
pub const LIBRARY_LIST: usize = 231;
pub const CHAPTER_UP: usize = 128;
pub const CHAPTER_DOWN: usize = 129;
pub const CHAPTER_REMOVE: usize = 130;
pub const CHAPTER_LIST: usize = 230;
pub const SAVE: usize = 100;
pub const CHOOSE: usize = 101;
pub const WINDOW: usize = 102;
pub const BANK: usize = 103;
pub const VIDEO: usize = 104;
pub const RESET: usize = 105;
pub const CLEAR: usize = 106;
pub const UNPAIR: usize = 107;
pub const UNLOCK: usize = 108;
pub const CANCEL: usize = 109;
pub const GAME: usize = 201;
pub const TITLE: usize = 202;
pub const MINUTES: usize = 203;
pub const COUNT: usize = 204;
pub const TYPE_ONLY: usize = 115;
pub const WATCH: usize = 116;
pub const MIXED_TASK: usize = 117;
const MODES: [(usize, &str, &str); 3] = [
    (TYPE_ONLY, "答题练习", "Typing"),
    (WATCH, "看视频", "Video"),
    (MIXED_TASK, "交替练习", "Alternating"),
];
pub const SUBJECT_FIRST: usize = 140;
pub const SUBJECT_LAST: usize = SUBJECT_FIRST + model::SUBJECTS.len() - 1;
pub const TASK_FIRST: usize = 150;
pub const TASK_ITEMS: [(&str, &str); 6] = [
    ("Pinyin", "拼音"),
    ("Math", "数学"),
    ("English", "英语"),
    ("General", "问答"),
    ("WorkBuddy", "AI启蒙"),
    ("Video", "视频"),
];
pub const TASK_LAST: usize = TASK_FIRST + TASK_ITEMS.len() - 1;
pub const PAIR: usize = 206;
pub const PIN: usize = 207;
pub const CHECK: usize = 208;
pub const ENABLE: usize = 209;
pub const AUTO: usize = 210;
pub const PICK: usize = 211;
pub const SUMMARY: usize = 212;
pub const ERROR: usize = 213;
pub const AUTH: usize = 214;

pub unsafe fn resolve(file: &str) -> Result<String> {
    let mut path = file.trim().trim_matches(['"', '“', '”']).to_owned();
    if path.to_lowercase().ends_with(".lnk") {
        let shortcut: IShellLinkW = CoCreateInstance(
            &windows::Win32::UI::Shell::ShellLink,
            None,
            CLSCTX_INPROC_SERVER,
        )?;
        let storage: IPersistFile = shortcut.cast()?;
        storage.Load(PCWSTR(wide(&path).as_ptr()), STGM_READ)?;
        let mut buffer = [0u16; 32768];
        shortcut.GetPath(&mut buffer, std::ptr::null_mut(), 0)?;
        path = decode(&buffer);
    }
    ensure!(
        path.to_ascii_lowercase().ends_with(".exe") && Path::new(&path).is_file(),
        "请选中游戏程序，或在牌桌打开后从窗口选择"
    );
    Ok(path)
}
unsafe fn browse(owner: HWND, filter: &str) -> Option<String> {
    let filter = wide(filter);
    let mut file = [0u16; 4096];
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
        ..Default::default()
    };
    (GetOpenFileNameW(&mut ofn) != 0).then(|| decode(&file))
}
unsafe fn browse_videos(owner: HWND) -> Option<Vec<String>> {
    let filter = wide("学习视频\0*.mp4\0");
    let mut file = vec![0u16; 65536];
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER | OFN_ALLOWMULTISELECT,
        ..Default::default()
    };
    if GetOpenFileNameW(&mut ofn) == 0 {
        return None;
    }
    let parts: Vec<_> = file
        .split(|v| *v == 0)
        .take_while(|p| !p.is_empty())
        .map(String::from_utf16_lossy)
        .collect();
    // 多选结果由目录和多个文件名构成，单选结果为完整路径。
    if parts.len() == 1 {
        Some(parts)
    } else {
        Some(
            parts[1..]
                .iter()
                .map(|name| {
                    Path::new(&parts[0])
                        .join(name)
                        .to_string_lossy()
                        .into_owned()
                })
                .collect(),
        )
    }
}
unsafe fn choose_folder(owner: HWND) -> Result<Option<std::path::PathBuf>> {
    let dialog: IFileOpenDialog = CoCreateInstance(
        &windows::Win32::UI::Shell::FileOpenDialog,
        None,
        CLSCTX_INPROC_SERVER,
    )?;
    dialog.SetOptions(
        dialog.GetOptions()?
            | windows::Win32::UI::Shell::FOS_PICKFOLDERS
            | windows::Win32::UI::Shell::FOS_FORCEFILESYSTEM,
    )?;
    if dialog
        .Show(Some(windows::Win32::Foundation::HWND(owner)))
        .is_err()
    {
        return Ok(None);
    }
    let value = dialog
        .GetResult()?
        .GetDisplayName(windows::Win32::UI::Shell::SIGDN_FILESYSPATH)?;
    let name = value.to_string()?;
    CoTaskMemFree(Some(value.0 as _));
    Ok(Some(name.into()))
}
/// 保留相对目录用于章节显示，忽略链接目录，防止循环遍历。
pub fn folder_videos(folder: &Path) -> Result<Vec<model::UploadAsset>> {
    fn walk(base: &Path, folder: &Path, files: &mut Vec<model::UploadAsset>) -> Result<()> {
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                continue;
            }
            let path = entry.path();
            if kind.is_dir() {
                walk(base, &path, files)?;
            } else if path
                .extension()
                .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("mp4"))
            {
                ensure!(files.len() < 200, "每次最多导入 200 个视频章节");
                files.push(model::UploadAsset {
                    id: String::new(),
                    file: path.to_string_lossy().into_owned(),
                    name: path
                        .strip_prefix(base)?
                        .to_string_lossy()
                        .replace('\\', "/"),
                });
            }
        }
        Ok(())
    }
    let mut files = vec![];
    walk(folder, folder, &mut files)?;
    files.sort_by(|a, b| a.name.cmp(&b.name));
    ensure!(!files.is_empty(), "文件夹内没有 MP4 视频");
    Ok(files)
}
unsafe extern "system" fn collect(hwnd: HWND, list: isize) -> i32 {
    if IsWindowVisible(hwnd) != 0 {
        let title = caption(hwnd);
        if !title.is_empty() && title != "学习休息站" {
            if let Some(path) = process_path(hwnd) {
                (*(list as *mut Vec<(String, String)>)).push((title, path))
            }
        }
    }
    1
}
pub struct Panel {
    pub hwnd: HWND,
    pub draft: Settings,
    pub auth: bool,
    pub quit: bool,
    pub page: usize,
    pub pending: Option<(mpsc::Receiver<Result<String>>, bool)>,
    pub update_check: Option<mpsc::Receiver<Result<cloud::ReleaseInfo>>>,
    pub update_download: Option<mpsc::Receiver<Result<std::path::PathBuf>>>,
    pub imports: Vec<model::UploadAsset>,
    pub bank_imported: bool,
    library: Vec<model::SharedAsset>,
    state: String,
    art: paint::Art,
    font: HFONT,
    digits: HFONT,
    scale: f32,
    windows: Vec<(String, String)>,
    progress: Vec<model::ChapterProgress>,
}
impl Panel {
    pub unsafe fn create(s: &Session, auth: bool, quit: bool) -> Self {
        let (w, h) = if auth { (480, 308) } else { (920, 720) };
        let screen = workarea();
        let scale = ((screen.bottom - screen.top - 45) as f32 / h as f32)
            .min((screen.right - screen.left - 15) as f32 / w as f32)
            .min(windows_sys::Win32::UI::HiDpi::GetDpiForSystem() as f32 / 96.0);
        let mut bounds = RECT {
            left: 0,
            top: 0,
            right: (scale * w as f32).round() as i32,
            bottom: (scale * h as f32).round() as i32,
        };
        let style = WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        AdjustWindowRect(&mut bounds, style, 0);
        let width = bounds.right - bounds.left;
        let height = bounds.bottom - bounds.top;
        let hwnd = window(
            0,
            style,
            (screen.right + screen.left - width) / 2,
            (screen.bottom + screen.top - height) / 2,
            width,
            height,
        );
        let mut p = Self {
            art: paint::Art::load(),
            imports: vec![],
            bank_imported: false,
            library: s.library.clone(),
            page: DEVICE,
            pending: None,
            update_check: None,
            update_download: None,
            state: String::new(),
            digits: paint::font((23.0 * scale).round() as i32, true),
            hwnd,
            draft: s.settings.clone(),
            auth,
            quit,
            font: paint::font((16.0 * scale).round() as i32, false),
            scale,
            windows: vec![],
            progress: s.chapters.clone(),
        };
        if auth {
            p.edit(AUTH, "", 52, 139, 376, (ES_PASSWORD | ES_NUMBER) as u32);
            p.button(UNLOCK, "确认", 246, 233, 192);
            p.button(CANCEL, "取消", 42, 233, 188);
            p.add("STATIC", "", ERROR, 42, 187, 392, 33, 0);
        } else {
            let cfg = &p.draft;
            let mut game = cfg.game_path.clone();
            if game.is_empty() {
                let desktop = std::env::var("PUBLIC").unwrap_or_else(|_| r"C:\Users\Public".into());
                let link = format!(r"{desktop}\Desktop\JJ斗地主.lnk");
                if Path::new(&link).exists() {
                    game = link
                }
            }
            for (i, (id, label)) in [
                (DEVICE, "设备配对"),
                (TIME, "游戏计时"),
                (LESSON, "学习内容"),
                (CHAPTERS, "视频章节"),
                (LIBRARY, "素材同步"),
            ]
            .into_iter()
            .enumerate()
            {
                p.button(id, label, 22, 112 + i as i32 * 58, 212);
            }
            p.edit(PAIR, "", 316, 180, 384, ES_PASSWORD as u32);
            p.button(CONNECT, "立即配对", 736, 171, 136);
            p.button(UNPAIR, "取消配对", 734, 40, 138);
            p.edit(PIN, "", 316, 422, 240, (ES_PASSWORD | ES_NUMBER) as u32);
            p.edit(CHECK, "", 614, 422, 248, (ES_PASSWORD | ES_NUMBER) as u32);
            p.edit(GAME, &game, 316, 181, 302, 0);
            p.button(CHOOSE, "浏览", 646, 174, 76);
            p.button(WINDOW, "从窗口选择", 732, 174, 140);
            p.edit(TITLE, &cfg.title_keyword, 316, 289, 298, 0);
            p.edit(
                MINUTES,
                &cfg.limit_minutes.to_string(),
                666,
                289,
                188,
                ES_NUMBER as u32,
            );
            for (id, label, on, y) in [
                (ENABLE, "启用游戏计时", cfg.enabled, 374),
                (AUTO, "登录 Windows 时启动", cfg.start_with_windows, 428),
            ] {
                p.add("BUTTON", label, id, 304, y, 475, 34, BS_AUTOCHECKBOX as u32);
                p.msg(id, BM_SETCHECK, on as usize, 0);
            }
            p.edit(
                COUNT,
                &cfg.practice_length.to_string(),
                756,
                181,
                100,
                ES_NUMBER as u32,
            );
            for ((id, label, _), (x, w)) in
                MODES.into_iter().zip([(304, 122), (433, 104), (544, 174)])
            {
                p.button(id, label, x, 171, w)
            }
            for (i, (_, label)) in model::SUBJECTS.into_iter().enumerate() {
                p.button(SUBJECT_FIRST + i, label, 304 + i as i32 * 115, 247, 108)
            }
            let choices = if cfg.selected_tasks.is_empty() {
                vec![cfg.subject.clone(), "Video".into()]
            } else {
                cfg.selected_tasks.clone()
            };
            for (i, (id, label)) in TASK_ITEMS.into_iter().enumerate() {
                p.add(
                    "BUTTON",
                    label,
                    TASK_FIRST + i,
                    304 + i as i32 * 95,
                    326,
                    92,
                    30,
                    BS_AUTOCHECKBOX as u32,
                );
                p.msg(
                    TASK_FIRST + i,
                    BM_SETCHECK,
                    choices.iter().any(|v| v == id) as usize,
                    0,
                );
            }
            p.add(
                "LISTBOX",
                "",
                CHAPTER_LIST,
                304,
                128,
                568,
                278,
                LBS_NOTIFY as u32 | WS_VSCROLL | WS_BORDER,
            );
            for (id, label, x) in [
                (CHAPTER_UP, "上移", 304),
                (CHAPTER_DOWN, "下移", 450),
                (CHAPTER_REMOVE, "移除", 596),
            ] {
                p.button(id, label, x, 450, 130);
            }
            p.add(
                "LISTBOX",
                "",
                LIBRARY_LIST,
                304,
                128,
                568,
                330,
                LBS_NOTIFY as u32 | WS_VSCROLL | WS_BORDER,
            );
            p.button(USE_SHARED, "使用选中素材", 304, 488, 276);
            p.library_list();
            p.chapter_list(0);
            p.show_mode();
            p.add("STATIC", "", SUMMARY, 304, 405, 566, 34, 0);
            p.summary();
            for (id, name, x, y) in [
                (BANK, "导入题库", 304, 450),
                (RESET, "使用内置题库", 594, 450),
                (VIDEO, "添加 MP4", 304, 503),
                (CLEAR, "清空视频", 694, 503),
            ] {
                p.button(
                    id,
                    name,
                    x,
                    y,
                    if id == VIDEO || id == CLEAR { 178 } else { 276 },
                )
            }
            p.button(FOLDER, "导入文件夹", 499, 503, 178);
            p.add("STATIC", "", ERROR, 304, 585, 570, 40, 0);
            p.button(
                CHECK_UPDATE,
                &format!("检查更新 v{}", env!("CARGO_PKG_VERSION")),
                304,
                650,
                176,
            );
            p.button(CANCEL, "取消", 604, 650, 112);
            p.button(SAVE, "保存设置", 730, 650, 142);
            p.status(s, false);
            p.switch(DEVICE);
        }
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(p.item(if auth { AUTH } else { PAIR }));
        p
    }
    pub unsafe fn switch(&mut self, page: usize) {
        self.page = page;
        for (tab, items) in [
            (DEVICE, &[PAIR, CONNECT, UNPAIR, PIN, CHECK][..]),
            (
                TIME,
                &[GAME, TITLE, CHOOSE, WINDOW, ENABLE, AUTO, MINUTES][..],
            ),
            (
                LESSON,
                &[
                    COUNT,
                    TYPE_ONLY,
                    WATCH,
                    MIXED_TASK,
                    SUBJECT_FIRST,
                    SUBJECT_FIRST + 1,
                    SUBJECT_FIRST + 2,
                    SUBJECT_FIRST + 3,
                    SUBJECT_LAST,
                    TASK_FIRST,
                    TASK_FIRST + 1,
                    TASK_FIRST + 2,
                    TASK_FIRST + 3,
                    TASK_FIRST + 4,
                    TASK_LAST,
                    SUMMARY,
                    BANK,
                    RESET,
                    VIDEO,
                    CLEAR,
                    FOLDER,
                ][..],
            ),
            (
                CHAPTERS,
                &[CHAPTER_LIST, CHAPTER_UP, CHAPTER_DOWN, CHAPTER_REMOVE][..],
            ),
            (LIBRARY, &[LIBRARY_LIST, USE_SHARED][..]),
        ] {
            SetWindowLongPtrW(self.item(tab), GWLP_USERDATA, (tab == page) as isize);
            InvalidateRect(self.item(tab), null(), 1);
            for &id in items {
                let visible = tab == page && (id != UNPAIR || !self.draft.pairing_code.is_empty());
                ShowWindow(self.item(id), if visible { SW_SHOWNA } else { SW_HIDE });
            }
        }
        if page == CHAPTERS {
            ShowWindow(self.item(VIDEO), SW_SHOWNA);
            ShowWindow(self.item(CLEAR), SW_SHOWNA);
            ShowWindow(self.item(FOLDER), SW_SHOWNA);
        }
        for id in TASK_FIRST..=TASK_LAST {
            ShowWindow(
                self.item(id),
                if page == LESSON && self.draft.lesson_mode == "Alternating" {
                    SW_SHOWNA
                } else {
                    SW_HIDE
                },
            );
        }
        InvalidateRect(self.hwnd, null(), 1);
    }
    unsafe fn add(
        &self,
        class: &str,
        text: &str,
        id: usize,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        style: u32,
    ) {
        let n = |v: i32| (v as f32 * self.scale).round() as i32;
        let child = CreateWindowExW(
            0,
            wide(class).as_ptr(),
            wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE | style | if class == "STATIC" { 0 } else { WS_TABSTOP },
            n(x),
            n(y),
            n(w),
            n(h),
            self.hwnd,
            id as _,
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        SendMessageW(
            child,
            WM_SETFONT,
            if matches!(id, PAIR | AUTH) {
                self.digits
            } else {
                self.font
            } as usize,
            1,
        );
    }
    unsafe fn edit(&self, id: usize, t: &str, x: i32, y: i32, w: i32, style: u32) {
        self.add(
            "EDIT",
            t,
            id,
            x,
            y,
            w,
            if matches!(id, PAIR | AUTH) { 29 } else { 24 },
            style | ES_AUTOHSCROLL as u32,
        )
    }
    unsafe fn button(&self, id: usize, t: &str, x: i32, y: i32, w: i32) {
        self.add(
            "BUTTON",
            t,
            id,
            x,
            y,
            w,
            if matches!(id, DEVICE | TIME | LESSON | CHAPTERS | LIBRARY) {
                48
            } else {
                42
            },
            BS_OWNERDRAW as u32,
        )
    }
    pub unsafe fn item(&self, id: usize) -> HWND {
        GetDlgItem(self.hwnd, id as i32)
    }
    unsafe fn msg(&self, id: usize, m: u32, w: usize, l: isize) -> isize {
        SendMessageW(self.item(id), m, w, l)
    }
    pub unsafe fn get(&self, id: usize) -> String {
        caption(self.item(id))
    }
    pub unsafe fn set(&self, id: usize, s: &str) {
        SetWindowTextW(self.item(id), wide(s).as_ptr());
    }
    pub unsafe fn status(&mut self, s: &Session, failed: bool) {
        if self.auth {
            return;
        }
        if self.library != s.library {
            self.library = s.library.clone();
            self.library_list();
        }
        let state = format!(
            "今日 {}     本轮 {}",
            paint::clock(s.total()),
            paint::clock(s.round_milliseconds)
        );
        let connection = if self.pending.is_some() {
            "正在连接…"
        } else if self.draft.pairing_code.is_empty() {
            "尚未配对   ·   10 分钟内有效，仅可使用一次"
        } else if failed {
            "同步失败，请检查网络或重新配对"
        } else {
            "已配对 · 素材自动同步"
        };
        let connection = if s.transfer_error.is_empty() {
            format!("{connection} · 待上传 {}", s.pending_uploads.len())
        } else {
            s.transfer_error.clone()
        };
        let next = format!("{connection}|{state}");
        if self.state != next {
            self.state = next;
            InvalidateRect(self.hwnd, null(), 1);
        }
    }
    unsafe fn summary(&self) {
        let count = self.draft.question_bank.rows.len();
        self.set(
            SUMMARY,
            &format!(
                "{}     ·     视频 {} 段",
                if self.draft.subject == "WorkBuddy" {
                    format!(
                        "AI 启蒙内置课程 {} 课 · 阅读+选择题",
                        model::workbuddy_lessons().len()
                    )
                } else if count == 0 {
                    format!(
                        "{}内置题库 · 随机抽题",
                        model::SUBJECTS
                            .iter()
                            .find(|(id, _)| *id == self.draft.subject)
                            .map(|(_, label)| *label)
                            .unwrap_or("中文拼音")
                    )
                } else {
                    format!("自定义题库 {count} 条")
                },
                self.draft.video_paths.files.len()
            ),
        )
    }
    pub unsafe fn paint(&self) {
        use paint::*;
        draw(
            self.hwnd,
            if self.auth { (480, 308) } else { (920, 720) },
            WHITE,
            |c| {
                if self.auth {
                    c.left(
                        if self.quit {
                            "退出学习休息站"
                        } else {
                            "家长验证"
                        },
                        42,
                        27,
                        400,
                        46,
                        26,
                        NAVY,
                        true,
                    );
                    c.left("请输入家长 PIN", 42, 82, 365, 31, 16, MUTE, false);
                    c.field(42, 126, 396, 51);
                    return;
                }
                let (link, stats) = self.state.split_once('|').unwrap_or_default();
                c.box_at(0, 0, 256, 720, 0, SKY);
                c.valley(&self.art, 0, 400, 256, 320, 1094, 256);
                c.logo(29, 39);
                c.left("学习休息站", 82, 34, 167, 52, 24, NAVY, true);
                c.text(stats, 2, 403, 252, 32, 14, MUTE, false);
                let label = |t: &str, x, y| c.left(t, x, y, 570, 31, 16, NAVY, true);
                let note = |t: &str, y| c.left(t, 304, y, 566, 32, 15, MUTE, false);
                let title = |t: &str| c.left(t, 304, 31, 430, 53, 28, NAVY, true);
                match self.page {
                    LIBRARY => {
                        title("素材同步");
                        note("孩子端和家长后台导入的素材会自动同步到这里。", 85);
                        note("选中素材后使用；视频加入章节，题库替换当前题库。", 545);
                    }
                    CHAPTERS => {
                        title("视频章节");
                        note("按顺序学习，记住每章进度。支持上移、下移调整顺序。", 85);
                        note("每轮看一章；最高 1.5 倍速，不可跳过。未看完下次续播。", 551);
                    }
                    DEVICE => {
                        title("连接家长后台");
                        note("在家长后台打开「连接孩子电脑」，生成一次性配对码。", 85);
                        label("8 位配对码", 304, 129);
                        c.field(304, 166, 412, 52);
                        c.left(
                            link,
                            304,
                            227,
                            565,
                            32,
                            15,
                            if link.starts_with("同步失败") {
                                0xb74733
                            } else {
                                BLUE
                            },
                            true,
                        );
                        c.box_at(304, 275, 568, 1, 0, EDGE);
                        c.left("家长 PIN", 304, 288, 480, 42, 21, NAVY, true);
                        note(
                            if self.draft.pin_hash.is_empty() {
                                "首次设置 6–12 位数字，用于修改设置和提前解锁。"
                            } else {
                                "不修改 PIN 时，下方两栏留空即可。"
                            },
                            329,
                        );
                        label("设置 PIN", 304, 372);
                        label("再次输入", 602, 372);
                        c.field(304, 409, 270, 46);
                        c.field(602, 409, 270, 46);
                    }
                    TIME => {
                        title("游戏计时");
                        note("只有选中的游戏在前台时，才会累计用时。", 85);
                        label("游戏程序或快捷方式", 304, 132);
                        c.field(304, 168, 326, 48);
                        label("窗口标题关键词（可选）", 304, 239);
                        c.field(304, 276, 326, 48);
                        label("每轮时长（分钟）", 654, 239);
                        c.field(654, 276, 218, 48);
                        c.box_at(304, 351, 568, 1, 0, EDGE);
                    }
                    _ => {
                        title("学习内容");
                        note("游戏时间用完后，自动打开全屏学习任务。", 85);
                        label("任务类型", 304, 132);
                        label("练习数量", 744, 132);
                        c.field(744, 168, 128, 48);
                        c.left("学习科目", 304, 214, 568, 30, 15, MUTE, false);
                        if self.draft.lesson_mode == "Alternating" {
                            c.left(
                                "勾选交替项目（至少两项）",
                                304,
                                295,
                                568,
                                28,
                                15,
                                NAVY,
                                true,
                            );
                        }
                        c.left("本机题库与视频", 304, 366, 480, 38, 19, NAVY, true);
                    }
                }
                c.box_at(256, 626, 664, 1, 0, EDGE);
            },
        )
    }
    unsafe fn library_list(&self) {
        let selected = self.msg(LIBRARY_LIST, LB_GETCURSEL, 0, 0).max(0) as usize;
        self.msg(LIBRARY_LIST, LB_RESETCONTENT, 0, 0);
        for asset in &self.library {
            let label = if asset.kind == "video" {
                "视频"
            } else {
                "题库"
            };
            self.msg(
                LIBRARY_LIST,
                LB_ADDSTRING,
                0,
                wide(&format!(
                    "  {label}   {}   ·   {}",
                    asset.name,
                    if Path::new(&asset.file).is_file() {
                        "已同步"
                    } else {
                        "等待下载"
                    }
                ))
                .as_ptr() as isize,
            );
        }
        self.msg(LIBRARY_LIST, LB_SETCURSEL, selected, 0);
    }
    unsafe fn add_videos(&mut self, entries: Vec<model::UploadAsset>) -> Result<()> {
        for item in &entries {
            let size = std::fs::metadata(&item.file)?.len();
            ensure!(
                size > 0 && size <= 512 * 1024 * 1024,
                "单个 MP4 需要大于 0 且不超过 512 MB"
            );
        }
        let count = self.draft.video_paths.files.len()
            + entries
                .iter()
                .filter(|p| !self.draft.video_paths.files.contains(&p.file))
                .count();
        ensure!(count <= 200, "最多添加 200 个视频章节");
        for item in entries {
            if !self.draft.video_paths.files.contains(&item.file) {
                self.draft.video_paths.files.push(item.file.clone());
                self.draft.video_titles.push(model::VideoTitle {
                    file: item.file.clone(),
                    name: item.name.clone(),
                });
                self.imports.push(item);
            }
        }
        Ok(())
    }
    unsafe fn chapter_list(&self, selected: usize) {
        self.msg(CHAPTER_LIST, LB_RESETCONTENT, 0, 0);
        for (i, file) in self.draft.video_paths.files.iter().enumerate() {
            let state = self.progress.iter().find(|p| p.file == *file);
            let progress = state
                .map(|p| {
                    if p.completed {
                        "已看完".into()
                    } else {
                        format!("看到 {}", paint::clock(p.position))
                    }
                })
                .unwrap_or_else(|| "未开始".into());
            let name = self.draft.video_name(file);
            self.msg(
                CHAPTER_LIST,
                LB_ADDSTRING,
                0,
                wide(&format!("  第 {} 章   {}   ·   {progress}", i + 1, name)).as_ptr() as isize,
            );
        }
        self.msg(CHAPTER_LIST, LB_SETCURSEL, selected, 0);
    }
    unsafe fn show_mode(&self) {
        for (i, (id, _)) in model::SUBJECTS.iter().enumerate() {
            let item = self.item(SUBJECT_FIRST + i);
            SetWindowLongPtrW(item, GWLP_USERDATA, (*id == self.draft.subject) as isize);
            InvalidateRect(item, null(), 1);
        }
        for (id, _, mode) in MODES {
            let item = self.item(id);
            SetWindowLongPtrW(
                item,
                GWLP_USERDATA,
                (self.draft.lesson_mode == mode) as isize,
            );
            InvalidateRect(item, null(), 1);
        }
    }
    pub unsafe fn action(&mut self, id: usize) -> Result<()> {
        match id {
            SUBJECT_FIRST..=SUBJECT_LAST => {
                self.bank_imported = false;
                self.draft.subject = model::SUBJECTS[id - SUBJECT_FIRST].0.into();
                self.draft.question_bank.rows.clear();
                self.show_mode();
            }
            DEVICE | TIME | LESSON | CHAPTERS | LIBRARY => self.switch(id),
            TYPE_ONLY | WATCH | MIXED_TASK => {
                self.draft.lesson_mode = MODES[id - TYPE_ONLY].2.into();
                self.show_mode();
                self.switch(LESSON);
            }
            CHOOSE => {
                if let Some(path) = browse(self.hwnd, "游戏程序或快捷方式\0*.exe;*.lnk\0")
                {
                    self.set(GAME, &resolve(&path)?)
                }
            }
            WINDOW => {
                if !self.item(PICK).is_null() {
                    DestroyWindow(self.item(PICK));
                }
                self.windows.clear();
                EnumWindows(Some(collect), &mut self.windows as *mut _ as isize);
                ensure!(!self.windows.is_empty(), "请先打开游戏牌桌");
                self.add(
                    "COMBOBOX",
                    "",
                    PICK,
                    310,
                    178,
                    320,
                    360,
                    CBS_DROPDOWNLIST as u32 | WS_VSCROLL,
                );
                for (title, _) in &self.windows {
                    self.msg(PICK, CB_ADDSTRING, 0, wide(title).as_ptr() as isize);
                }
                self.msg(PICK, CB_SHOWDROPDOWN, 1, 0);
            }
            PICK => {
                let i = self.msg(PICK, CB_GETCURSEL, 0, 0);
                if let Some((title, path)) = self.windows.get(i as usize) {
                    self.set(GAME, path);
                    self.set(
                        TITLE,
                        if title.contains("斗地主") {
                            "斗地主"
                        } else {
                            ""
                        },
                    );
                }
                DestroyWindow(self.item(PICK));
            }
            BANK => {
                if let Some(path) = browse(self.hwnd, "学习题库\0*.csv;*.tsv\0") {
                    self.draft.question_bank = model::parse(
                        &std::fs::read(&path)?,
                        if path.to_lowercase().ends_with(".tsv") {
                            b'\t'
                        } else {
                            b','
                        },
                    )?;
                    self.bank_imported = true;
                }
            }
            RESET => {
                self.draft.question_bank.rows.clear();
                self.bank_imported = false;
            }
            CHAPTER_UP | CHAPTER_DOWN | CHAPTER_REMOVE => {
                let i = self.msg(CHAPTER_LIST, LB_GETCURSEL, 0, 0);
                ensure!(i >= 0, "请先选择一个章节");
                let i = i as usize;
                if id == CHAPTER_REMOVE {
                    self.draft.video_paths.files.remove(i);
                } else {
                    let to = if id == CHAPTER_UP {
                        i.saturating_sub(1)
                    } else {
                        (i + 1).min(self.draft.video_paths.files.len() - 1)
                    };
                    self.draft.video_paths.files.swap(i, to);
                    self.chapter_list(to);
                    return Ok(());
                }
            }
            VIDEO => {
                if let Some(paths) = browse_videos(self.hwnd) {
                    let entries = paths
                        .into_iter()
                        .map(|file| model::UploadAsset {
                            name: Path::new(&file)
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                            file,
                            id: String::new(),
                        })
                        .collect();
                    self.add_videos(entries)?;
                }
            }
            FOLDER => {
                if let Some(folder) = choose_folder(self.hwnd)? {
                    self.add_videos(folder_videos(&folder)?)?;
                }
            }
            USE_SHARED => {
                let index = self.msg(LIBRARY_LIST, LB_GETCURSEL, 0, 0);
                ensure!(index >= 0, "请先选择已同步素材");
                let item = self.library[index as usize].clone();
                ensure!(Path::new(&item.file).is_file(), "素材仍在下载，请稍后再试");
                if item.kind == "video" {
                    ensure!(
                        self.draft.video_paths.files.len() < 200,
                        "最多添加 200 个视频章节"
                    );
                    if !self.draft.video_paths.files.contains(&item.file) {
                        self.draft.video_paths.files.push(item.file.clone());
                        self.draft.video_titles.push(model::VideoTitle {
                            file: item.file,
                            name: item.name,
                        });
                    }
                    self.switch(CHAPTERS);
                } else {
                    let bank = model::parse(&std::fs::read(&item.file)?, b',')?;
                    if bank.rows.iter().any(|line| !line.answer.is_empty()) {
                        if self.draft.subject == "Pinyin" || self.draft.subject == "WorkBuddy" {
                            self.draft.subject = "General".into();
                        }
                    } else {
                        self.draft.subject = "Pinyin".into();
                    }
                    self.draft.question_bank = bank;
                    self.bank_imported = false;
                    self.show_mode();
                    self.switch(LESSON);
                }
            }
            CLEAR => self.draft.video_paths.files.clear(),
            UNPAIR => {
                self.draft.pairing_code.clear();
                self.set(PAIR, "");
                self.switch(DEVICE);
                self.set(ERROR, "保存设置后将断开当前设备连接")
            }
            _ => {}
        }
        self.summary();
        self.chapter_list(0);
        Ok(())
    }
    pub unsafe fn read(&self) -> Result<Settings> {
        let mut cfg = self.draft.clone();
        let game = self.get(GAME);
        cfg.game_path = if game.trim().is_empty() {
            String::new()
        } else {
            resolve(&game).context("游戏计时：请重新选择游戏程序，或清空无效路径")?
        };
        cfg.title_keyword = self.get(TITLE).trim().to_string();
        cfg.limit_minutes = self.get(MINUTES).parse().context("请填写游戏分钟数")?;
        cfg.practice_length = self.get(COUNT).parse().context("请填写练习数量")?;
        ensure!(
            (1..=240).contains(&cfg.limit_minutes) && (6..=96).contains(&cfg.practice_length),
            "游戏时间 1–240 分钟，每轮练习 6–96 字或题"
        );
        cfg.enabled = !cfg.game_path.is_empty() && self.msg(ENABLE, BM_GETCHECK, 0, 0) == 1;
        cfg.start_with_windows = self.msg(AUTO, BM_GETCHECK, 0, 0) == 1;
        cfg.selected_tasks = (TASK_FIRST..=TASK_LAST)
            .filter(|id| self.msg(*id, BM_GETCHECK, 0, 0) == 1)
            .map(|id| TASK_ITEMS[id - TASK_FIRST].0.into())
            .collect();
        ensure!(
            cfg.lesson_mode != "Alternating" || cfg.selected_tasks.len() >= 2,
            "交替练习至少勾选两项"
        );
        let needs_video = cfg.lesson_mode == "Video"
            || cfg.lesson_mode == "Alternating" && cfg.selected_tasks.iter().any(|t| t == "Video");
        ensure!(
            !needs_video || !cfg.video_paths.files.is_empty(),
            "请先添加 MP4，或先选择答题练习再从后台发布视频"
        );
        let pin = self.get(PIN);
        ensure!(pin == self.get(CHECK), "两次 PIN 输入不一致");
        if !pin.is_empty() || cfg.pin_hash.is_empty() {
            cfg.set_pin(&pin)?
        }
        ensure!(
            cfg.subject != "WorkBuddy" || cfg.question_bank.rows.is_empty(),
            "AI 启蒙使用内置阅读选择题课程，无需导入 CSV 题库"
        );
        ensure!(
            cfg.question_bank
                .rows
                .iter()
                .all(|l| l.answer.is_empty() == (cfg.subject == "Pinyin")),
            "题库格式与学习科目不符，请切换科目后重新导入"
        );
        Ok(cfg)
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
            DeleteObject(self.font);
            DeleteObject(self.digits);
        }
    }
}
