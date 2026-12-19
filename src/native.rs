use crate::model::{self, Settings};
use anyhow::{ensure, Result};
use std::{
    collections::HashMap,
    path::Path,
    time::{Duration, Instant},
};
use windows::{
    core::{Interface, PCWSTR},
    Win32::{System::Com::*, UI::Shell::*},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{Diagnostics::ToolHelp::*, Threading::*},
    UI::{Controls::Dialogs::*, WindowsAndMessaging::*},
};

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub(crate) fn decode(b: &[u16]) -> String {
    String::from_utf16_lossy(b.split(|x| *x == 0).next().unwrap_or_default())
}
pub(crate) unsafe fn caption(h: HWND) -> String {
    let mut b = vec![0; GetWindowTextLengthW(h) as usize + 1];
    GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32);
    decode(&b)
}
pub(crate) unsafe fn process_identity(pid: u32) -> Option<(u64, String)> {
    if pid == 0 {
        return None;
    }
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if handle.is_null() {
        return None;
    }
    let mut buf = [0u16; 32768];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
    let mut creation = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut exit = creation;
    let mut kernel = creation;
    let mut user = creation;
    let time_ok = GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user);
    CloseHandle(handle);
    if ok == 0 {
        return None;
    }
    let created = if time_ok != 0 {
        ((creation.dwHighDateTime as u64) << 32) | (creation.dwLowDateTime as u64)
    } else {
        0
    };
    Some((created, decode(&buf)))
}
pub(crate) unsafe fn process_path(hwnd: HWND) -> Option<String> {
    let mut id = 0;
    GetWindowThreadProcessId(hwnd, &mut id);
    process_identity(id).map(|(_, path)| path)
}

const GENERIC_DIRS: &[&str] = &[
    "windows",
    "system32",
    "syswow64",
    "program files",
    "program files (x86)",
    "programdata",
    "users",
    "desktop",
    "downloads",
    "documents",
    "appdata",
    "local",
    "roaming",
    "temp",
    "programs",
    "tencent",
    "games",
    "steamapps",
    "common",
    "epic games",
];

const LAUNCHER_SUBDIRS: &[&str] = &[
    "bin",
    "bin32",
    "bin64",
    "binaries",
    "client",
    "launcher",
    "launch",
    "hall",
    "lobby",
    "core",
    "app",
    "x64",
    "x86",
];

const IGNORED_INHERITED_EXES: &[&str] = &[
    "explorer.exe",
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "opera.exe",
    "brave.exe",
    "360chrome.exe",
    "360se.exe",
    "qqbrowser.exe",
    "sogouexplorer.exe",
    "notepad.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "conhost.exe",
    "windowsterminal.exe",
    "taskmgr.exe",
    "msiexec.exe",
    "werfault.exe",
    "wechat.exe",
    "weixin.exe",
    "dingtalk.exe",
    "feishu.exe",
    "pinyinbreak.exe",
];

fn normalize_win_path(p: &str) -> String {
    p.trim().replace('/', "\\").to_lowercase()
}

fn dir_leaf_name(dir: &str) -> Option<&str> {
    let trimmed = dir.trim_end_matches('\\');
    // 排除盘符根路径（如 c: 或 d:）
    if trimmed.len() <= 2 || trimmed.ends_with(':') {
        return None;
    }
    trimmed.rsplit('\\').next().filter(|s| !s.is_empty())
}

fn is_safe_app_dir(dir: &str) -> bool {
    let Some(leaf) = dir_leaf_name(dir) else {
        return false;
    };
    if GENERIC_DIRS.contains(&leaf) {
        return false;
    }
    // 排除 Users\<username> 根目录本身
    let trimmed = dir.trim_end_matches('\\');
    if let Some((parent, _)) = trimmed.rsplit_once('\\') {
        if dir_leaf_name(parent) == Some("users") {
            return false;
        }
    }
    true
}

/// 计算游戏所属的专属安装目录（如 D:\QQGame\bin\QQGame.exe -> d:\qqgame\），避免误伤系统或公共目录。
pub(crate) fn app_root_dir(exe_path: &str) -> Option<String> {
    let norm = normalize_win_path(exe_path);
    let (mut dir, _) = norm.rsplit_once('\\')?;
    if !is_safe_app_dir(dir) {
        return None;
    }
    if let Some(leaf) = dir_leaf_name(dir) {
        if LAUNCHER_SUBDIRS.contains(&leaf) {
            if let Some((parent, _)) = dir.rsplit_once('\\') {
                if is_safe_app_dir(parent) {
                    dir = parent;
                }
            }
        }
    }
    Some(format!("{dir}\\"))
}

fn is_ignored_inherited_exe(exe_lower: &str) -> bool {
    let file = exe_lower.rsplit('\\').next().unwrap_or(exe_lower);
    IGNORED_INHERITED_EXES.contains(&file)
}

