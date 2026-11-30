//! The patcher itself: converts the user's own copy of the game into the layout
//! described in common.rs, and can check, repair or undo an existing conversion.

use crate::common::{self, is_our_launcher, GAME_EXE, INI_NAME, ORIGINAL_DIR, RUFFLE_DIR, STEAM_HELPER_EXE};
use crate::{swf, ui, win};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const GAME_SWFS: [&str; 4] = ["Henry.swf", "HenryFtC.swf", "HenryCtM.swf", "HenryCtM2.swf"];

struct Options {
    game_dir: Option<PathBuf>,
    restore: bool,
    repair: bool,
    no_saves: bool,
    no_download: bool,
    yes: bool,
}

pub fn main(args: Vec<String>) -> i32 {
    ui::init();
    ui::banner(env!("CARGO_PKG_VERSION"));
    match run(args) {
        Ok(()) => 0,
        Err(e) => {
            ui::error_box(&e);
            1
        }
    }
}

fn parse_args(args: Vec<String>) -> Result<Options, String> {
    let mut o = Options { game_dir: None, restore: false, repair: false, no_saves: false, no_download: false, yes: false };
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--restore" | "--uninstall" | "--undo" => o.restore = true,
            "--repair" => o.repair = true,
            "--no-saves" => o.no_saves = true,
            "--no-download" => o.no_download = true,
            "--yes" | "-y" => o.yes = true,
            "--help" | "-h" => {
                println!("Usage: HenryRufflePatcher [GAME_FOLDER] [options]");
                println!("  GAME_FOLDER     folder containing Henry.swf (auto-detected from Steam if omitted)");
                println!("  --restore       undo: put the game folder back exactly as Steam installed it");
                println!("  --repair        repair/update an existing conversion without asking");
                println!("  --no-saves      don't import your existing saves");
                println!("  --no-download   don't download Ruffle automatically");
                println!("  --yes           answer yes to questions (repairs an existing conversion)");
                println!("You can also drag the game folder onto the .exe.");
                std::process::exit(0);
            }
            _ => {
                let p = PathBuf::from(&a);
                o.game_dir = Some(if p.is_file() { p.parent().map(Path::to_path_buf).unwrap_or(p) } else { p });
            }
        }
    }
    Ok(o)
}

fn run(args: Vec<String>) -> Result<(), String> {
    let opts = parse_args(args)?;
    let root = match opts.game_dir.clone() {
        Some(d) => d,
        None => match find_steam_install() {
            Some(d) => {
                ui::section("Game");
                ui::ok("Found in Steam", &d.display().to_string());
                d
            }
            None => ask_for_game_dir()?,
        },
    };
    if !root.is_dir() {
        return Err(format!("{} is not a folder", root.display()));
    }
    // Never treat the original-game folder itself as the game folder.
    let root = normalize_root(root);
    untangle_nested(&root)?;

    migrate_old_layout(&root)?;

    if is_installed(&root) {
        let health = check_health(&root);
        print_health(&health);
        let action = if opts.restore {
            Action::Undo
        } else if opts.repair || opts.yes {
            Action::Repair
        } else {
            ask_action(&health)
        };
        return match action {
            Action::Repair => convert(&root, &opts),
            Action::Undo => restore(&root),
            Action::Cancel => {
                println!();
                ui::info("Cancelled", "nothing was changed");
                Ok(())
            }
        };
    }
    if opts.restore {
        return Err(format!("nothing to undo: the game in {} isn't converted.", root.display()));
    }
    convert(&root, &opts)
}

// ------------------------------------------------------------ existing installs

enum Action {
    Repair,
    Undo,
    Cancel,
}

struct Health {
    /// original files that are neither in ORIGINAL_DIR nor (Steam-restored) in the main folder
    originals_missing: Vec<String>,
    /// original files Steam put back into the main folder (update/verify)
    steam_restored: usize,
    converted_missing: Vec<&'static str>,
    ruffle_ok: bool,
    launcher_ok: bool,
    settings_ok: bool,
}

