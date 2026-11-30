//! The handful of Win32 calls we need, declared by hand (no external crates).
#![allow(non_snake_case, clippy::upper_case_acronyms, dead_code)]

use std::ffi::c_void;
use std::path::Path;

pub type HANDLE = *mut c_void;
pub type HWND = *mut c_void;
pub type HICON = *mut c_void;
pub type HMODULE = *mut c_void;

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, file: HANDLE, flags: u32) -> HMODULE;
    fn LoadLibraryW(name: *const u16) -> HMODULE;
    fn GetProcAddress(m: HMODULE, name: *const u8) -> *const c_void;
    fn FreeLibrary(m: HMODULE) -> i32;
    fn EnumResourceNamesW(m: HMODULE, ty: *const u16, f: unsafe extern "system" fn(HMODULE, *const u16, *const u16, isize) -> i32, l: isize) -> i32;
    fn FindResourceW(m: HMODULE, name: *const u16, ty: *const u16) -> HANDLE;
    fn LoadResource(m: HMODULE, r: HANDLE) -> HANDLE;
    fn LockResource(h: HANDLE) -> *const u8;
    fn SizeofResource(m: HMODULE, r: HANDLE) -> u32;
    fn BeginUpdateResourceW(file: *const u16, delete_existing: i32) -> HANDLE;
    fn UpdateResourceW(h: HANDLE, ty: *const u16, name: *const u16, lang: u16, data: *const c_void, size: u32) -> i32;
    fn EndUpdateResourceW(h: HANDLE, discard: i32) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(h: HWND, text: *const u16, caption: *const u16, ty: u32) -> i32;
    fn EnumWindows(f: unsafe extern "system" fn(HWND, isize) -> i32, l: isize) -> i32;
    fn GetWindowThreadProcessId(h: HWND, pid: *mut u32) -> u32;
    fn IsWindowVisible(h: HWND) -> i32;
    fn GetWindow(h: HWND, cmd: u32) -> HWND;
    fn SetWindowTextW(h: HWND, s: *const u16) -> i32;
    fn GetWindowTextW(h: HWND, s: *mut u16, n: i32) -> i32;
    fn SendMessageW(h: HWND, msg: u32, w: usize, l: isize) -> isize;
    fn GetAsyncKeyState(key: i32) -> i16;
}