#[derive(Clone)]
pub(crate) struct ProcRecord {
    pub pid: u32,
    pub ppid: u32,
    pub created: u64,
    pub path_lower: String,
}

/// 进程树 + 同安装目录传播逻辑（纯函数，便于单元测试）。
pub(crate) fn update_tracked_pids(
    tracked: &mut HashMap<u32, u64>,
    procs: &[ProcRecord],
    configured_games: &[&str],
    self_pid: u32,
) {
    let live: HashMap<u32, &ProcRecord> = procs.iter().map(|p| (p.pid, p)).collect();
    // 清理已退出或 PID 被复用的旧条目；保留仍存活的已追踪子游戏进程（即使大厅或中转进程已退出）。
    tracked.retain(|pid, created| {
        live.get(pid)
            .is_some_and(|p| p.pid != self_pid && (*created == 0 || p.created == *created))
    });

    let exact_paths: Vec<String> = configured_games
        .iter()
        .map(|g| normalize_win_path(g))
        .filter(|g| !g.is_empty())
        .collect();
    if exact_paths.is_empty() {
        tracked.clear();
        return;
    }
    let app_roots: Vec<String> = exact_paths
        .iter()
        .filter_map(|g| app_root_dir(g))
        .collect();

    // 1. 直接匹配已配置游戏，或匹配同一专属安装目录下的子游戏进程。
    for p in procs {
        if p.pid == self_pid || p.path_lower.is_empty() {
            continue;
        }
        if exact_paths.iter().any(|g| *g == p.path_lower) {
            tracked.insert(p.pid, p.created);
        } else if !is_ignored_inherited_exe(&p.path_lower)
            && app_roots.iter().any(|root| p.path_lower.starts_with(root))
        {
            tracked.insert(p.pid, p.created);
        }
    }

    // 2. 沿父进程链向下传播，支持 大厅 -> 中转器 -> 子游戏 多级跳转。
    for _ in 0..8 {
        let mut added = false;
        for p in procs {
            if p.pid == self_pid || tracked.contains_key(&p.pid) {
                continue;
            }
            if let Some(&parent_created) = tracked.get(&p.ppid) {
                let valid_time = parent_created == 0 || p.created == 0 || p.created >= parent_created;
                if valid_time && !is_ignored_inherited_exe(&p.path_lower) {
                    tracked.insert(p.pid, p.created);
                    added = true;
                }
            }
        }
        if !added {
            break;
        }
    }
}

unsafe fn snapshot_processes() -> Vec<ProcRecord> {
    let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if snap == INVALID_HANDLE_VALUE || snap.is_null() {
        return vec![];
    }
    let mut entry: PROCESSENTRY32W = std::mem::zeroed();
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    let mut raw = Vec::new();
    if Process32FirstW(snap, &mut entry) != 0 {
        loop {
            raw.push((entry.th32ProcessID, entry.th32ParentProcessID));
            if Process32NextW(snap, &mut entry) == 0 {
                break;
            }
        }
    }
    CloseHandle(snap);
    raw.into_iter()
        .map(|(pid, ppid)| {
            let (created, path_lower) = process_identity(pid)
                .map(|(c, p)| (c, normalize_win_path(&p)))
                .unwrap_or((0, String::new()));
            ProcRecord {
                pid,
                ppid,
                created,
                path_lower,
            }
        })
        .collect()
}

/// 追踪目标游戏及其启动的子游戏进程（如 QQ 游戏大厅跳转子游戏、WeGame/Steam 启动器等）。
pub(crate) struct GameTracker {
    tracked_pids: HashMap<u32, u64>,
    last_scan: Option<Instant>,
    last_key: String,
}

impl GameTracker {
    pub(crate) fn new() -> Self {
        Self {
            tracked_pids: HashMap::new(),
            last_scan: None,
            last_key: String::new(),
        }
    }

    pub(crate) fn reset(&mut self) {
        self.tracked_pids.clear();
        self.last_scan = None;
        self.last_key.clear();
    }

