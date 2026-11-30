//! The patcher's console look: colors, icons, boxes, spinners and an arrow-key menu.
//! Falls back to plain ASCII text when output isn't a real console window
//! (for example when it's redirected to a file).

use crate::win;
use std::io::{self, BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

static FANCY: AtomicBool = AtomicBool::new(false);

/// Turns on colors/Unicode if we're writing to a real console window.
pub fn init() {
    FANCY.store(win::enable_fancy_console(), Ordering::Relaxed);
}

pub fn fancy() -> bool {
    FANCY.load(Ordering::Relaxed)
}

fn paint(code: &str, s: &str) -> String {
    if fancy() {
        format!("\x1b[{code}m{s}\x1b[0m")
    } else {
        s.to_string()
    }
}
pub fn cyan(s: &str) -> String {
    paint("96", s)
}
pub fn green(s: &str) -> String {
    paint("92", s)
}
pub fn red(s: &str) -> String {
    paint("91", s)
}
pub fn yellow(s: &str) -> String {
    paint("93", s)
}
pub fn dim(s: &str) -> String {
    paint("90", s)
}
pub fn bold(s: &str) -> String {
    paint("1", s)
}

fn icon(fancy: &'static str, plain: &'static str) -> &'static str {
    if self::fancy() {
        fancy
    } else {
        plain
    }
}

/// Title box at the top.
pub fn banner(version: &str) {
    let title = format!("HENRY STICKMIN  {}  RUFFLE PATCHER", icon("✦", "*"));
    let sub = "Play your own copy in the Ruffle Flash player";
    let ver = format!("v{version}");
    let width: usize = 56;
    let pad = |used: usize| " ".repeat(width.saturating_sub(used));
    println!();
    if fancy() {
        println!("  {}", cyan(&format!("╭{}╮", "─".repeat(width + 2))));
        println!("  {} {}{}{} {}", cyan("│"), bold(&cyan(&title)), pad(title.chars().count() + ver.len()), dim(&ver), cyan("│"));
        println!("  {} {}{} {}", cyan("│"), dim(sub), pad(sub.len()), cyan("│"));
        println!("  {}", cyan(&format!("╰{}╯", "─".repeat(width + 2))));
    } else {
        println!("  {title}   {ver}");
        println!("  {sub}");
        println!("  {}", "=".repeat(width));
    }
}

/// A section heading.
pub fn section(title: &str) {
    println!();
    println!("  {} {}", cyan(icon("▸", ">")), bold(title));
}

fn line(icon_s: String, label: &str, detail: &str) {
    if detail.is_empty() {
        println!("    {icon_s} {label}");
    } else {
        println!("    {icon_s} {label:<26} {}", dim(detail));
    }
}
pub fn ok(label: &str, detail: &str) {
    line(green(icon("✔", "+")), label, detail);
}
pub fn bad(label: &str, detail: &str) {
    line(red(icon("✘", "x")), label, detail);
}
pub fn warn(text: &str) {
    println!("    {} {}", yellow(icon("⚠", "!")), yellow(text));
}
pub fn info(label: &str, detail: &str) {
    line(cyan(icon("•", "-")), label, detail);
}
pub fn note(text: &str) {
    println!("      {}", dim(text));
}

fn boxed(color: fn(&str) -> String, title: &str, lines: &[String]) {
    let width = lines.iter().map(|l| l.chars().count()).chain([title.chars().count()]).max().unwrap_or(0) + 2;
    println!();
    if fancy() {
        println!("  {}", color(&format!("╭─ {title} {}╮", "─".repeat(width.saturating_sub(title.chars().count() + 1)))));
        for l in lines {
            println!("  {} {l}{} {}", color("│"), " ".repeat(width - l.chars().count()), color("│"));
        }
        println!("  {}", color(&format!("╰{}╯", "─".repeat(width + 2))));
    } else {
        println!("  == {title} ==");
        for l in lines {
            println!("  {l}");
        }
    }
}
pub fn done_box(title: &str, lines: &[String]) {
    boxed(green, title, lines);
}
pub fn error_box(msg: &str) {
    let lines: Vec<String> = msg.lines().map(str::to_string).collect();
    boxed(red, "Something went wrong", &lines);
}

pub fn secs(t: Instant) -> String {
    format!("{:.1}s", t.elapsed().as_secs_f32())
}

// ------------------------------------------------------------ spinner

/// An animated "working..." line, replaced by a ✔/✘ line when finished.
pub struct Spinner {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    pub started: Instant,
}

