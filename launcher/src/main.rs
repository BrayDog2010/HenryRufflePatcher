//! HenryStickmin.exe replacement: a version picker ONLY. It never converts or
//! modifies anything; it starts either the Ruffle version (in this folder) or the
//! original game (HenryStickmin Original\HenryStickmin.exe).
#![windows_subsystem = "windows"]

#[path = "../../src/common.rs"]
mod common;
#[path = "../../src/inflate.rs"]
mod inflate;
#[path = "../../src/ruffle_update.rs"]
mod ruffle_update;
mod steam;
#[path = "../../src/win.rs"]
mod win;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::Duration;

fn main() {
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."));
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Manual Steam checks (never used by the Play button):
    //   --steam-selftest                       read-only check
    //   --steam-test-unlock [name|random]      unlock one achievement
    //   --steam-test-relock <name>             re-lock one achievement
    match args.first().map(String::as_str) {
        Some("--steam-selftest") => {
            steam::ensure_app_id(&dir);
            let sol = std::env::var_os("HENRY_SOL_OVERRIDE").map(PathBuf::from).unwrap_or_else(|| common::save_file(&common::ruffle_save_dir()));
            report(&dir, "steam-selftest.txt", steam::selftest(&sol));
        }
        Some(mode @ ("--steam-test-unlock" | "--steam-test-relock")) => {
            steam::ensure_app_id(&dir);
            let name = args.get(1).cloned().unwrap_or_else(|| "random".into());
            report(&dir, "steam-test.txt", steam::test_unlock(&name, mode == "--steam-test-relock"));
        }
        _ => run(&dir, args),
    }
}

fn report(dir: &Path, file: &str, text: String) {
    let _ = fs::write(dir.join(RUFFLE_DIR).join(file), &text);
    println!("{text}");
}

use common::{is_our_launcher, GAME_EXE, INI_NAME, ORIGINAL_DIR, RUFFLE_DIR};

const TITLE: &str = "The Henry Stickmin Collection";

#[derive(Clone, Copy, PartialEq)]
enum Pick {
    Ruffle,
    Original,
}

fn run(dir: &Path, args: Vec<String>) {
    if let Err(e) = launch(dir, args) {
        win::message_box(TITLE, &e, win::MB_ICONERROR);
    }
}

fn launch(dir: &Path, args: Vec<String>) -> Result<(), String> {
    let ini_path = dir.join(INI_NAME);
    let ini = fs::read_to_string(&ini_path).unwrap_or_default();
    let default = ini_value(&ini, "default").unwrap_or_else(|| "ask".into());
    let original_exe = dir.join(ORIGINAL_DIR).join(GAME_EXE);
    // Any arguments Steam passes are forwarded to the original game.
    let args: Vec<String> = args.into_iter().filter(|a| a != "--launcher").collect();

    let icon_src = [std::env::current_exe().ok(), Some(original_exe.clone())];
    let icons = icon_src.iter().flatten().find_map(|p| win::load_icons(p));

    let pick = match default.as_str() {
        "ruffle" if !win::shift_held() => Pick::Ruffle,
        "original" if !win::shift_held() => Pick::Original,
        _ => {
            let Some((pick, remember)) = ask(icons.as_ref()) else { return Ok(()) };
            if remember {
                let v = if pick == Pick::Ruffle { "ruffle" } else { "original" };
                fs::write(&ini_path, set_ini_value(&ini, "default", v)).ok();
            }
            pick
        }
    };

    match pick {
        Pick::Original => {
            if !original_exe.is_file() || is_our_launcher(&original_exe) {
                return Err(format!(
                    "The original game's HenryStickmin.exe is missing:\n{}\n\nTo fix it: in Steam, right-click the game > Properties > Installed Files > \"Verify integrity of game files\", then run HenryRufflePatcher again.",
                    original_exe.display()
                ));
            }
            let mut cmd = Command::new(&original_exe);
            cmd.args(&args).current_dir(dir.join(ORIGINAL_DIR));
            let mut child = cmd.spawn().map_err(|e| format!("Couldn't start the original game:\n{}\n\n{e}", original_exe.display()))?;
            child.wait().ok();
        }
        Pick::Ruffle => {
            offer_ruffle_update(dir, icons.as_ref());
            let ruffle = dir.join(RUFFLE_DIR).join("ruffle.exe");
            if !ruffle.is_file() {
                return Err(format!("Ruffle is missing:\n{}\n\nRun HenryRufflePatcher again to download it.", ruffle.display()));
            }
            let swf = dir.join("Henry.swf");
            if !swf.is_file() {
                return Err("The converted game files are missing. Run the patcher again.".into());
            }
            let save_dir = common::ruffle_save_dir();
            let child = Command::new(&ruffle)
                .args(["--no-gui", "--filesystem-access-mode", "allow", "--storage", "disk", "--save-directory"])
                .arg(&save_dir)
                .arg(&swf)
                .current_dir(dir)
                .spawn()
                .map_err(|e| format!("Couldn't start Ruffle: {e}"))?;
            // Achievements: passed on to Steam from here (optional - the game runs fine
            // without it).
            steam::ensure_app_id(dir);
            let log = steam::Log::new(dir.join(RUFFLE_DIR).join("launcher.log"));
            let bridge = steam::Bridge::start(common::save_file(&save_dir), log);
            watch(child, icons.as_ref(), bridge);
        }
    }
    Ok(())
}

