use crate::model::{self, Settings};
use anyhow::{ensure, Result};
use std::path::Path;
use windows::{
    core::{Interface, PCWSTR},
    Win32::{System::Com::*, UI::Shell::*},
};
use windows_sys::Win32::{
    Foundation::*,
    System::Threading::*,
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
pub(crate) unsafe fn process_path(hwnd: HWND) -> Option<String> {
    let mut id = 0;
    GetWindowThreadProcessId(hwnd, &mut id);
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
    if handle.is_null() {
        return None;
    }
    let mut buf = [0u16; 32768];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(handle);
    (ok != 0).then(|| decode(&buf))
}
pub(crate) unsafe fn matches_game(h: HWND, cfg: &Settings) -> bool {
    !h.is_null()
        && cfg.enabled
        && !cfg.pin_hash.is_empty()
        && (cfg.title_keyword.is_empty()
            || caption(h)
                .to_lowercase()
                .contains(&cfg.title_keyword.to_lowercase()))
        && process_path(h).is_some_and(|p| p.to_lowercase() == cfg.game_path.to_lowercase())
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
