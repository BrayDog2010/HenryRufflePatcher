# Henry Stickmin Collection → Ruffle patcher

A small Windows tool that converts **your own copy** of *The Henry Stickmin Collection* (Steam) so it can also be played in [Ruffle](https://ruffle.rs), the modern open-source Flash player, instead of the old Adobe AIR runtime it ships with.

> This is a fan-made tool. It is not affiliated with or endorsed by Innersloth.
> It contains **no game files**: it only works on a copy of the game you own,
> and the converted files it creates stay on your PC. Please don't share them.

## What it does

- **Keeps the original** – the Steam version is moved, untouched, into `HenryStickmin Original\`.
- **Converts the game for Ruffle** – the same four files (`Henry.swf`, `HenryFtC.swf`, `HenryCtM.swf`, `HenryCtM2.swf`), compressed like the originals.
- **Adds a launcher** as `HenryStickmin.exe`, so Steam's Play button asks whether to play the Ruffle version or the original (with "remember my choice"; hold Shift to get the question back). No Steam launch options needed.
- **Steam achievements** work in the Ruffle version too – the launcher passes the ones you earn on to Steam.
- **Low memory use** – each game is only loaded when you play it (the menu uses ~600 MB in Ruffle instead of ~5.7 GB).
- **Keeps Ruffle up to date** – installs the newest *stable* Ruffle release (never nightly/beta builds); the patcher and the launcher both check for updates.
- **Repair / undo** – run it again to check the install, repair it (e.g. after Steam updates or verifies the game) or put everything back exactly as Steam installed it.

Your existing saves and subtitles are carried over into the Ruffle version.

## Using it

1. Download `HenryRufflePatcher.exe` and run it. It finds the game in your Steam library automatically (or drag the game folder onto it).
2. Press **Play** in Steam and pick a version.

Command-line options:

```
HenryRufflePatcher.exe [GAME_FOLDER] [--repair] [--restore] [--no-saves] [--no-download] [--yes]
```

## How it works

The game is a Flash (AS3) application built for Adobe AIR. Ruffle doesn't implement AIR's file and application APIs, so the patcher rewrites the game's bytecode on your machine:

| Part | What it does |
|---|---|
| `src/swf.rs` | Renames the AIR-only packages `flash.filesystem` / `flash.desktop` to stand-ins and inserts them (`src/shim.abc`). |
| `shim/scripts/` | The stand-in classes (ActionScript 3): a synchronous file system on top of Flash SharedObjects for saves, the subtitle/save data pack, on-demand game loading and the "Loading…" overlay. |
| `src/fixes.rs` | Small bytecode fixes: a game bug that showed the title screen twice under Ruffle, and the hooks for loading games on demand. |
| `src/split.rs` | Packs the four built-in games inside `Henry.swf` so Ruffle only builds them when they're played. |
| `src/deflate.rs`, `src/inflate.rs` | zlib compression/decompression (no dependencies). |
| `src/ruffle_update.rs` | Finds, downloads and installs the newest stable Ruffle release. |
| `launcher/` | The `HenryStickmin.exe` launcher: version picker, Ruffle update prompt, window title/icon, and Steam achievements (talks to Steam's own `steamclient64.dll`). |

Everything is plain Rust with **no third-party crates**; Windows APIs are declared by hand in `src/win.rs`.

## Building

Requirements: Windows, [Rust](https://rustup.rs) (stable, MSVC toolchain).

```
cargo build --release
```

This also builds the launcher (`launcher/`) and embeds it, producing `target/release/henry-ruffle-patcher.exe`.

### Rebuilding the stand-in classes (optional)

`src/shim.abc` is committed, so this is only needed after changing `shim/scripts/`. It needs Java and [JPEXS FFDec](https://github.com/jindrapetrik/jpexs-decompiler):

```
python tools/build_shim.py path/to/ffdec-cli.jar
```

### Testing tip

Starting Ruffle with `-PrfixAutoStart=BtB` (or `EtP`, `StD`, `ItA`, `FtC`, `CtM`) starts that game a few seconds after the menu appears, which is handy for testing without clicking through the menu. The launcher also has `--steam-selftest` (read-only check of the Steam connection).

## Licenses

Ruffle is downloaded from its official GitHub releases and is licensed under MIT/Apache-2.0.