/// Checks GitHub (briefly) for a newer stable Ruffle and offers to update before the
/// game starts. Offline or already up to date: does nothing.
fn offer_ruffle_update(dir: &Path, icons: Option<&win::Icons>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    let ruffle_dir = dir.join(RUFFLE_DIR);
    let Some((tag, url)) = ruffle_update::latest_release(4) else { return };
    let installed = ruffle_update::installed_version(&ruffle_dir);
    if installed.as_deref() == Some(tag.as_str()) {
        return;
    }
    let icon = icons.map(|i| i.big).unwrap_or(std::ptr::null_mut());
    let have = match &installed {
        Some(v) => format!("You have {v}."),
        None if ruffle_dir.join("ruffle.exe").is_file() => "Your Ruffle's version is unknown.".to_string(),
        None => "Ruffle isn't installed yet.".to_string(),
    };
    let choice = win::choose(
        TITLE,
        &format!("A new version of Ruffle is available: {tag}"),
        &format!("{have} Updating only takes a few seconds."),
        &["Update now\nRecommended", "Play without updating"],
        "",
        icon,
    );
    if !matches!(choice, Some(c) if c.button == 0) {
        return;
    }
    let done = Arc::new(AtomicBool::new(false));
    let cancel = Arc::new(AtomicBool::new(false));
    let result: Arc<Mutex<Option<Result<(), String>>>> = Arc::new(Mutex::new(None));
    {
        let (done, cancel, result) = (done.clone(), cancel.clone(), result.clone());
        let (dir, ruffle_dir, tag) = (dir.to_path_buf(), ruffle_dir.clone(), tag.clone());
        std::thread::spawn(move || {
            let r = ruffle_update::install(&dir, &ruffle_dir, &tag, &url, &cancel);
            *result.lock().unwrap() = Some(r);
            done.store(true, Ordering::Relaxed);
        });
    }
    let finished = win::progress(TITLE, "Updating Ruffle...", &format!("Downloading Ruffle {tag}. The game starts as soon as it's done."), icon, &done);
    if !finished {
        cancel.store(true, Ordering::Relaxed); // the download is dropped instead of installed
        return;
    }
    let outcome = result.lock().unwrap().take();
    if let Some(Err(e)) = outcome {
        win::message_box(TITLE, &format!("Couldn't update Ruffle: {e}\n\nThe game will start with the installed version."), win::MB_ICONERROR);
    }
}

/// Keep the Ruffle window titled/iconed like the game while it runs.
/// Staying alive also lets Steam track playtime and show "Running".
fn watch(mut child: Child, icons: Option<&win::Icons>, mut bridge: Option<steam::Bridge>) {
    let pid = child.id();
    let mut tick = 0u32;
    loop {
        if let Ok(Some(_)) = child.try_wait() {
            if let Some(b) = bridge.take() {
                b.finish(); // final sync: Ruffle writes its save on exit
            }
            break;
        }
        win::decorate_windows(pid, TITLE, icons);
        if tick % 5 == 0 || tick >= 200 {
            if let Some(b) = bridge.as_mut() {
                b.poll();
            }
        }
        // Fast at first (window appears / movie loads), then relaxed.
        sleep(Duration::from_millis(if tick < 200 { 100 } else { 1000 }));
        tick += 1;
    }
}

fn ask(icons: Option<&win::Icons>) -> Option<(Pick, bool)> {
    let buttons = [
        "Ruffle version\nRuns the game in the Ruffle Flash player. Recommended for newer PCs.",
        "Original version\nThe Adobe AIR version that came with the game.",
    ];
    let icon = icons.map(|i| i.big).unwrap_or(std::ptr::null_mut());
    match win::choose(
        TITLE,
        "Which version do you want to play?",
        "Your progress is saved separately for each version.",
        &buttons,
        "Remember my choice (hold Shift while starting the game to see this again)",
        icon,
    ) {
        Some(c) if c.button == 0 => Some((Pick::Ruffle, c.remember)),
        Some(c) if c.button == 1 => Some((Pick::Original, c.remember)),
        Some(_) => None,
        None => match win::message_box(
            TITLE,
            "Play the Ruffle version?\n\nYes = Ruffle version (recommended)\nNo = Original Adobe AIR version",
            win::MB_YESNOCANCEL | win::MB_ICONQUESTION,
        ) {
            win::IDYES => Some((Pick::Ruffle, false)),
            win::IDNO => Some((Pick::Original, false)),
            _ => None,
        },
    }
}

pub fn ini_value(ini: &str, key: &str) -> Option<String> {
    ini.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with(';') && !l.starts_with('#'))
        .find_map(|l| l.split_once('=').filter(|(k, _)| k.trim().eq_ignore_ascii_case(key)).map(|(_, v)| v.trim().to_ascii_lowercase()))
}

pub fn set_ini_value(ini: &str, key: &str, value: &str) -> String {
    let mut found = false;
    let mut out: Vec<String> = ini
        .lines()
        .map(|l| {
            let t = l.trim();
            if !t.starts_with(';') && t.split_once('=').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key)) {
                found = true;
                format!("{key}={value}")
            } else {
                l.to_string()
            }
        })
        .collect();
    if !found {
        out.push(format!("{key}={value}"));
    }
    out.join("\r\n") + "\r\n"
}