#[link(name = "shell32")]
extern "system" {
    fn ExtractIconExW(file: *const u16, index: i32, large: *mut HICON, small: *mut HICON, n: u32) -> u32;
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_path(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

const fn int_resource(id: u16) -> *const u16 {
    id as usize as *const u16
}
const RT_ICON: *const u16 = int_resource(3);
const RT_GROUP_ICON: *const u16 = int_resource(14);

// ---------------------------------------------------------------- console

#[link(name = "kernel32")]
extern "system" {
    fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetStdHandle(n: u32) -> HANDLE;
    fn GetConsoleMode(h: HANDLE, mode: *mut u32) -> i32;
    fn SetConsoleMode(h: HANDLE, mode: u32) -> i32;
    fn SetConsoleOutputCP(cp: u32) -> i32;
    fn ReadConsoleInputW(h: HANDLE, rec: *mut InputRecord, n: u32, read: *mut u32) -> i32;
    fn FlushConsoleInputBuffer(h: HANDLE) -> i32;
}

const STD_INPUT: u32 = -10i32 as u32;
const STD_OUTPUT: u32 = -11i32 as u32;

/// Enables color codes (virtual terminal sequences) and UTF-8 on the console.
/// False if stdout isn't a console window.
pub fn enable_fancy_console() -> bool {
    unsafe {
        let out = GetStdHandle(STD_OUTPUT);
        let mut mode = 0u32;
        if out.is_null() || GetConsoleMode(out, &mut mode) == 0 {
            return false;
        }
        const ENABLE_PROCESSED_OUTPUT: u32 = 0x1;
        const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x4;
        if SetConsoleMode(out, mode | ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING) == 0 {
            return false;
        }
        SetConsoleOutputCP(65001);
        true
    }
}

pub fn stdin_is_console() -> bool {
    let mut mode = 0u32;
    unsafe { GetConsoleMode(GetStdHandle(STD_INPUT), &mut mode) != 0 }
}

#[repr(C)]
struct InputRecord {
    event_type: u16,
    _pad: u16,
    key_down: i32,
    repeat: u16,
    vk: u16,
    scan: u16,
    ch: u16,
    ctrl: u32,
}

pub enum Key {
    Up,
    Down,
    Enter,
    Escape,
    Char(char),
    Other,
}

/// Waits for one key press on the console.
pub fn read_key() -> Option<Key> {
    unsafe {
        let h = GetStdHandle(STD_INPUT);
        loop {
            let mut rec: InputRecord = std::mem::zeroed();
            let mut n = 0u32;
            if ReadConsoleInputW(h, &mut rec, 1, &mut n) == 0 {
                return None;
            }
            if n == 0 || rec.event_type != 1 || rec.key_down == 0 {
                continue; // not a key press
            }
            return Some(match rec.vk {
                0x26 => Key::Up,
                0x28 => Key::Down,
                0x0D => Key::Enter,
                0x1B => Key::Escape,
                _ => char::from_u32(rec.ch as u32).filter(|c| *c != '\0').map(Key::Char).unwrap_or(Key::Other),
            });
        }
    }
}

/// Drops pending key presses (so a menu choice doesn't leak into the next prompt).
pub fn flush_input() {
    unsafe {
        FlushConsoleInputBuffer(GetStdHandle(STD_INPUT));
    }
}

/// True if no other process shares our console, i.e. the patcher was started by
/// double-clicking it (so it should wait for Enter before its window closes).
pub fn console_is_ours() -> bool {
    let mut buf = [0u32; 4];
    unsafe { GetConsoleProcessList(buf.as_mut_ptr(), 4) <= 1 }
}

// ---------------------------------------------------------------- dialogs

pub fn message_box(title: &str, text: &str, flags: u32) -> i32 {
    let (t, c) = (wide(text), wide(title));
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), flags) }
}
pub const MB_ICONERROR: u32 = 0x10;
pub const MB_ICONQUESTION: u32 = 0x20;
pub const MB_YESNOCANCEL: u32 = 0x3;
pub const IDYES: i32 = 6;
pub const IDNO: i32 = 7;

#[repr(C, packed(1))]
struct TaskDialogButton {
    id: i32,
    text: *const u16,
}

#[repr(C, packed(1))]
struct TaskDialogConfig {
    cb_size: u32,
    hwnd_parent: HWND,
    h_instance: HANDLE,
    flags: i32,
    common_buttons: i32,
    window_title: *const u16,
    main_icon: HICON,
    main_instruction: *const u16,
    content: *const u16,
    c_buttons: u32,
    buttons: *const TaskDialogButton,
    default_button: i32,
    c_radio: u32,
    radio: *const TaskDialogButton,
    default_radio: i32,
    verification_text: *const u16,
    expanded_info: *const u16,
    expanded_ctrl: *const u16,
    collapsed_ctrl: *const u16,
    footer_icon: HICON,
    footer: *const u16,
    callback: *const c_void,
    callback_data: isize,
    cx_width: u32,
}

type TaskDialogIndirectFn = unsafe extern "system" fn(*const TaskDialogConfig, *mut i32, *mut i32, *mut i32) -> i32;

pub struct Choice {
    pub button: i32, // index into the given buttons, or -1 for cancel
    pub remember: bool,
}