pub fn spin(msg: &str) -> Spinner {
    let stop = Arc::new(AtomicBool::new(false));
    let started = Instant::now();
    if !fancy() {
        println!("    - {msg} ...");
        return Spinner { stop, handle: None, started };
    }
    let flag = stop.clone();
    let msg = msg.to_string();
    let handle = thread::spawn(move || {
        const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
        let mut i = 0;
        print!("\x1b[?25l"); // hide cursor
        while !flag.load(Ordering::Relaxed) {
            print!("\r\x1b[2K    {} {msg} {}", cyan(FRAMES[i % FRAMES.len()]), dim(&format!("{:.0}s", started.elapsed().as_secs_f32())));
            io::stdout().flush().ok();
            i += 1;
            thread::sleep(Duration::from_millis(80));
        }
        print!("\r\x1b[2K\x1b[?25h"); // clear line, show cursor
        io::stdout().flush().ok();
    });
    Spinner { stop, handle: Some(handle), started }
}

impl Spinner {
    fn end(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
    pub fn ok(mut self, label: &str, detail: &str) {
        self.end();
        let t = secs(self.started);
        ok(label, &if detail.is_empty() { t } else { format!("{detail}  {t}") });
    }
    pub fn fail(mut self, label: &str, detail: &str) {
        self.end();
        bad(label, detail);
    }
}

impl Drop for Spinner {
    fn drop(&mut self) {
        self.end();
    }
}

// ------------------------------------------------------------ input

/// Arrow-key menu (number keys work too). Returns the chosen index, or None for Esc.
/// Without a real console it falls back to typing a number.
pub fn menu(question: &str, options: &[(&str, &str)], default: usize) -> Option<usize> {
    println!();
    println!("  {} {}", cyan(icon("?", "?")), bold(question));
    if !(fancy() && win::stdin_is_console()) {
        for (i, (label, desc)) in options.iter().enumerate() {
            println!("    [{}] {label}  {}", i + 1, dim(desc));
        }
        loop {
            print!("    Choose 1-{} and press Enter: ", options.len());
            io::stdout().flush().ok();
            let mut s = String::new();
            if io::stdin().lock().read_line(&mut s).unwrap_or(0) == 0 {
                return None;
            }
            if let Ok(n) = s.trim().parse::<usize>() {
                if (1..=options.len()).contains(&n) {
                    return Some(n - 1);
                }
            }
        }
    }
    println!("    {}", dim("↑/↓ to move · Enter to choose · Esc to cancel"));
    let label_w = options.iter().map(|o| o.0.chars().count()).max().unwrap_or(0);
    let draw = |sel: usize, first: bool| {
        if !first {
            print!("\x1b[{}A", options.len());
        }
        for (i, (label, desc)) in options.iter().enumerate() {
            let pad = " ".repeat(label_w - label.chars().count());
            if i == sel {
                println!("\x1b[2K    {} {}{pad}   {}", cyan("▸"), bold(&cyan(label)), desc);
            } else {
                println!("\x1b[2K      {}{pad}   {}", label, dim(desc));
            }
        }
        io::stdout().flush().ok();
    };
    print!("\x1b[?25l");
    let mut sel = default.min(options.len() - 1);
    draw(sel, true);
    let result = loop {
        match win::read_key() {
            Some(win::Key::Up) => sel = (sel + options.len() - 1) % options.len(),
            Some(win::Key::Down) => sel = (sel + 1) % options.len(),
            Some(win::Key::Enter) => break Some(sel),
            Some(win::Key::Escape) | None => break None,
            Some(win::Key::Char(c)) => {
                if let Some(d) = c.to_digit(10) {
                    let d = d as usize;
                    if (1..=options.len()).contains(&d) {
                        sel = d - 1;
                        draw(sel, false);
                        break Some(sel);
                    }
                }
                continue;
            }
            Some(win::Key::Other) => continue,
        }
        draw(sel, false);
    };
    print!("\x1b[?25h");
    io::stdout().flush().ok();
    win::flush_input();
    result
}

/// Yes/no question (Enter = yes).
pub fn confirm(q: &str) -> bool {
    print!("    {} {} {} ", yellow(icon("?", "?")), q, dim("[Y/n]"));
    io::stdout().flush().ok();
    let mut s = String::new();
    if io::stdin().lock().read_line(&mut s).is_err() {
        return false;
    }
    let s = s.trim().to_ascii_lowercase();
    s.is_empty() || s == "y" || s == "yes"
}

/// Free-text question.
pub fn ask(q: &str) -> String {
    print!("    {} {} ", cyan(icon("▸", ">")), q);
    io::stdout().flush().ok();
    let mut s = String::new();
    io::stdin().lock().read_line(&mut s).ok();
    s.trim().to_string()
}

pub fn pause() {
    print!("\n  {}", dim("Press Enter to close..."));
    io::stdout().flush().ok();
    let mut s = String::new();
    io::stdin().lock().read_line(&mut s).ok();
}