impl Health {
    fn all_ok(&self) -> bool {
        self.originals_missing.is_empty() && self.steam_restored == 0 && self.converted_missing.is_empty() && self.ruffle_ok && self.launcher_ok && self.settings_ok
    }
}

/// Converted before? (original folder or launcher settings present)
fn is_installed(root: &Path) -> bool {
    root.join(ORIGINAL_DIR).is_dir() || root.join(INI_NAME).is_file()
}

fn check_health(root: &Path) -> Health {
    let orig = root.join(ORIGINAL_DIR);
    let mut originals_missing = Vec::new();
    let needed: Vec<&str> = GAME_SWFS.iter().copied().chain([GAME_EXE, "Adobe AIR", "META-INF", "steam_api.dll"]).collect();
    for name in needed {
        let in_orig = orig.join(name);
        let ok_in_orig = in_orig.exists() && !(name == GAME_EXE && is_our_launcher(&in_orig));
        let in_root = root.join(name);
        let ok_in_root = in_root.exists() && !is_ours(&in_root);
        if !ok_in_orig && !ok_in_root {
            originals_missing.push(name.to_string());
        }
    }
    let steam_restored = fs::read_dir(root)
        .map(|it| it.filter_map(|e| e.ok()).filter(|e| !file_name(&e.path()).eq_ignore_ascii_case(ORIGINAL_DIR) && !is_ours(&e.path())).count())
        .unwrap_or(0);
    let converted_missing = GAME_SWFS.iter().copied().filter(|n| !is_ours(&root.join(n))).collect();
    let launcher = root.join(GAME_EXE);
    Health {
        originals_missing,
        steam_restored,
        converted_missing,
        ruffle_ok: root.join(RUFFLE_DIR).join("ruffle.exe").is_file(),
        launcher_ok: launcher.is_file() && common::has_current_marker(&launcher),
        settings_ok: root.join(INI_NAME).is_file(),
    }
}

fn print_health(h: &Health) {
    ui::section("Install check");
    let row = |good: bool, label: &str, detail: &str| if good { ui::ok(label, detail) } else { ui::bad(label, detail) };
    let missing = |v: &[String]| format!("missing: {}", v.join(", "));
    row(h.originals_missing.is_empty(), "Original game", &if h.originals_missing.is_empty() { ORIGINAL_DIR.to_string() } else { missing(&h.originals_missing) });
    if h.steam_restored > 0 {
        ui::note(&format!("Steam put {} original files back in the main folder; repair will tidy them", h.steam_restored));
    }
    let conv: Vec<String> = h.converted_missing.iter().map(|s| s.to_string()).collect();
    row(conv.is_empty(), "Converted game files", &if conv.is_empty() { "Henry.swf, HenryFtC.swf, HenryCtM.swf, HenryCtM2.swf".to_string() } else { missing(&conv) });
    row(h.ruffle_ok, "Ruffle player", if h.ruffle_ok { "Ruffle\\ruffle.exe" } else { "missing" });
    row(h.launcher_ok, "Launcher", if h.launcher_ok { GAME_EXE } else { "missing or outdated" });
    row(h.settings_ok, "Launcher settings", if h.settings_ok { INI_NAME } else { "missing" });
    if !h.originals_missing.is_empty() {
        println!();
        ui::warn("Some ORIGINAL files are gone, and only Steam can bring those back:");
        ui::note("Steam > right-click the game > Properties > Installed Files >");
        ui::note("\"Verify integrity of game files\", then run this program again.");
    }
}

