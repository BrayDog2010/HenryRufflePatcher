//! Ruffle version check and update, shared by the patcher and the launcher.
//! Only stable releases are ever installed (never nightly/beta builds), and the old
//! Ruffle is replaced without keeping a backup. The installed version is recorded in
//! Ruffle\version.txt.
#![allow(dead_code)]

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

/// Hides the console window of curl/tar when started from the (windowless) launcher.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const VERSION_FILE: &str = "version.txt";

/// Installed Ruffle version as a GitHub release tag, e.g. "v0.8.0". None if Ruffle is
/// missing or its version is unknown (then it gets replaced by the newest stable release).
pub fn installed_version(ruffle_dir: &Path) -> Option<String> {
    let exe = ruffle_dir.join("ruffle.exe");
    if !exe.is_file() {
        return None;
    }
    if let Ok(v) = fs::read_to_string(ruffle_dir.join(VERSION_FILE)) {
        let v = v.trim().to_string();
        if !v.is_empty() {
            return Some(v);
        }
    }
    // No version.txt: ask Ruffle. "ruffle.exe --version" prints e.g.
    // "Ruffle 0.8.0-stable (...)", which becomes "v0.8.0". Only stable builds count.
    let out = Command::new(&exe).arg("--version").creation_flags(CREATE_NO_WINDOW).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let v = text.split_whitespace().nth(1)?.strip_suffix("-stable")?;
    let tag = v.chars().next()?.is_ascii_digit().then(|| format!("v{v}"))?;
    let _ = fs::write(ruffle_dir.join(VERSION_FILE), &tag); // keep version.txt in place
    Some(tag)
}

/// Newest stable Ruffle release on GitHub: (tag, Windows 64-bit download URL).
/// GitHub's "latest release" skips pre-releases; we double-check the flag anyway.
/// None if GitHub can't be reached within 'timeout_secs'.
pub fn latest_release(timeout_secs: u32) -> Option<(String, String)> {
    let api = Command::new("curl.exe")
        .args(["-sSL", "--max-time", &timeout_secs.to_string(), "-A", "henry-ruffle-patcher", "-H", "Accept: application/vnd.github+json"])
        .arg("https://api.github.com/repos/ruffle-rs/ruffle/releases/latest")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let json = String::from_utf8_lossy(&api.stdout);
    let tag = json.split("\"tag_name\"").nth(1)?.split('"').nth(1)?.to_string();
    if json.contains("\"prerelease\": true") || json.contains("\"prerelease\":true") {
        return None; // only stable releases are installed
    }
    let url = json.split("\"browser_download_url\"").skip(1).filter_map(|s| s.split('"').nth(1)).find(|u| u.ends_with("windows-x86_64.zip"))?.to_string();
    Some((tag, url))
}

/// Downloads Ruffle 'tag' from 'url', unpacks it next to 'dest' and then replaces
/// 'dest' with it. If 'cancel' gets set before the swap, nothing is replaced.
pub fn install(game_root: &Path, dest: &Path, tag: &str, url: &str, cancel: &AtomicBool) -> Result<(), String> {
    let tmp_zip = std::env::temp_dir().join("henry-ruffle-download.zip");
    let st = Command::new("curl.exe")
        .args(["-sSL", "--max-time", "600", "-A", "henry-ruffle-patcher", "-o"])
        .arg(&tmp_zip)
        .arg(url)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| e.to_string())?;
    if !st.success() {
        return Err("download failed".into());
    }
    let staging = game_root.join("Ruffle.new");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let st = Command::new("tar.exe").arg("-xf").arg(&tmp_zip).arg("-C").arg(&staging).creation_flags(CREATE_NO_WINDOW).status().map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&tmp_zip);
    if !st.success() || !staging.join("ruffle.exe").is_file() {
        let _ = fs::remove_dir_all(&staging);
        return Err("couldn't unpack Ruffle".into());
    }
    if cancel.load(Ordering::Relaxed) {
        let _ = fs::remove_dir_all(&staging);
        return Err("cancelled".into());
    }
    let _ = fs::remove_file(staging.join("setup.msi")); // the installer isn't needed
    let _ = fs::write(staging.join(VERSION_FILE), tag);
    // Keep the launcher's log across updates.
    let _ = fs::copy(dest.join("launcher.log"), staging.join("launcher.log"));
    if dest.exists() {
        if let Err(e) = fs::remove_dir_all(dest) {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("can't replace the old Ruffle (is the game running?): {e}"));
        }
    }
    fs::rename(&staging, dest).map_err(|e| e.to_string())
}