    /// 定期扫描进程树，即使大厅启动中转进程后中转进程退出，子游戏仍会被持续记住。
    pub(crate) unsafe fn sync_processes(&mut self, cfg: &Settings, force: bool) {
        let games = cfg.all_game_paths();
        if !cfg.enabled || cfg.pin_hash.is_empty() || games.is_empty() {
            self.reset();
            return;
        }
        let key = games.join("\n").to_lowercase();
        let key_changed = key != self.last_key;
        if key_changed {
            self.tracked_pids.clear();
            self.last_key = key;
        }
        let due = key_changed
            || force
            || self
                .last_scan
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(800));
        if !due {
            return;
        }
        let procs = snapshot_processes();
        let self_pid = GetCurrentProcessId();
        update_tracked_pids(&mut self.tracked_pids, &procs, &games, self_pid);
        self.last_scan = Some(Instant::now());
    }

    /// 判断当前前台窗口是否属于目标游戏或其派生的子游戏，命中时返回当前前台程序完整路径。
    pub(crate) unsafe fn match_foreground(&mut self, h: HWND, cfg: &Settings) -> Option<String> {
        let games = cfg.all_game_paths();
        if !cfg.enabled || cfg.pin_hash.is_empty() || games.is_empty() {
            self.reset();
            return None;
        }
        // 即使当前前台并非目标窗口，也持续按间隔刷新进程树，确保大厅后台跳转子游戏被及时记录。
        self.sync_processes(cfg, false);
        if h.is_null() {
            return None;
        }
        if !cfg.title_keyword.is_empty()
            && !caption(h)
                .to_lowercase()
                .contains(&cfg.title_keyword.to_lowercase())
        {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, &mut pid);
        if pid == 0 || pid == GetCurrentProcessId() {
            return None;
        }
        // 新跳转的前台子游戏若尚未在缓存里，间隔 >=200ms 立即补扫一次进程树。
        if !self.tracked_pids.contains_key(&pid)
            && self
                .last_scan
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(200))
        {
            self.sync_processes(cfg, true);
        }
        if self.tracked_pids.contains_key(&pid) {
            return process_identity(pid).map(|(_, p)| p);
        }
        None
    }
}