/// Modern dialog with big "command link" buttons and a "remember" checkbox.
/// Returns None if the task dialog isn't available (caller falls back).
pub fn choose(title: &str, heading: &str, body: &str, buttons: &[&str], remember_text: &str, icon: HICON) -> Option<Choice> {
    unsafe {
        let dll = LoadLibraryW(wide("comctl32.dll").as_ptr());
        if dll.is_null() {
            return None;
        }
        let f = GetProcAddress(dll, b"TaskDialogIndirect\0".as_ptr());
        if f.is_null() {
            return None;
        }
        let f: TaskDialogIndirectFn = std::mem::transmute(f);
        let texts: Vec<Vec<u16>> = buttons.iter().map(|b| wide(b)).collect();
        let btns: Vec<TaskDialogButton> = texts.iter().enumerate().map(|(i, t)| TaskDialogButton { id: 100 + i as i32, text: t.as_ptr() }).collect();
        let (wt, wh, wb, wr) = (wide(title), wide(heading), wide(body), wide(remember_text));
        let verification = if remember_text.is_empty() { std::ptr::null() } else { wr.as_ptr() };
        const TDF_USE_HICON_MAIN: i32 = 0x2;
        const TDF_ALLOW_DIALOG_CANCELLATION: i32 = 0x8;
        const TDF_USE_COMMAND_LINKS: i32 = 0x10;
        const TDCBF_CANCEL_BUTTON: i32 = 0x8;
        let cfg = TaskDialogConfig {
            cb_size: std::mem::size_of::<TaskDialogConfig>() as u32,
            hwnd_parent: std::ptr::null_mut(),
            h_instance: std::ptr::null_mut(),
            flags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_USE_COMMAND_LINKS | if icon.is_null() { 0 } else { TDF_USE_HICON_MAIN },
            common_buttons: TDCBF_CANCEL_BUTTON,
            window_title: wt.as_ptr(),
            main_icon: icon,
            main_instruction: wh.as_ptr(),
            content: wb.as_ptr(),
            c_buttons: btns.len() as u32,
            buttons: btns.as_ptr(),
            default_button: 100,
            c_radio: 0,
            radio: std::ptr::null(),
            default_radio: 0,
            verification_text: verification,
            expanded_info: std::ptr::null(),
            expanded_ctrl: std::ptr::null(),
            collapsed_ctrl: std::ptr::null(),
            footer_icon: std::ptr::null_mut(),
            footer: std::ptr::null(),
            callback: std::ptr::null(),
            callback_data: 0,
            cx_width: 0,
        };
        let (mut pressed, mut radio, mut verified) = (0i32, 0i32, 0i32);
        let hr = f(&cfg, &mut pressed, &mut radio, &mut verified);
        FreeLibrary(dll);
        if hr != 0 {
            return None;
        }
        let idx = pressed - 100;
        Some(Choice { button: if idx >= 0 && (idx as usize) < buttons.len() { idx } else { -1 }, remember: verified != 0 })
    }
}

#[link(name = "advapi32")]
extern "system" {
    fn RegGetValueW(key: isize, sub: *const u16, value: *const u16, flags: u32, ty: *mut u32, data: *mut c_void, size: *mut u32) -> i32;
}

fn reg_string(root: isize, sub: &str, value: &str) -> Option<String> {
    const RRF_RT_REG_SZ: u32 = 0x2;
    let (s, v) = (wide(sub), wide(value));
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(root, s.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut c_void, &mut size) };
    if r != 0 {
        return None;
    }
    let n = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..n]))
}

