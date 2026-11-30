//! Shared between the patcher and the launcher.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

/// Layout inside the Steam game folder after conversion:
///   HenryStickmin.exe        <- the launcher, started by Steam's Play button
///   launcher.ini             <- remembers the chosen version
///   Henry*.swf               <- converted game files (Ruffle version)
///   Ruffle\ruffle.exe        <- the Ruffle player
///   HenryStickmin Original\  <- the untouched original game (Adobe AIR)
pub const ORIGINAL_DIR: &str = "HenryStickmin Original";
pub const RUFFLE_DIR: &str = "Ruffle";
pub const GAME_EXE: &str = "HenryStickmin.exe";
pub const INI_NAME: &str = "launcher.ini";
/// Separate 32-bit achievements helper used by an earlier build (removed on repair).
pub const STEAM_HELPER_EXE: &str = "steam-helper.exe";

/// Ruffle's save folder (passed to Ruffle explicitly, so the launcher knows where to
/// read earned achievements from).
pub fn ruffle_save_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("ruffle").join("SharedObjects")
}

/// The game's save inside Ruffle's folder (see rfix.Store in the shim code).
pub fn save_file(save_dir: &Path) -> PathBuf {
    save_dir.join("localhost").join("HenryStickminCollection.sol")
}

pub const DEFAULT_INI: &str = "; Henry Stickmin launcher settings\r\n\
; default = ask | ruffle | original\r\n\
; (hold Shift while starting the game to get the version picker back)\r\n\
default=ask\r\n";

/// Embedded in the launcher so the patcher can recognise it. #[used] + black_box
/// make sure the bytes are really stored in the exe.
#[used]
#[no_mangle]
pub static HENRY_RUFFLE_LAUNCHER_MARKER: [u8; 30] = *b"HENRY-RUFFLE-LAUNCHER/7f3a91c2";

/// True only for a launcher from this version (has the marker).
pub fn has_current_marker(p: &Path) -> bool {
    let marker: &[u8] = std::hint::black_box(&HENRY_RUFFLE_LAUNCHER_MARKER[..]);
    std::fs::read(p).map(|d| d.windows(marker.len()).any(|w| w == marker)).unwrap_or(false)
}

/// True for our launcher, and for exes from older versions of this tool
/// (early test builds had no reliable marker, but contain the patcher's banner text).
pub fn is_our_launcher(p: &Path) -> bool {
    let marker: &[u8] = std::hint::black_box(&HENRY_RUFFLE_LAUNCHER_MARKER[..]);
    let legacy: &[u8] = std::hint::black_box(b"-> Ruffle converter".as_slice());
    std::fs::read(p)
        .map(|d| d.windows(marker.len()).any(|w| w == marker) || d.windows(legacy.len()).any(|w| w == legacy))
        .unwrap_or(false)
}