fn ask_action(h: &Health) -> Action {
    let repair_desc = if h.all_ok() { "re-convert the files and update Ruffle" } else { "fix what's missing (recommended)" };
    let options = [
        ("Repair / update", repair_desc),
        ("Undo everything", "put the game back exactly as Steam installed it"),
        ("Cancel", "change nothing"),
    ];
    loop {
        match ui::menu("What do you want to do?", &options, 0) {
            Some(0) => return Action::Repair,
            Some(1) => {
                if ui::confirm("This removes the Ruffle version and restores the original layout. Continue?") {
                    return Action::Undo;
                }
            }
            _ => return Action::Cancel,
        }
    }
}

// ------------------------------------------------------------ convert / repair

fn convert(root: &Path, opts: &Options) -> Result<(), String> {
    let root = root.to_path_buf();
    // 1. Move the original game into its own folder (also re-files anything Steam
    //    restored or updated in the main folder since the last run).
    let orig = root.join(ORIGINAL_DIR);
    let moved = move_originals_aside(&root, &orig)?;
    ui::section("Converting");
    if moved > 0 {
        ui::ok("Original game moved", &format!("{moved} items -> {ORIGINAL_DIR}"));
    }
    let orig_exe = orig.join(GAME_EXE);
    let mut lost: Vec<&str> = GAME_SWFS.iter().copied().filter(|f| !orig.join(f).is_file()).collect();
    if !orig_exe.is_file() || is_our_launcher(&orig_exe) {
        lost.push(GAME_EXE);
    }
    if !lost.is_empty() {
        return Err(format!(
            "these original game files are missing from \"{ORIGINAL_DIR}\": {}\n\
             Fix: in Steam, right-click the game > Properties > Installed Files >\n\
             \"Verify integrity of game files\", wait for it to finish, then run this again.",
            lost.join(", ")
        ));
    }

    // 2. Data pack: the user's own subtitle files + existing saves. The game reads these
    //    synchronously, so they're packed into Henry.swf (read by rfix.Store).
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for e in read_dir_sorted(&orig)? {
        let name = file_name(&e);
        if name.to_ascii_lowercase().ends_with(".txt") && !name.eq_ignore_ascii_case("steam_appid.txt") {
            entries.push((format!("app/{name}"), read(&e)?));
        }
    }
    ui::ok("Subtitles", &format!("{} files", entries.len()));
    if !opts.no_saves {
        match air_save_dir() {
            Some(dir) if dir.is_dir() => {
                let mut n = 0;
                for e in read_dir_sorted(&dir)? {
                    let name = file_name(&e);
                    if name.ends_with(".sav") || name == "settings.txt" {
                        entries.push((format!("store/{name}"), read(&e)?));
                        n += 1;
                    }
                }
                ui::ok("Saves imported", &format!("{n} files from the original game"));
            }
            _ => ui::info("Saves", "none found, starting fresh"),
        }
    }
    let pack = swf::build_pack(&entries);

    // 3. Convert the four game files into the main folder (same names as the originals,
    //    compressed like the originals).
    for name in GAME_SWFS {
        let spinner = ui::spin(&format!("Converting {name}"));
        let raw = read(&orig.join(name))?;
        let (version, body) = swf::decompress_swf(&raw).map_err(|e| format!("{name}: {e}"))?;
        if swf::is_already_patched(&body) {
            return Err(format!("{name} in \"{ORIGINAL_DIR}\" is already converted - use Steam's \"Verify integrity of game files\" to get the original back, then run this again."));
        }
        let pack_for = if name == "Henry.swf" { Some(pack.as_slice()) } else { None };
        let (patched, stats) = swf::patch_swf(version, &body, pack_for, false).map_err(|e| format!("{name}: {e}"))?;
        if stats.renamed == 0 {
            return Err(format!("{name}: no Adobe AIR references found - unexpected game version?"));
        }
        if name == "Henry.swf" {
            // Pack the four built-in games inside Henry.swf so Ruffle only builds them when
            // they're played (see split.rs). If that fails, the plain converted file is used.
            let split = swf::patch_swf(version, &body, pack_for, true).and_then(|(p, _)| crate::split::split(&p));
            match split {
                Ok(s) => {
                    write_atomic(&root.join(name), &crate::deflate::compress_swf_marked(&s.menu))?;
                    for old in crate::split::OLD_SPLIT_FILES {
                        let _ = fs::remove_file(root.join(old));
                    }
                    spinner.ok(name, "converted");
                    warn_skipped_fixes(&stats.fixes);
                    continue;
                }
                Err(e) => {
                    ui::warn(&format!("couldn't pack the games separately ({e}); using the plain file"));
                }
            }
        }
        write_atomic(&root.join(name), &crate::deflate::compress_swf_marked(&patched))?;
        spinner.ok(name, "converted");
        warn_skipped_fixes(&stats.fixes);
    }

    // 4. Ruffle player: install it, or update it to the newest stable release.
    let ruffle_dir = root.join(RUFFLE_DIR);
    update_ruffle(&root, &ruffle_dir, opts)?;

    // An earlier version installed a separate 32-bit achievements helper; the launcher
    // does that job now.
    let _ = fs::remove_file(ruffle_dir.join(STEAM_HELPER_EXE));

    // 5. The launcher takes the place of HenryStickmin.exe, so Steam's Play button starts it.
    let launcher_path = root.join(GAME_EXE);
    let tmp = root.join("HenryStickmin.exe.new");
    fs::write(&tmp, crate::LAUNCHER_EXE).map_err(|e| format!("can't write {}: {e}", tmp.display()))?;
    let icon = win::copy_exe_icon(&orig.join(GAME_EXE), &tmp);
    if let Err(e) = fs::rename(&tmp, &launcher_path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("can't replace {}: {e} (is the game running? close it and try again)", launcher_path.display()));
    }
    match icon {
        Ok(()) => ui::ok("Launcher", &format!("{GAME_EXE}, with the game's icon")),
        Err(e) => ui::ok("Launcher", &format!("{GAME_EXE} (icon not copied: {e})")),
    }
    let ini = root.join(INI_NAME);
    if !ini.is_file() {
        fs::write(&ini, common::DEFAULT_INI).map_err(|e| e.to_string())?;
    }
    fs::write(root.join(README_NAME), README).map_err(|e| e.to_string())?;

    ui::done_box(
        "All done!",
        &[
            "Press Play in Steam and pick the Ruffle version or the original.".into(),
            "Tick \"Remember my choice\" to skip the question next time;".into(),
            "hold Shift while starting the game to get it back.".into(),
            String::new(),
            "If Steam updates or verifies the game, run this program again.".into(),
        ],
    );
    if old_launch_option_set() {
        ui::warn("Your Steam Launch Options still point to the old HenryLauncher.exe.");
        ui::note("Clear them: right-click the game > Properties > Launch Options (make it empty).");
    }
    Ok(())
}

