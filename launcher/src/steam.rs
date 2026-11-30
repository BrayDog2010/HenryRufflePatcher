//! Steam achievements for the Ruffle version.
//!
//! Ruffle can't talk to Steam, so the launcher does it: the game records every
//! achievement it unlocks in its save (ach.sav, stored by Ruffle in a .sol file);
//! we watch that file and unlock the same achievements through Steam's 64-bit client
//! library. Only achievements the player actually earned in the game are set.

use crate::inflate;
use crate::win;
use std::collections::BTreeSet;
use std::ffi::{c_char, c_void, CString};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Steam's own 64-bit client library is used directly (the game only ships a 32-bit
/// steam_api.dll). Interfaces are C++ objects; we call them through their vtables
/// using the slot numbers from the Steamworks SDK headers for these interface versions.
const CLIENT_VERSION: &[u8] = b"SteamClient017\0";
const USERSTATS_VERSION: &[u8] = b"STEAMUSERSTATS_INTERFACE_VERSION011\0";

// ISteamClient017 slots
const CLIENT_CREATE_PIPE: usize = 0;
const CLIENT_RELEASE_PIPE: usize = 1;
const CLIENT_CONNECT_GLOBAL_USER: usize = 2;
const CLIENT_RELEASE_USER: usize = 4;
const CLIENT_GET_USERSTATS: usize = 13;
// ISteamUserStats011 slots (only these are ever called)
const STATS_REQUEST_CURRENT: usize = 0;
const STATS_GET_ACHIEVEMENT: usize = 6;
const STATS_SET_ACHIEVEMENT: usize = 7;
const STATS_CLEAR_ACHIEVEMENT: usize = 8;
const STATS_STORE: usize = 10;
const STATS_NUM_ACHIEVEMENTS: usize = 14;
const STATS_ACHIEVEMENT_NAME: usize = 15;

#[repr(C)]
struct CallbackMsg {
    user: i32,
    id: i32,
    param: *mut u8,
    size: i32,
}

type FnCreateInterface = unsafe extern "C" fn(*const c_char, *mut i32) -> *mut c_void;
type FnGetCallback = unsafe extern "C" fn(i32, *mut CallbackMsg) -> u8;
type FnFreeCallback = unsafe extern "C" fn(i32) -> u8;

pub struct Steam {
    client: *mut c_void,
    stats: *mut c_void,
    pipe: i32,
    user: i32,
    get_callback: FnGetCallback,
    free_callback: FnFreeCallback,
    requested: bool,
}

unsafe fn slot<T: Copy>(obj: *mut c_void, index: usize) -> T {
    let vtable = *(obj as *const *const *const c_void);
    std::mem::transmute_copy::<*const c_void, T>(&*vtable.add(index))
}

unsafe fn sym<T: Copy>(m: win::HMODULE, name: &[u8]) -> Result<T, String> {
    let p = win::proc_address(m, name);
    if p.is_null() {
        return Err(format!("steamclient64.dll has no {}", String::from_utf8_lossy(&name[..name.len() - 1])));
    }
    Ok(std::mem::transmute_copy::<*const c_void, T>(&p))
}

impl Steam {
    pub fn connect() -> Result<Steam, String> {
        let dll = win::steamclient64_path().ok_or("Steam isn't installed (steamclient64.dll not found)")?;
        let m = win::load_library_with_deps(&dll);
        if m.is_null() {
            return Err(format!("can't load {}", dll.display()));
        }
        unsafe {
            let create: FnCreateInterface = sym(m, b"CreateInterface\0")?;
            let get_callback: FnGetCallback = sym(m, b"Steam_BGetCallback\0")?;
            let free_callback: FnFreeCallback = sym(m, b"Steam_FreeLastCallback\0")?;
            let client = create(CLIENT_VERSION.as_ptr() as *const c_char, std::ptr::null_mut());
            if client.is_null() {
                return Err("Steam client interface not available".into());
            }
            let create_pipe: unsafe extern "C" fn(*mut c_void) -> i32 = slot(client, CLIENT_CREATE_PIPE);
            let pipe = create_pipe(client);
            if pipe == 0 {
                return Err("couldn't connect to Steam (is Steam running?)".into());
            }
            let connect_user: unsafe extern "C" fn(*mut c_void, i32) -> i32 = slot(client, CLIENT_CONNECT_GLOBAL_USER);
            let user = connect_user(client, pipe);
            if user == 0 {
                let release_pipe: unsafe extern "C" fn(*mut c_void, i32) -> u8 = slot(client, CLIENT_RELEASE_PIPE);
                release_pipe(client, pipe);
                return Err("couldn't connect to the Steam user (is Steam running and logged in?)".into());
            }
            let get_stats: unsafe extern "C" fn(*mut c_void, i32, i32, *const c_char) -> *mut c_void = slot(client, CLIENT_GET_USERSTATS);
            let stats = get_stats(client, user, pipe, USERSTATS_VERSION.as_ptr() as *const c_char);
            let s = Steam { client, stats, pipe, user, get_callback, free_callback, requested: false };
            if stats.is_null() {
                return Err("couldn't get ISteamUserStats".into());
            }
            Ok(s)
        }
    }