#[allow(dead_code)]
pub(crate) unsafe fn matches_game(h: HWND, cfg: &Settings) -> bool {
    let mut tracker = GameTracker::new();
    tracker.match_foreground(h, cfg).is_some()
}
pub(crate) unsafe fn resolve(file: &str) -> Result<String> {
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
pub(crate) unsafe fn browse(owner: HWND, filter: &str) -> Option<String> {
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
pub(crate) unsafe fn browse_videos(owner: HWND) -> Option<Vec<String>> {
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
pub(crate) unsafe fn choose_folder(owner: HWND) -> Result<Option<std::path::PathBuf>> {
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
pub(crate) fn folder_videos(folder: &Path) -> Result<Vec<model::UploadAsset>> {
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct OpenAppInfo {
    pub name: String,
    pub title: String,
    pub path: String,
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

/// 获取指定窗口对应的应用信息（忽略本学习端自身窗口）。
pub(crate) unsafe fn window_app_info(hwnd: HWND) -> Option<OpenAppInfo> {
    if hwnd.is_null() {
        return None;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 || pid == GetCurrentProcessId() {
        return None;
    }
    let path = process_identity(pid).map(|(_, p)| p)?;
    let name = Path::new(&path)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    if name.is_empty() || name.eq_ignore_ascii_case("PinyinBreak.exe") {
        return None;
    }
    let title = truncate_chars(caption(hwnd).trim(), 80);
    Some(OpenAppInfo {
        name,
        title,
        path: truncate_chars(&path, 260),
    })
}

/// 列出当前桌面上可见的应用程序（按程序路径去重，最多 15 项，供家长后台查看与调控）。
pub(crate) unsafe fn list_open_apps() -> Vec<OpenAppInfo> {
    let mut raw: Vec<(String, String)> = vec![];
    EnumWindows(Some(collect), &mut raw as *mut _ as isize);
    let mut out: Vec<OpenAppInfo> = Vec::new();
    for (title, path) in raw {
        let name = Path::new(&path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if name.is_empty()
            || name.eq_ignore_ascii_case("PinyinBreak.exe")
            || name.eq_ignore_ascii_case("TextInputHost.exe")
            || name.eq_ignore_ascii_case("ApplicationFrameHost.exe")
        {
            continue;
        }
        if out.iter().any(|x| x.path.eq_ignore_ascii_case(&path)) {
            continue;
        }
        out.push(OpenAppInfo {
            name,
            title: truncate_chars(title.trim(), 80),
            path: truncate_chars(&path, 260),
        });
        if out.len() >= 15 {
            break;
        }
    }
    out
}

pub(crate) unsafe extern "system" fn collect(hwnd: HWND, list: isize) -> i32 {
    if IsWindowVisible(hwnd) != 0 {
        let title = caption(hwnd);
        // 新旧版共用窗口选择器，排除学习端自身，避免设置窗口被当作游戏计时。
        if !title.is_empty() && !matches!(title.as_str(), "学习端" | "学习休息站") {
            if let Some(path) = process_path(hwnd) {
                (*(list as *mut Vec<(String, String)>)).push((title, path))
            }
        }
    }
    1
}

/// 自启动仅写入当前用户的 Run 项。
pub(crate) fn set_autorun(enabled: bool) -> Result<()> {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")?
        .0;
    if enabled {
        key.set_value(
            "PinyinBreak",
            &format!("\"{}\"", std::env::current_exe()?.display()),
        )?
    } else if let Err(e) = key.delete_value("PinyinBreak") {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e.into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc_rec(pid: u32, ppid: u32, created: u64, path: &str) -> ProcRecord {
        ProcRecord {
            pid,
            ppid,
            created,
            path_lower: normalize_win_path(path),
        }
    }

    #[test]
    fn app_root_dir_handles_game_dirs_and_blocks_generic_folders() {
        assert_eq!(
            app_root_dir(r"C:\Program Files (x86)\Tencent\QQGameTempest\QQGame.exe").as_deref(),
            Some(r"c:\program files (x86)\tencent\qqgametempest\")
        );
        assert_eq!(
            app_root_dir(r"D:\QQGame\bin\QQGame.exe").as_deref(),
            Some(r"d:\qqgame\")
        );
        // bin 的上级若是通用目录（如 Tencent / Program Files），不能继续向上吞并其它软件
        assert_eq!(
            app_root_dir(r"C:\Program Files (x86)\Tencent\bin\App.exe").as_deref(),
            Some(r"c:\program files (x86)\tencent\bin\")
        );
        // 桌面、系统目录、根目录本身绝不作为通配安装目录
        assert_eq!(app_root_dir(r"C:\Windows\System32\notepad.exe"), None);
        assert_eq!(app_root_dir(r"C:\Users\kid\Desktop\game.exe"), None);
        assert_eq!(app_root_dir(r"D:\game.exe"), None);
    }

    #[test]
    fn tracks_launcher_child_process_chain_same_dir_and_survives_helper_exit() {
        let mut tracked = HashMap::new();
        let games = [r"C:\Program Files (x86)\Tencent\QQGameTempest\QQGame.exe"];

        // 1. QQ 游戏大厅启动中转进程，中转进程再拉起独立目录的子游戏，同时同目录还有服务拉起的子游戏
        let procs1 = vec![
            proc_rec(100, 4, 1000, r"C:\Windows\explorer.exe"),
            proc_rec(200, 100, 2000, r"C:\Program Files (x86)\Tencent\QQGameTempest\QQGame.exe"),
            proc_rec(201, 200, 2100, r"C:\Users\kid\AppData\Local\QQGame\QGameHelper.exe"),
            proc_rec(202, 201, 2200, r"D:\QQGameDownloads\Doudizhu\LordGame.exe"),
            // 由 explorer 启动、但位于同一安装目录树下的子游戏
            proc_rec(203, 100, 2300, r"C:\Program Files (x86)\Tencent\QQGameTempest\SubGames\MJ\MJ.exe"),
            // 大厅打开浏览器链接，不能误算作游戏
            proc_rec(204, 200, 2400, r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            // 微信等其它腾讯软件不能误匹配
            proc_rec(205, 100, 2500, r"C:\Program Files (x86)\Tencent\WeChat\WeChat.exe"),
            // 自身进程绝不追踪
            proc_rec(999, 200, 2600, r"C:\Program Files (x86)\Tencent\QQGameTempest\PinyinBreak.exe"),
        ];
        update_tracked_pids(&mut tracked, &procs1, &games, 999);
        assert!(tracked.contains_key(&200));
        assert!(tracked.contains_key(&201));
        assert!(tracked.contains_key(&202));
        assert!(tracked.contains_key(&203));
        assert!(!tracked.contains_key(&204));
        assert!(!tracked.contains_key(&205));
        assert!(!tracked.contains_key(&999));

        // 2. 大厅与中转进程退出后，仍在运行的子游戏 202 必须继续保持追踪！
        let procs2 = vec![
            proc_rec(100, 4, 1000, r"C:\Windows\explorer.exe"),
            proc_rec(202, 201, 2200, r"D:\QQGameDownloads\Doudizhu\LordGame.exe"),
            // 复用旧 PID 201 的不相关进程（创建时间变新），不能误认
            proc_rec(201, 100, 9000, r"C:\Windows\System32\calc.exe"),
        ];
        update_tracked_pids(&mut tracked, &procs2, &games, 999);
        assert!(tracked.contains_key(&202));
        assert!(!tracked.contains_key(&200));
        assert!(!tracked.contains_key(&201));
    }

    #[test]
    fn explicit_browser_config_still_tracks_directly() {
        let mut tracked = HashMap::new();
        let games = [r"C:\Program Files\Google\Chrome\Application\chrome.exe"];
        let procs = vec![proc_rec(
            500,
            100,
            5000,
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        )];
        update_tracked_pids(&mut tracked, &procs, &games, 999);
        assert!(tracked.contains_key(&500));
    }
}
