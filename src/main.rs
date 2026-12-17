#![windows_subsystem = "windows"]
mod cloud;
mod media;
mod model;
mod paint;
mod settings;
use anyhow::{ensure, Result};
use model::{Session, Settings};
use std::{
    cell::RefCell,
    collections::VecDeque,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::mpsc,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{
        Input::{
            Ime::{ImmAssociateContext, ImmAssociateContextEx, IACE_DEFAULT},
            KeyboardAndMouse::*,
        },
        Shell::*,
        WindowsAndMessaging::*,
    },
};
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn decode(b: &[u16]) -> String {
    String::from_utf16_lossy(b.split(|x| *x == 0).next().unwrap_or_default())
}
unsafe fn caption(h: HWND) -> String {
    let mut b = vec![0; GetWindowTextLengthW(h) as usize + 1];
    GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32);
    decode(&b)
}
unsafe fn workarea() -> RECT {
    let mut r = RECT::default();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut _ as _, 0);
    r
}
unsafe fn process_path(hwnd: HWND) -> Option<String> {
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
unsafe fn window(ex: u32, style: u32, x: i32, y: i32, w: i32, h: i32) -> HWND {
    CreateWindowExW(
        ex,
        wide("PinyinBreak2").as_ptr(),
        wide("学习休息站").as_ptr(),
        style,
        x,
        y,
        w,
        h,
        null_mut(),
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    )
}
mod app;
fn main() {
    unsafe {
        windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
        if let Err(e) = app::run() {
            MessageBoxW(
                null_mut(),
                wide(&e.to_string()).as_ptr(),
                wide("学习休息站").as_ptr(),
                MB_ICONERROR,
            );
        }
    }
}
