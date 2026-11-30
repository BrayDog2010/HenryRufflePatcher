//! HenryRufflePatcher: converts YOUR installed copy of The Henry Stickmin
//! Collection so it can also be played in the Ruffle Flash player
//! (https://ruffle.rs). No game files are included in this program.
//!
//! It installs a small launcher (built from ../launcher, embedded below) as the
//! game's HenryStickmin.exe; the launcher only picks which version to start.

mod abc;
mod common;
mod deflate;
mod fixes;
mod split;
mod ui;
mod inflate;
mod patcher;
mod ruffle_update;
mod swf;
mod win;

use std::path::{Path, PathBuf};

/// The launcher program, installed as <game>\HenryStickmin.exe.
pub const LAUNCHER_EXE: &[u8] = include_bytes!(env!("HENRY_LAUNCHER_EXE"));
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = patcher::main(args);
    // Keep the window open when started by double-click (we're alone in the console).
    if win::console_is_ours() && std::env::var_os("HENRY_PATCHER_NO_PAUSE").is_none() {
        ui::pause();
    }
    std::process::exit(code);
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."))
}