/// Location of Steam's 64-bit client library.
pub fn steamclient64_path() -> Option<std::path::PathBuf> {
    const HKCU: isize = 0x8000_0001u32 as i32 as isize;
    const HKLM: isize = 0x8000_0002u32 as i32 as isize;
    let candidates = [
        reg_string(HKCU, r"Software\Valve\Steam\ActiveProcess", "SteamClientDll64").map(std::path::PathBuf::from),
        reg_string(HKCU, r"Software\Valve\Steam", "SteamPath").map(|p| std::path::PathBuf::from(p.replace('/', r"\")).join("steamclient64.dll")),
        reg_string(HKLM, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath").map(|p| std::path::PathBuf::from(p).join("steamclient64.dll")),
    ];
    candidates.into_iter().flatten().find(|p| p.is_file())
}

/// Loads a DLL so that its own dependencies are found next to it.
pub fn load_library_with_deps(path: &Path) -> HMODULE {
    const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x8;
    unsafe { LoadLibraryExW(wide_path(path).as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) }
}

/// A small window with a moving progress bar and a Cancel button, shown until 'done'
/// becomes true. Returns true if it closed because 'done' was set, false if the user
/// cancelled. Without task dialogs it just waits.
pub fn progress(title: &str, heading: &str, body: &str, icon: HICON, done: &std::sync::atomic::AtomicBool) -> bool {
    use std::sync::atomic::Ordering;
    unsafe extern "system" fn callback(hwnd: HWND, msg: u32, _w: usize, _l: isize, data: isize) -> i32 {
        const TDN_CREATED: u32 = 0;
        const TDN_TIMER: u32 = 4;
        const TDM_CLICK_BUTTON: u32 = 0x0400 + 102;
        const TDM_SET_PROGRESS_BAR_MARQUEE: u32 = 0x0400 + 107;
        let done = &*(data as *const std::sync::atomic::AtomicBool);
        match msg {
            TDN_CREATED => {
                SendMessageW(hwnd, TDM_SET_PROGRESS_BAR_MARQUEE, 1, 0);
            }
            TDN_TIMER if done.load(Ordering::Relaxed) => {
                SendMessageW(hwnd, TDM_CLICK_BUTTON, 2, 0); // close the dialog
            }
            _ => {}
        }
        0
    }
    unsafe {
        let dll = LoadLibraryW(wide("comctl32.dll").as_ptr());
        let f = if dll.is_null() { std::ptr::null() } else { GetProcAddress(dll, b"TaskDialogIndirect\0".as_ptr()) };
        if f.is_null() {
            while !done.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            return true;
        }
        let f: TaskDialogIndirectFn = std::mem::transmute(f);
        let (wt, wh, wb) = (wide(title), wide(heading), wide(body));
        const TDF_USE_HICON_MAIN: i32 = 0x2;
        const TDF_ALLOW_DIALOG_CANCELLATION: i32 = 0x8;
        const TDF_SHOW_MARQUEE_PROGRESS_BAR: i32 = 0x0400;
        const TDF_CALLBACK_TIMER: i32 = 0x0800;
        const TDCBF_CANCEL_BUTTON: i32 = 0x8;
        let cfg = TaskDialogConfig {
            cb_size: std::mem::size_of::<TaskDialogConfig>() as u32,
            hwnd_parent: std::ptr::null_mut(),
            h_instance: std::ptr::null_mut(),
            flags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_SHOW_MARQUEE_PROGRESS_BAR | TDF_CALLBACK_TIMER | if icon.is_null() { 0 } else { TDF_USE_HICON_MAIN },
            common_buttons: TDCBF_CANCEL_BUTTON,
            window_title: wt.as_ptr(),
            main_icon: icon,
            main_instruction: wh.as_ptr(),
            content: wb.as_ptr(),
            c_buttons: 0,
            buttons: std::ptr::null(),
            default_button: 0,
            c_radio: 0,
            radio: std::ptr::null(),
            default_radio: 0,
            verification_text: std::ptr::null(),
            expanded_info: std::ptr::null(),
            expanded_ctrl: std::ptr::null(),
            collapsed_ctrl: std::ptr::null(),
            footer_icon: std::ptr::null_mut(),
            footer: std::ptr::null(),
            callback: callback as *const c_void,
            callback_data: done as *const std::sync::atomic::AtomicBool as isize,
            cx_width: 0,
        };
        let (mut pressed, mut radio, mut verified) = (0i32, 0i32, 0i32);
        f(&cfg, &mut pressed, &mut radio, &mut verified);
        FreeLibrary(dll);
        done.load(Ordering::Relaxed)
    }
}

pub fn load_library(path: &Path) -> HMODULE {
    unsafe { LoadLibraryW(wide_path(path).as_ptr()) }
}

pub fn proc_address(m: HMODULE, name_nul: &[u8]) -> *const c_void {
    unsafe { GetProcAddress(m, name_nul.as_ptr()) }
}

pub fn shift_held() -> bool {
    unsafe { (GetAsyncKeyState(0x10) as u16 & 0x8000) != 0 }
}

// ---------------------------------------------------------------- icons

pub struct Icons {
    pub big: HICON,
    pub small: HICON,
}

pub fn load_icons(exe: &Path) -> Option<Icons> {
    let p = wide_path(exe);
    let (mut big, mut small): (HICON, HICON) = (std::ptr::null_mut(), std::ptr::null_mut());
    let n = unsafe { ExtractIconExW(p.as_ptr(), 0, &mut big, &mut small, 1) };
    if n == 0 || (big.is_null() && small.is_null()) {
        return None;
    }
    Some(Icons { big, small })
}

/// Gives every visible top-level window of process 'pid' our title and icon.
pub fn decorate_windows(pid: u32, title: &str, icons: Option<&Icons>) -> usize {
    struct Ctx {
        pid: u32,
        found: Vec<HWND>,
    }
    unsafe extern "system" fn cb(h: HWND, l: isize) -> i32 {
        let ctx = &mut *(l as *mut Ctx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, &mut pid);
        if pid == ctx.pid && IsWindowVisible(h) != 0 && GetWindow(h, 4).is_null() {
            ctx.found.push(h);
        }
        1
    }
    let mut ctx = Ctx { pid, found: Vec::new() };
    unsafe { EnumWindows(cb, &mut ctx as *mut Ctx as isize) };
    let want = wide(title);
    for &h in &ctx.found {
        let mut buf = [0u16; 512];
        let n = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), 512) } as usize;
        if buf[..n] != want[..want.len() - 1] {
            unsafe { SetWindowTextW(h, want.as_ptr()) };
        }
        if let Some(i) = icons {
            const WM_SETICON: u32 = 0x80;
            unsafe {
                SendMessageW(h, WM_SETICON, 1, i.big as isize);
                SendMessageW(h, WM_SETICON, 0, (if i.small.is_null() { i.big } else { i.small }) as isize);
            }
        }
    }
    ctx.found.len()
}

/// Copies the main icon group from 'src_exe' into 'dst_exe' (so the launcher
/// shows the user's own game icon in Explorer). Uses the user's own files.
pub fn copy_exe_icon(src_exe: &Path, dst_exe: &Path) -> Result<(), String> {
    unsafe {
        const LOAD_LIBRARY_AS_DATAFILE: u32 = 0x2;
        const LOAD_LIBRARY_AS_IMAGE_RESOURCE: u32 = 0x20;
        let m = LoadLibraryExW(wide_path(src_exe).as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE);
        if m.is_null() {
            return Err("can't open game exe".into());
        }
        enum Name {
            Id(u16),
            Str(Vec<u16>),
        }
        unsafe extern "system" fn first(_m: HMODULE, _t: *const u16, name: *const u16, l: isize) -> i32 {
            let out = &mut *(l as *mut Option<Name>);
            if (name as usize) >> 16 == 0 {
                *out = Some(Name::Id(name as usize as u16));
            } else {
                let mut v = Vec::new();
                let mut p = name;
                while *p != 0 {
                    v.push(*p);
                    p = p.add(1);
                }
                v.push(0);
                *out = Some(Name::Str(v));
            }
            0 // stop after the first group
        }
        let mut name: Option<Name> = None;
        EnumResourceNamesW(m, RT_GROUP_ICON, first, &mut name as *mut Option<Name> as isize);
        let res = |ty: *const u16, n: *const u16| -> Option<Vec<u8>> {
            let r = FindResourceW(m, n, ty);
            if r.is_null() {
                return None;
            }
            let size = SizeofResource(m, r) as usize;
            let p = LockResource(LoadResource(m, r));
            if p.is_null() {
                return None;
            }
            Some(std::slice::from_raw_parts(p, size).to_vec())
        };
        let group = match &name {
            Some(Name::Id(id)) => res(RT_GROUP_ICON, int_resource(*id)),
            Some(Name::Str(s)) => res(RT_GROUP_ICON, s.as_ptr()),
            None => None,
        };
        let Some(mut group) = group else {
            FreeLibrary(m);
            return Err("game exe has no icon".into());
        };
        let count = u16::from_le_bytes([group[4], group[5]]) as usize;
        let mut images = Vec::new();
        for i in 0..count {
            let off = 6 + i * 14;
            if off + 14 > group.len() {
                break;
            }
            let id = u16::from_le_bytes([group[off + 12], group[off + 13]]);
            if let Some(img) = res(RT_ICON, int_resource(id)) {
                let new_id = (i + 1) as u16;
                group[off + 12..off + 14].copy_from_slice(&new_id.to_le_bytes());
                images.push((new_id, img));
            }
        }
        FreeLibrary(m);
        let h = BeginUpdateResourceW(wide_path(dst_exe).as_ptr(), 0);
        if h.is_null() {
            return Err("can't update launcher resources".into());
        }
        let mut ok = true;
        for (id, img) in &images {
            ok &= UpdateResourceW(h, RT_ICON, int_resource(*id), 0, img.as_ptr() as *const c_void, img.len() as u32) != 0;
        }
        ok &= UpdateResourceW(h, RT_GROUP_ICON, int_resource(1), 0, group.as_ptr() as *const c_void, group.len() as u32) != 0;
        if EndUpdateResourceW(h, if ok { 0 } else { 1 }) == 0 || !ok {
            return Err("writing icon failed".into());
        }
        Ok(())
    }
}