/// Only shows the game fixes that could NOT be applied (applied ones aren't worth a line).
fn warn_skipped_fixes(fixes: &[String]) {
    for f in fixes.iter().filter(|f| f.starts_with("skipped")) {
        ui::warn(f);
    }
}

/// If given "<game>\HenryStickmin Original", use "<game>" instead.
fn normalize_root(root: PathBuf) -> PathBuf {
    let is_orig = root.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(ORIGINAL_DIR));
    match root.parent() {
        Some(parent) if is_orig => {
            ui::info("Using the game folder", &format!("{} (not its \"{ORIGINAL_DIR}\" folder)", parent.display()));
            parent.to_path_buf()
        }
        _ => root,
    }
}

/// An earlier patcher could be pointed at "HenryStickmin Original" by mistake and convert
/// the game *inside* it (originals ending up in "HenryStickmin Original\HenryStickmin
/// Original"). Undo that: remove the converted copies and move the originals back up.
fn untangle_nested(root: &Path) -> Result<(), String> {
    let orig = root.join(ORIGINAL_DIR);
    let nested = orig.join(ORIGINAL_DIR);
    if !nested.is_dir() {
        return Ok(());
    }
    let spinner = ui::spin("Fixing a mixed-up install from an earlier run");
    for e in fs::read_dir(&orig).map_err(|e| e.to_string())?.filter_map(|e| e.ok()) {
        let p = e.path();
        if !file_name(&p).eq_ignore_ascii_case(ORIGINAL_DIR) && is_ours(&p) {
            if p.is_dir() { fs::remove_dir_all(&p) } else { fs::remove_file(&p) }.map_err(|e| format!("can't remove {} (is the game running?): {e}", p.display()))?;
        }
    }
    for e in fs::read_dir(&nested).map_err(|e| e.to_string())?.filter_map(|e| e.ok()) {
        let p = e.path();
        let dest = orig.join(p.file_name().unwrap());
        if dest.exists() {
            // keep the deeper copy (the real original) over anything left at this level
            if dest.is_dir() { fs::remove_dir_all(&dest) } else { fs::remove_file(&dest) }.map_err(|e| e.to_string())?;
        }
        fs::rename(&p, &dest).map_err(|e| format!("can't move {} back: {e}", p.display()))?;
    }
    fs::remove_dir(&nested).map_err(|e| format!("can't remove {}: {e}", nested.display()))?;
    spinner.ok("Mixed-up install fixed", &format!("original game is back in {ORIGINAL_DIR}"));
    Ok(())
}