    fn pump(&self) {
        let mut msg = CallbackMsg { user: 0, id: 0, param: std::ptr::null_mut(), size: 0 };
        unsafe {
            while (self.get_callback)(self.pipe, &mut msg) != 0 {
                (self.free_callback)(self.pipe);
            }
        }
    }

    fn num(&self) -> u32 {
        unsafe {
            let f: unsafe extern "C" fn(*mut c_void) -> u32 = slot(self.stats, STATS_NUM_ACHIEVEMENTS);
            f(self.stats)
        }
    }

    /// Pump Steam callbacks; true once the player's stats/achievements are loaded.
    pub fn tick(&mut self) -> bool {
        unsafe {
            if !self.requested {
                let f: unsafe extern "C" fn(*mut c_void) -> u8 = slot(self.stats, STATS_REQUEST_CURRENT);
                f(self.stats);
                self.requested = true;
            }
        }
        self.pump();
        self.num() > 0
    }

    pub fn all_names(&self) -> Vec<String> {
        unsafe {
            let f: unsafe extern "C" fn(*mut c_void, u32) -> *const c_char = slot(self.stats, STATS_ACHIEVEMENT_NAME);
            (0..self.num())
                .filter_map(|i| {
                    let p = f(self.stats, i);
                    (!p.is_null()).then(|| std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned())
                })
                .collect()
        }
    }

    /// Some(true/false) = unlocked or not; None = unknown achievement name.
    pub fn is_unlocked(&self, name: &str) -> Option<bool> {
        let c = CString::new(name).ok()?;
        let mut done = 0u8;
        unsafe {
            let f: unsafe extern "C" fn(*mut c_void, *const c_char, *mut u8) -> u8 = slot(self.stats, STATS_GET_ACHIEVEMENT);
            (f(self.stats, c.as_ptr(), &mut done) != 0).then_some(done != 0)
        }
    }

    pub fn unlock(&self, name: &str) -> bool {
        let Ok(c) = CString::new(name) else { return false };
        unsafe {
            let f: unsafe extern "C" fn(*mut c_void, *const c_char) -> u8 = slot(self.stats, STATS_SET_ACHIEVEMENT);
            f(self.stats, c.as_ptr()) != 0
        }
    }

    fn relock(&self, name: &str) -> bool {
        let Ok(c) = CString::new(name) else { return false };
        unsafe {
            let f: unsafe extern "C" fn(*mut c_void, *const c_char) -> u8 = slot(self.stats, STATS_CLEAR_ACHIEVEMENT);
            f(self.stats, c.as_ptr()) != 0
        }
    }

    pub fn store(&self) {
        unsafe {
            let f: unsafe extern "C" fn(*mut c_void) -> u8 = slot(self.stats, STATS_STORE);
            f(self.stats);
        }
    }
}

impl Drop for Steam {
    fn drop(&mut self) {
        self.pump();
        unsafe {
            let release_user: unsafe extern "C" fn(*mut c_void, i32, i32) = slot(self.client, CLIENT_RELEASE_USER);
            release_user(self.client, self.pipe, self.user);
            let release_pipe: unsafe extern "C" fn(*mut c_void, i32) -> u8 = slot(self.client, CLIENT_RELEASE_PIPE);
            release_pipe(self.client, self.pipe);
        }
    }
}