/// Is this item in the main folder something we created?
fn is_ours(p: &Path) -> bool {
    let name = file_name(p);
    if name.eq_ignore_ascii_case(RUFFLE_DIR) && p.is_dir() {
        return true;
    }
    if name.eq_ignore_ascii_case(INI_NAME) || name == README_NAME || name.ends_with(".new") {
        return true;
    }
    if name.eq_ignore_ascii_case(GAME_EXE) {
        return is_our_launcher(p);
    }
    if name.to_ascii_lowercase().ends_with(".swf") {
        // converted files end with a marker (older versions wrote them uncompressed, "FWS")
        use std::io::{Read, Seek, SeekFrom};
        let Ok(mut f) = fs::File::open(p) else { return false };
        let mut head = [0u8; 3];
        if f.read_exact(&mut head).is_ok() && &head == b"FWS" {
            return true;
        }
        let mut tail = [0u8; 16];
        return f.seek(SeekFrom::End(-16)).is_ok() && f.read_exact(&mut tail).is_ok() && &tail == crate::deflate::CONVERTED_MARKER;
    }
    false
}

/// Moves every original game file from the main folder into ORIGINAL_DIR.
/// Files already there are replaced (so a Steam update/verify is picked up).
fn move_originals_aside(root: &Path, orig: &Path) -> Result<usize, String> {
    let mut items: Vec<PathBuf> = fs::read_dir(root)
        .map_err(|e| format!("can't list {}: {e}", root.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| !file_name(p).eq_ignore_ascii_case(ORIGINAL_DIR) && !is_ours(p))
        .collect();
    items.sort();
    if items.is_empty() {
        return Ok(0);
    }
    if !orig.is_dir() {
        // First run: only touch a folder that really is the game.
        check_game_dir(root)?;
        if !root.join(GAME_EXE).is_file() || !root.join("steam_appid.txt").is_file() {
            return Err(format!("{} doesn't look like the Steam install of the game (HenryStickmin.exe / steam_appid.txt missing).", root.display()));
        }
    }
    fs::create_dir_all(orig).map_err(|e| format!("can't create {}: {e}", orig.display()))?;
    for p in &items {
        let dest = orig.join(p.file_name().unwrap());
        if file_name(p).eq_ignore_ascii_case(GAME_EXE) && dest.is_file() && is_our_launcher(p) {
            continue; // never back up our own launcher over the original exe
        }
        if dest.is_dir() {
            fs::remove_dir_all(&dest).map_err(|e| format!("can't replace {}: {e}", dest.display()))?;
        } else if dest.exists() {
            fs::remove_file(&dest).map_err(|e| format!("can't replace {}: {e}", dest.display()))?;
        }
        fs::rename(p, &dest).map_err(|e| format!("can't move {} (is the game running? close it and try again): {e}", p.display()))?;
    }
    Ok(items.len())
}

/// Puts the folder back exactly as Steam installed it.
fn restore(root: &Path) -> Result<(), String> {
    let orig = root.join(ORIGINAL_DIR);
    if !orig.is_dir() {
        return Err(format!("nothing to restore: no \"{ORIGINAL_DIR}\" folder in {}", root.display()));
    }
    let mut removed = 0;
    for e in fs::read_dir(root).map_err(|e| e.to_string())?.filter_map(|e| e.ok()) {
        let p = e.path();
        if is_ours(&p) {
            if p.is_dir() { fs::remove_dir_all(&p) } else { fs::remove_file(&p) }.map_err(|e| format!("can't remove {} (is the game running?): {e}", p.display()))?;
            removed += 1;
        }
    }
    let mut moved = 0;
    for e in fs::read_dir(&orig).map_err(|e| e.to_string())?.filter_map(|e| e.ok()) {
        let p = e.path();
        let dest = root.join(p.file_name().unwrap());
        if file_name(&p).eq_ignore_ascii_case(GAME_EXE) && is_our_launcher(&p) {
            // Not the real game exe (left over from an early test build): drop it.
            fs::remove_file(&p).map_err(|e| e.to_string())?;
            continue;
        }
        if dest.exists() && is_ours(&dest) {
            // A converted file is still in the way: replace it with the original.
            if dest.is_dir() { fs::remove_dir_all(&dest) } else { fs::remove_file(&dest) }.map_err(|e| e.to_string())?;
            fs::rename(&p, &dest).map_err(|e| format!("can't move {} back: {e}", p.display()))?;
            moved += 1;
        } else if dest.exists() {
            // Steam already restored this one in the main folder; keep that copy.
            if p.is_dir() { fs::remove_dir_all(&p) } else { fs::remove_file(&p) }.map_err(|e| e.to_string())?;
        } else {
            fs::rename(&p, &dest).map_err(|e| format!("can't move {} back: {e}", p.display()))?;
            moved += 1;
        }
    }
    fs::remove_dir(&orig).map_err(|e| format!("can't remove {}: {e}", orig.display()))?;
    ui::section("Undo");
    ui::ok("Removed the Ruffle version", &format!("{removed} items"));
    ui::ok("Original game moved back", &format!("{moved} items"));
    let missing: Vec<&str> = GAME_SWFS.iter().copied().chain([GAME_EXE]).filter(|f| !root.join(f).is_file()).collect();
    if missing.is_empty() {
        ui::done_box("Undone", &["The game folder is back to how Steam installed it.".into(), "(Progress from the Ruffle version is kept, in case you convert again.)".into()]);
    } else {
        ui::warn(&format!("These original files are missing: {}", missing.join(", ")));
        ui::note("Get them back with Steam: right-click the game > Properties > Installed Files >");
        ui::note("\"Verify integrity of game files\".");
    }
    Ok(())
}

/// The first test build put everything into <game>\Ruffle\ (with HenryLauncher.exe). Clean that up,
/// keeping the Ruffle player that was inside it.
fn migrate_old_layout(root: &Path) -> Result<(), String> {
    let old = root.join(RUFFLE_DIR);
    if !old.join(INI_NAME).is_file() {
        return Ok(());
    }
    let tmp = root.join("_ruffle_player_tmp");
    if old.join("ruffle").join("ruffle.exe").is_file() {
        fs::rename(old.join("ruffle"), &tmp).map_err(|e| format!("can't update old install (is the game running?): {e}"))?;
    }
    fs::remove_dir_all(&old).map_err(|e| format!("can't remove old install folder {} (is the game running?): {e}", old.display()))?;
    if tmp.is_dir() {
        fs::rename(&tmp, &old).map_err(|e| e.to_string())?;
    }
    ui::ok("Old test install removed", "Steam launch options are no longer needed");
    Ok(())
}

/// Warn if a Steam Launch Option from the old test install still points at HenryLauncher.exe.
fn old_launch_option_set() -> bool {
    let mut roots = Vec::new();
    for key in [r"HKCU\Software\Valve\Steam", r"HKLM\SOFTWARE\WOW6432Node\Valve\Steam"] {
        for val in ["SteamPath", "InstallPath"] {
            if let Some(p) = reg_query(key, val) {
                roots.push(PathBuf::from(p));
            }
        }
    }
    roots.into_iter().any(|r| {
        fs::read_dir(r.join("userdata")).map(|users| {
            users.filter_map(|u| u.ok()).any(|u| {
                fs::read(u.path().join("config").join("localconfig.vdf"))
                    .map(|d| d.windows(17).any(|w| w.eq_ignore_ascii_case(b"HenryLauncher.exe")))
                    .unwrap_or(false)
            })
        }).unwrap_or(false)
    })
}

fn write_atomic(dest: &Path, data: &[u8]) -> Result<(), String> {
    let tmp = dest.with_extension("swf.new");
    fs::write(&tmp, data).map_err(|e| format!("can't write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, dest).map_err(|e| format!("can't replace {} (is the game running?): {e}", dest.display()))
}

const README_NAME: &str = "README - Ruffle version.txt";

/// Written into the game folder as "README - Ruffle version.txt".
const README: &str = include_str!("readme-ruffle.txt");

fn bundled_ruffle() -> Option<PathBuf> {
    let d = crate::exe_dir().join("ruffle");
    d.join("ruffle.exe").is_file().then_some(d)
}

/// Checks GitHub for the newest stable Ruffle release and installs it if the installed
/// version is different (the old one is replaced, no backup). If GitHub can't be
/// reached, the installed Ruffle is kept.
fn update_ruffle(root: &Path, ruffle_dir: &Path, opts: &Options) -> Result<(), String> {
    use crate::ruffle_update;
    let has_ruffle = ruffle_dir.join("ruffle.exe").is_file();
    let installed = ruffle_update::installed_version(ruffle_dir);
    let latest = if opts.no_download { None } else { ruffle_update::latest_release(20) };
    match (&latest, has_ruffle) {
        (Some((tag, _)), true) if installed.as_deref() == Some(tag.as_str()) => {
            ui::ok("Ruffle", &format!("up to date ({tag})"));
            return Ok(());
        }
        (None, true) => {
            ui::ok("Ruffle", &format!("{} (couldn't check for updates)", installed.as_deref().unwrap_or("installed")));
            return Ok(());
        }
        _ => {}
    }
    if let Some((tag, url)) = latest {
        let what = if has_ruffle { format!("Updating Ruffle {} -> {tag}", installed.as_deref().unwrap_or("old version")) } else { format!("Downloading Ruffle {tag}") };
        let spinner = ui::spin(&what);
        match ruffle_update::install(root, ruffle_dir, &tag, &url, &std::sync::atomic::AtomicBool::new(false)) {
            Ok(()) => {
                spinner.ok("Ruffle", &format!("{tag} installed"));
                return Ok(());
            }
            Err(e) if has_ruffle => {
                spinner.fail("Ruffle update failed", &format!("{e}; keeping the installed Ruffle"));
                return Ok(());
            }
            Err(e) => spinner.fail("Ruffle download failed", &e),
        }
    }
    // No internet and no Ruffle yet: use a "ruffle" folder next to this program, if any.
    if let Some(src) = bundled_ruffle() {
        copy_dir(&src, ruffle_dir)?;
        ui::ok("Ruffle", &format!("copied from {}", src.display()));
        return Ok(());
    }
    ui::bad("Ruffle", "not installed");
    ui::note(&format!("Download it from https://ruffle.rs/downloads and put ruffle.exe in {}", ruffle_dir.display()));
    Ok(())
}

fn copy_dir(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for e in fs::read_dir(src).map_err(|e| e.to_string())? {
        let p = e.map_err(|e| e.to_string())?.path();
        let t = dst.join(p.file_name().unwrap());
        if p.is_dir() {
            copy_dir(&p, &t)?;
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("msi")) {
            continue; // Ruffle's installer isn't needed
        } else {
            fs::copy(&p, &t).map_err(|e| format!("can't copy {}: {e}", p.display()))?;
        }
    }
    Ok(())
}

fn check_game_dir(dir: &Path) -> Result<(), String> {
    let missing: Vec<&str> = GAME_SWFS.iter().copied().filter(|f| !dir.join(f).is_file()).collect();
    if !missing.is_empty() {
        return Err(format!("{} doesn't look like the Henry Stickmin Collection folder (missing {}).", dir.display(), missing.join(", ")));
    }
    Ok(())
}

fn find_steam_install() -> Option<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for key in [r"HKCU\Software\Valve\Steam", r"HKLM\SOFTWARE\WOW6432Node\Valve\Steam"] {
        for val in ["SteamPath", "InstallPath"] {
            if let Some(p) = reg_query(key, val) {
                roots.push(PathBuf::from(p));
            }
        }
    }
    roots.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
    roots.push(PathBuf::from(r"C:\Program Files\Steam"));
    let mut libs: Vec<PathBuf> = Vec::new();
    for root in &roots {
        libs.push(root.clone());
        if let Ok(vdf) = fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
            for line in vdf.lines() {
                let parts: Vec<&str> = line.split('"').collect();
                if parts.len() >= 4 && parts[1] == "path" {
                    libs.push(PathBuf::from(parts[3].replace(r"\\", r"\")));
                }
            }
        }
    }
    for drive in b'C'..=b'Z' {
        libs.push(PathBuf::from(format!(r"{}:\SteamLibrary", drive as char)));
    }
    libs.into_iter()
        .map(|l| l.join("steamapps").join("common").join("HenryStickmin"))
        .find(|d| d.join("Henry.swf").is_file() || d.join(ORIGINAL_DIR).join("Henry.swf").is_file())
}

fn reg_query(key: &str, value: &str) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let out = Command::new("reg").args(["query", key, "/v", value]).creation_flags(0x0800_0000).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .find(|l| l.trim_start().starts_with(value))
        .and_then(|l| l.split("REG_SZ").nth(1))
        .map(|s| s.trim().replace('/', r"\"))
}

fn ask_for_game_dir() -> Result<PathBuf, String> {
    ui::section("Game");
    ui::warn("Couldn't find the game automatically.");
    ui::note("In Steam: right-click the game > Manage > Browse local files, then copy that folder's path.");
    let p = ui::ask("Paste the game folder here and press Enter:").trim_matches('"').to_string();
    if p.is_empty() {
        return Err("no folder given".into());
    }
    Ok(PathBuf::from(p))
}

fn air_save_dir() -> Option<PathBuf> {
    env::var_os("APPDATA").map(|a| PathBuf::from(a).join("com.innersloth.henry.HenryFlash").join("Local Store"))
}


fn read(p: &Path) -> Result<Vec<u8>, String> {
    fs::read(p).map_err(|e| format!("can't read {}: {e}", p.display()))
}

fn read_dir_sorted(d: &Path) -> Result<Vec<PathBuf>, String> {
    let mut v: Vec<PathBuf> =
        fs::read_dir(d).map_err(|e| format!("can't list {}: {e}", d.display()))?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file()).collect();
    v.sort();
    Ok(v)
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