/// When the launcher wasn't started by Steam, tell steam_api which game this is
/// (read from Steam's own appmanifest for this install folder).
pub fn ensure_app_id(game_root: &Path) {
    if std::env::var_os("SteamAppId").is_some() {
        return;
    }
    let Some(folder) = game_root.file_name().map(|s| s.to_string_lossy().to_ascii_lowercase()) else { return };
    let Some(steamapps) = game_root.parent().and_then(Path::parent) else { return };
    let Ok(dir) = fs::read_dir(steamapps) else { return };
    for e in dir.filter_map(|e| e.ok()) {
        let name = e.file_name().to_string_lossy().into_owned();
        if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
            continue;
        }
        let Ok(text) = fs::read_to_string(e.path()) else { continue };
        let field = |key: &str| {
            text.lines().find_map(|l| {
                let parts: Vec<&str> = l.split('"').collect();
                (parts.len() >= 4 && parts[1].eq_ignore_ascii_case(key)).then(|| parts[3].to_string())
            })
        };
        if field("installdir").map(|d| d.to_ascii_lowercase()) == Some(folder.clone()) {
            if let Some(id) = field("appid") {
                std::env::set_var("SteamAppId", &id);
                std::env::set_var("SteamGameId", &id);
            }
            return;
        }
    }
}

// ------------------------------------------------------------------ save file

/// Achievement names recorded in the game's ach.sav, read from Ruffle's .sol file.
pub fn read_achievements(sol: &Path) -> Option<Vec<String>> {
    Some(read_save_strings(sol, "k_store_ach_sav")?.into_iter().filter_map(|s| s.strip_prefix("a_").map(str::to_string)).collect())
}

/// The list of writeUTF strings in one of the game's save files inside Ruffle's .sol.
pub fn read_save_strings(sol: &Path, key: &str) -> Option<Vec<String>> {
    let d = fs::read(sol).ok()?;
    let key = key.as_bytes();
    let mut pos = d.windows(key.len()).position(|w| w == key)? + key.len();
    if *d.get(pos)? != 0x06 {
        return None; // not an AMF3 string value
    }
    pos += 1;
    let (flag, n) = read_u29(&d[pos..])?;
    if flag & 1 == 0 {
        return None; // string reference (not expected here)
    }
    pos += n;
    let text = d.get(pos..pos + (flag >> 1) as usize)?;
    if text == b"#deleted" {
        return Some(Vec::new());
    }
    let raw = base64_decode(text)?;
    let data = inflate::inflate(&raw, raw.len() * 8).ok()?;
    let mut out = Vec::new();
    let mut p = 0;
    while p + 2 <= data.len() {
        let len = u16::from_be_bytes([data[p], data[p + 1]]) as usize;
        p += 2;
        out.push(String::from_utf8_lossy(data.get(p..p + len)?).into_owned());
        p += len;
    }
    Some(out)
}

fn read_u29(d: &[u8]) -> Option<(u32, usize)> {
    let mut v: u32 = 0;
    for i in 0..4 {
        let b = *d.get(i)? as u32;
        if i == 3 {
            return Some(((v << 8) | b, 4));
        }
        v = (v << 7) | (b & 0x7f);
        if b & 0x80 == 0 {
            return Some((v, i + 1));
        }
    }
    None
}

fn base64_decode(s: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut buf, mut bits) = (0u32, 0u32);
    for &c in s {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => continue,
        } as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

// ------------------------------------------------------------------ bridge

pub struct Bridge {
    steam: Steam,
    sol: PathBuf,
    last_seen: Option<SystemTime>,
    pending: BTreeSet<String>,
    handled: BTreeSet<String>,
    log: Log,
}

impl Bridge {
    pub fn start(sol: PathBuf, log: Log) -> Option<Bridge> {
        match Steam::connect() {
            Ok(steam) => {
                log.line("Steam connected; watching for achievements");
                Some(Bridge { steam, sol, last_seen: None, pending: BTreeSet::new(), handled: BTreeSet::new(), log })
            }
            Err(e) => {
                log.line(&format!("Steam achievements disabled: {e}"));
                None
            }
        }
    }

    /// Call about once a second while the game runs (and once more after it exits).
    pub fn poll(&mut self) {
        let modified = fs::metadata(&self.sol).and_then(|m| m.modified()).ok();
        if modified.is_some() && modified != self.last_seen {
            self.last_seen = modified;
            if let Some(names) = read_achievements(&self.sol) {
                for n in names {
                    if !self.handled.contains(&n) {
                        self.pending.insert(n);
                    }
                }
            }
        }
        if !self.steam.tick() || self.pending.is_empty() {
            return;
        }
        let mut changed = false;
        for name in std::mem::take(&mut self.pending) {
            match self.steam.is_unlocked(&name) {
                Some(true) => {}
                Some(false) => {
                    if self.steam.unlock(&name) {
                        self.log.line(&format!("unlocked on Steam: {name}"));
                        changed = true;
                    }
                }
                None => self.log.line(&format!("not a Steam achievement, skipped: {name}")),
            }
            self.handled.insert(name);
        }
        if changed {
            self.steam.store();
        }
    }

    /// Final sync after the game has closed (Ruffle writes its save on exit).
    pub fn finish(mut self) {
        for _ in 0..20 {
            self.poll();
            if self.steam.tick() && self.pending.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
}

/// Small log next to Ruffle, overwritten each launch (helps if something goes wrong).
pub struct Log(Option<PathBuf>);

impl Log {
    pub fn new(path: PathBuf) -> Log {
        let ok = fs::write(&path, "").is_ok();
        Log(ok.then_some(path))
    }
    pub fn line(&self, s: &str) {
        if let Some(p) = &self.0 {
            if let Ok(mut f) = fs::OpenOptions::new().append(true).open(p) {
                let _ = writeln!(f, "{s}");
            }
        }
    }
}

/// --steam-selftest: read-only check that the Steam connection works.
pub fn selftest(sol: &Path) -> String {
    let mut out = String::new();
    match Steam::connect() {
        Err(e) => out += &format!("connect: FAILED: {e}\n"),
        Ok(mut s) => {
            out += "connect: ok\n";
            let mut ready = false;
            for _ in 0..50 {
                if s.tick() {
                    ready = true;
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            out += &format!("stats loaded: {ready}\n");
            let names = s.all_names();
            let unlocked = names.iter().filter(|n| s.is_unlocked(n) == Some(true)).count();
            out += &format!("achievements: {} total, {} unlocked on Steam\n", names.len(), unlocked);
            out += &format!("names: {:?}\n", names);
            out += &format!("unlocked: {:?}\n", names.iter().filter(|n| s.is_unlocked(n) == Some(true)).collect::<Vec<_>>());
        }
    }
    match read_achievements(sol) {
        Some(v) => out += &format!("ruffle save: {} achievements recorded: {:?}\n", v.len(), v),
        None => out += &format!("ruffle save: no achievements recorded yet ({})\n", sol.display()),
    }
    if let Some(v) = read_save_strings(sol, "k_store_main_sav") {
        out += &format!("ruffle save: main.sav parsed OK ({} entries, e.g. {:?})\n", v.len(), v.iter().take(4).collect::<Vec<_>>());
    }
    out
}

// ------------------------------------------------------------------ manual test

/// --steam-test-unlock [name|random] / --steam-test-relock name
/// Unlocks (or re-locks) one achievement directly, to test the Steam side.
pub fn test_unlock(name: &str, relock: bool) -> String {
    let mut s = match Steam::connect() {
        Ok(s) => s,
        Err(e) => return format!("connect: FAILED: {e}\n"),
    };
    let mut ready = false;
    for _ in 0..50 {
        if s.tick() {
            ready = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if !ready {
        return "stats didn't load from Steam\n".into();
    }
    let target = if name == "random" {
        let locked: Vec<String> = s.all_names().into_iter().filter(|n| s.is_unlocked(n) == Some(false)).collect();
        if locked.is_empty() {
            return "you already have every achievement\n".into();
        }
        let seed = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        locked[(seed % locked.len() as u128) as usize].clone()
    } else {
        name.to_string()
    };
    let before = s.is_unlocked(&target);
    let ok = if relock { s.relock(&target) } else { s.unlock(&target) };
    s.store();
    for _ in 0..30 {
        s.pump();
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    format!(
        "achievement: {target}\nbefore: {}\n{}: {}\nafter: {}\n",
        fmt_state(before),
        if relock { "clear" } else { "set" },
        if ok { "ok" } else { "FAILED" },
        fmt_state(s.is_unlocked(&target))
    )
}

fn fmt_state(v: Option<bool>) -> &'static str {
    match v {
        Some(true) => "unlocked",
        Some(false) => "locked",
        None => "unknown achievement",
    }
}
