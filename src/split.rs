//! Reorganises the converted Henry.swf so the menu is the only part Ruffle builds at
//! startup. Each built-in game (BtB, EtP, StD, ItA) is turned into its own small SWF
//! and stored *inside* Henry.swf as packed data (DefineBinaryData bound to
//! rfix.GameBtB etc.); the game builds it with Loader.loadBytes() when it's played.
//! Same file names/count as the original. Contains no game data itself.

use crate::abc::Abc;
use std::collections::{BTreeSet, HashMap, HashSet};

pub const GAMES: [(&str, &str, &str); 4] = [
    // (Main method, class holding the packed game, code package)
    ("StartBtB", "rfix.GameBtB", "com/innersloth/henry/BtB/"),
    ("StartEtP", "rfix.GameEtP", "com/innersloth/henry/EtP/"),
    ("StartStD", "rfix.GameStD", "com/innersloth/henry/StD/"),
    ("StartItA", "rfix.GameItA", "com/innersloth/henry/ItA/"),
];

/// Files written by an earlier version of the patcher (one file per game); removed on repair.
pub const OLD_SPLIT_FILES: [&str; 4] = ["Henry-BtB.swf", "Henry-EtP.swf", "Henry-StD.swf", "Henry-ItA.swf"];

/// Always kept in the menu file (shown before any game starts).
const MENU_CORE: [&str; 13] = [
    "Titlescreen", "menu_MainMenu", "BioScreen", "BioUnlock", "AchievementScreen", "AchievementUnlocked", "HandMouse",
    "song_BtBMenu2", "song_PrisonTitle", "song_DiamondMenu", "song_ItAMenu", "song_FtCTitle", "song_CtM",
];

const T_END: u16 = 0;
const T_SHOWFRAME: u16 = 1;
const T_JPEGTABLES: u16 = 8;
const T_BGCOLOR: u16 = 9;
const T_STARTSOUND: u16 = 15;
const T_PLACE2: u16 = 26;
const T_SPRITE: u16 = 39;
const T_EXPORT: u16 = 56;
const T_FILEATTR: u16 = 69;
const T_PLACE3: u16 = 70;
const T_CSM: u16 = 74;
const T_SYMBOLCLASS: u16 = 76;
const T_DOABC2: u16 = 82;
const T_STARTSOUND2: u16 = 89;
const T_BINARYDATA: u16 = 87;
const DEFINE: [u16; 25] = [2, 6, 7, 10, 11, 14, 20, 21, 22, 32, 33, 34, 35, 36, 37, 39, 46, 48, 60, 75, 83, 84, 87, 90, 91];
const FONTS: [u16; 4] = [10, 48, 75, 91];
const FONT_EXTRA: [u16; 4] = [13, 62, 73, 88]; // font info / align zones / font name (refer to a font id)
const BITMAPS: [u16; 6] = [6, 20, 21, 35, 36, 90];
const SHAPES: [u16; 6] = [2, 22, 32, 83, 46, 84];
const BUTTONS: [u16; 2] = [7, 34];

pub struct SplitResult {
    pub menu: Vec<u8>,
}

struct Tag<'a> {
    code: u16,
    data: &'a [u8],
}

fn parse_tags(body: &[u8], mut p: usize, end: usize) -> Result<Vec<Tag<'_>>, String> {
    let mut v = Vec::new();
    while p + 2 <= end {
        let h = u16::from_le_bytes([body[p], body[p + 1]]);
        p += 2;
        let code = h >> 6;
        let mut len = (h & 0x3f) as usize;
        if len == 0x3f {
            len = u32::from_le_bytes(body.get(p..p + 4).ok_or("bad tag")?.try_into().unwrap()) as usize;
            p += 4;
        }
        let data = body.get(p..p + len).ok_or("tag past end")?;
        v.push(Tag { code, data });
        p += len;
        if code == T_END {
            break;
        }
    }
    Ok(v)
}

fn push_tag(out: &mut Vec<u8>, code: u16, data: &[u8]) {
    out.extend_from_slice(&((code << 6) | 0x3f).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
}

fn cid(t: &Tag) -> Option<u16> {
    (DEFINE.contains(&t.code) && t.data.len() >= 2).then(|| u16::from_le_bytes([t.data[0], t.data[1]]))
}

fn cstr(d: &[u8], p: usize) -> Option<(String, usize)> {
    let e = d[p..].iter().position(|&b| b == 0)? + p;
    Some((String::from_utf8_lossy(&d[p..e]).into_owned(), e + 1))
}

// ---- bit reader for MATRIX / CXFORM inside button records
struct Bits<'a> {
    d: &'a [u8],
    bit: usize,
}
impl Bits<'_> {
    fn ub(&mut self, n: usize) -> u32 {
        let mut v = 0u32;
        for _ in 0..n {
            let byte = self.d.get(self.bit / 8).copied().unwrap_or(0);
            v = (v << 1) | ((byte >> (7 - self.bit % 8)) & 1) as u32;
            self.bit += 1;
        }
        v
    }
    fn byte_pos(&self) -> usize {
        self.bit.div_ceil(8)
    }
}
fn skip_matrix(d: &[u8]) -> usize {
    let mut b = Bits { d, bit: 0 };
    if b.ub(1) == 1 {
        let n = b.ub(5) as usize;
        b.ub(n);
        b.ub(n);
    }
    if b.ub(1) == 1 {
        let n = b.ub(5) as usize;
        b.ub(n);
        b.ub(n);
    }
    let n = b.ub(5) as usize;
    b.ub(n);
    b.ub(n);
    b.byte_pos()
}
fn skip_cxform_alpha(d: &[u8]) -> usize {
    let mut b = Bits { d, bit: 0 };
    let add = b.ub(1);
    let mult = b.ub(1);
    let n = b.ub(4) as usize;
    if mult == 1 {
        b.ub(4 * n);
    }
    if add == 1 {
        b.ub(4 * n);
    }
    b.byte_pos()
}
fn skip_filters(d: &[u8]) -> Option<usize> {
    let count = *d.first()? as usize;
    let mut p = 1;
    for _ in 0..count {
        let id = *d.get(p)?;
        p += 1;
        p += match id {
            0 => 23,
            1 => 9,
            2 => 15,
            3 => 27,
            4 | 7 => {
                let n = *d.get(p)? as usize;
                1 + n * 5 + 19
            }
            5 => {
                let x = *d.get(p)? as usize;
                let y = *d.get(p + 1)? as usize;
                2 + 8 + x * y * 4 + 4 + 1
            }
            6 => 80,
            _ => return None,
        };
    }
    Some(p)
}

fn button_children(t: &Tag) -> Vec<u16> {
    let d = t.data;
    let mut out = Vec::new();
    let mut p = if t.code == 34 { 2 + 1 + 2 } else { 2 };
    while p < d.len() {
        let flags = d[p];
        if flags == 0 {
            break;
        }
        p += 1;
        if p + 4 > d.len() {
            break;
        }
        out.push(u16::from_le_bytes([d[p], d[p + 1]]));
        p += 4;
        p += skip_matrix(&d[p..]);
        if t.code == 34 {
            p += skip_cxform_alpha(&d[p..]);
            if flags & 0x10 != 0 {
                match skip_filters(&d[p..]) {
                    Some(n) => p += n,
                    None => break,
                }
            }
            if flags & 0x20 != 0 {
                p += 1;
            }
        }
    }
    out
}

pub fn split(file: &[u8]) -> Result<SplitResult, String> {
    if &file[..3] != b"FWS" {
        return Err("expected an uncompressed SWF".into());
    }
    let version = file[3];
    let body = &file[8..];
    let nbits = (body[0] >> 3) as usize;
    let header_len = (5 + nbits * 4 + 7) / 8 + 4;
    let tags = parse_tags(body, header_len, body.len())?;

    // characters, symbol classes, ABC blocks
    let mut char_tag: HashMap<u16, usize> = HashMap::new();
    let mut size: HashMap<u16, usize> = HashMap::new();
    let mut bitmap_ids: HashSet<u16> = HashSet::new();
    let mut sym_by_name: HashMap<String, u16> = HashMap::new();
    let mut name_by_sym: HashMap<u16, String> = HashMap::new();
    let mut abc_by_class: HashMap<String, usize> = HashMap::new();
    for (i, t) in tags.iter().enumerate() {
        if let Some(id) = cid(t) {
            char_tag.insert(id, i);
            size.insert(id, t.data.len());
            if BITMAPS.contains(&t.code) {
                bitmap_ids.insert(id);
            }
        }
        if t.code == T_SYMBOLCLASS {
            let n = u16::from_le_bytes([t.data[0], t.data[1]]) as usize;
            let mut p = 2;
            for _ in 0..n {
                let id = u16::from_le_bytes([t.data[p], t.data[p + 1]]);
                let (name, np) = cstr(t.data, p + 2).ok_or("bad SymbolClass")?;
                p = np;
                sym_by_name.insert(name.clone(), id);
                name_by_sym.insert(id, name);
            }
        }
        if t.code == T_DOABC2 {
            if let Some((name, _)) = cstr(t.data, 4) {
                abc_by_class.insert(name.replace('/', "."), i);
            }
        }
    }
    let abc_of = |i: usize| -> Result<Abc, String> {
        let t = &tags[i];
        let start = t.data[4..].iter().position(|&b| b == 0).ok_or("bad DoABC2")? + 5;
        Abc::parse(&t.data[start..])
    };

    // dependency graph between characters
    let mut deps: HashMap<u16, Vec<u16>> = HashMap::new();
    for (&id, &ti) in &char_tag {
        let t = &tags[ti];
        let mut d = Vec::new();
        if t.code == T_SPRITE {
            for it in parse_tags(t.data, 4, t.data.len())? {
                match it.code {
                    T_PLACE2 | T_PLACE3 => {
                        let fl = it.data[0];
                        let mut off = if it.code == T_PLACE3 { 2 } else { 1 } + 2;
                        if it.code == T_PLACE3 && it.data[1] & 0x08 != 0 {
                            off = cstr(it.data, off).ok_or("bad PlaceObject3")?.1;
                        }
                        if fl & 0x02 != 0 && off + 2 <= it.data.len() {
                            d.push(u16::from_le_bytes([it.data[off], it.data[off + 1]]));
                        }
                    }
                    T_STARTSOUND => d.push(u16::from_le_bytes([it.data[0], it.data[1]])),
                    T_STARTSOUND2 => {
                        if let Some((n, _)) = cstr(it.data, 0) {
                            if let Some(&s) = sym_by_name.get(&n) {
                                d.push(s);
                            }
                        }
                    }
                    _ => {}
                }
            }
        } else if BUTTONS.contains(&t.code) {
            d.extend(button_children(t));
        } else if SHAPES.contains(&t.code) && !bitmap_ids.is_empty() {
            // bitmap fills: fill type 0x40..0x43 followed by a bitmap id (may over-include)
            for w in t.data.windows(3) {
                if (0x40..=0x43).contains(&w[0]) {
                    let b = u16::from_le_bytes([w[1], w[2]]);
                    if bitmap_ids.contains(&b) {
                        d.push(b);
                    }
                }
            }
        }
        // code attached to a symbol may create other symbols
        if let Some(name) = name_by_sym.get(&id) {
            if let Some(&ai) = abc_by_class.get(name) {
                for n in abc_of(ai)?.all_names() {
                    if let Some(&s) = sym_by_name.get(&n) {
                        if s != id {
                            d.push(s);
                        }
                    }
                }
            }
        }
        d.retain(|x| char_tag.contains_key(x));
        deps.insert(id, d);
    }
    let closure = |roots: &mut dyn Iterator<Item = u16>| -> BTreeSet<u16> {
        let mut seen = BTreeSet::new();
        let mut st: Vec<u16> = roots.filter(|r| char_tag.contains_key(r)).collect();
        while let Some(x) = st.pop() {
            if seen.insert(x) {
                st.extend(deps.get(&x).into_iter().flatten().copied());
            }
        }
        seen
    };

    // Main's game start methods name the symbols each game uses
    let main_i = *abc_by_class.get("com.innersloth.henry.Main").ok_or("Main not found")?;
    let main = abc_of(main_i)?;
    let lay = main.layout()?;
    let mut main_game_names: HashSet<String> = HashSet::new();
    let mut game_roots: Vec<HashSet<String>> = Vec::new();
    for (method, _, pkg) in GAMES {
        let mi = *lay.instance_methods.get(&(b"Main".to_vec(), method.as_bytes().to_vec())).ok_or(format!("Main.{method} not found"))?;
        let body = lay.bodies.iter().find(|b| b.method == mi).ok_or("method body not found")?;
        let code = &main.rest[body.code_at..body.code_at + body.code_len];
        let mut names = HashSet::new();
        for ins in crate::fixes::decode(code)? {
            if matches!(ins.op, 0x60 | 0x5d | 0x5e | 0x66 | 0x4a | 0x46 | 0x4f | 0x80) {
                if let Some(n) = main.full_name(ins.arg) {
                    if sym_by_name.contains_key(&n) {
                        names.insert(n);
                    }
                }
            }
        }
        // plus everything the game's own code package mentions
        let pkg_dot = pkg.replace('/', ".");
        for (cls, &ai) in &abc_by_class {
            if cls.starts_with(&pkg_dot) {
                for n in abc_of(ai)?.all_names() {
                    if sym_by_name.contains_key(&n) {
                        names.insert(n);
                    }
                }
            }
        }
        main_game_names.extend(names.iter().cloned());
        game_roots.push(names);
    }
    let game_sets: Vec<BTreeSet<u16>> = game_roots.iter().map(|r| closure(&mut r.iter().filter_map(|n| sym_by_name.get(n).copied()))).collect();
    let any_game: BTreeSet<u16> = game_sets.iter().flatten().copied().collect();

    // menu: core screens, everything no game reaches, and whatever the non-game code
    // (MainScene, bios, achievements, helpers, Main outside the Start methods) mentions
    let mut menu_roots: Vec<u16> = MENU_CORE.iter().filter_map(|n| sym_by_name.get(*n).copied()).collect();
    menu_roots.extend(char_tag.keys().copied().filter(|id| !any_game.contains(id)));
    for (cls, &ai) in &abc_by_class {
        let is_symbol = sym_by_name.contains_key(cls);
        let is_game_code = GAMES.iter().any(|(_, _, pkg)| cls.starts_with(&pkg.replace('/', ".")));
        if is_symbol || is_game_code || cls == "com.innersloth.henry.Main" {
            continue;
        }
        for n in abc_of(ai)?.all_names() {
            if let Some(&s) = sym_by_name.get(&n) {
                menu_roots.push(s);
            }
        }
    }
    for n in main.all_names() {
        if !main_game_names.contains(&n) {
            if let Some(&s) = sym_by_name.get(&n) {
                menu_roots.push(s);
            }
        }
    }
    let menu = closure(&mut menu_roots.into_iter());
    let moved: BTreeSet<u16> = any_game.difference(&menu).copied().collect();
    if moved.is_empty() {
        return Err("nothing to split".into());
    }


    // classes whose symbol moved go with it
    let moved_classes: HashSet<usize> = moved.iter().filter_map(|id| name_by_sym.get(id).and_then(|n| abc_by_class.get(n).copied())).collect();

    // ---- one small SWF per game (packed into the menu file below)
    let mut games: Vec<(String, Vec<u8>)> = Vec::new();
    for (gi, (_, class_name, _)) in GAMES.iter().enumerate() {
        let set = &game_sets[gi];
        let mut g = Vec::new();
        g.extend_from_slice(b"FWS");
        g.push(version);
        g.extend_from_slice(&[0; 4]);
        g.extend_from_slice(&body[..header_len]);
        let mut symbols = Vec::new();
        for (i, t) in tags.iter().enumerate() {
            let keep = match t.code {
                T_FILEATTR | T_BGCOLOR | T_JPEGTABLES => true,
                c if FONTS.contains(&c) || FONT_EXTRA.contains(&c) => true,
                T_CSM => t.data.len() >= 2 && set.contains(&u16::from_le_bytes([t.data[0], t.data[1]])),
                T_DOABC2 => moved_classes.contains(&i) && name_of_abc(t).and_then(|n| sym_by_name.get(&n)).is_some_and(|id| set.contains(id)),
                _ => cid(t).is_some_and(|id| set.contains(&id)),
            };
            if keep {
                push_tag(&mut g, t.code, t.data);
            }
            if let Some(id) = cid(t) {
                if set.contains(&id) {
                    if let Some(n) = name_by_sym.get(&id) {
                        symbols.push((id, n.clone()));
                    }
                }
            }
        }
        let mut sc = Vec::new();
        sc.extend_from_slice(&(symbols.len() as u16).to_le_bytes());
        for (id, n) in &symbols {
            sc.extend_from_slice(&id.to_le_bytes());
            sc.extend_from_slice(n.as_bytes());
            sc.push(0);
        }
        push_tag(&mut g, T_SYMBOLCLASS, &sc);
        push_tag(&mut g, T_SHOWFRAME, &[]);
        push_tag(&mut g, T_END, &[]);
        let total = g.len() as u32;
        g[4..8].copy_from_slice(&total.to_le_bytes());
        games.push((class_name.to_string(), crate::deflate::compress_swf(&g)));
    }
    // ---- the menu file (Henry.swf), with the packed games added
    let mut out = Vec::with_capacity(file.len());
    out.extend_from_slice(b"FWS");
    out.push(version);
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&body[..header_len]);
    let mut next_id = tags.iter().filter_map(cid).max().unwrap_or(0) as u32 + 1;
    for (i, t) in tags.iter().enumerate() {
        if t.code == T_SHOWFRAME {
            // the packed games + their classes, just before the (only) frame ends
            let mut sc = (games.len() as u16).to_le_bytes().to_vec();
            for (class_name, data) in &games {
                if next_id > 0xffff {
                    return Err("no free character ids".into());
                }
                let mut bin = (next_id as u16).to_le_bytes().to_vec();
                bin.extend_from_slice(&[0, 0, 0, 0]);
                bin.extend_from_slice(data);
                push_tag(&mut out, T_BINARYDATA, &bin);
                sc.extend_from_slice(&(next_id as u16).to_le_bytes());
                sc.extend_from_slice(class_name.as_bytes());
                sc.push(0);
                next_id += 1;
            }
            push_tag(&mut out, T_SYMBOLCLASS, &sc);
        }
        if let Some(id) = cid(t) {
            if moved.contains(&id) {
                continue;
            }
        }
        if t.code == T_CSM && t.data.len() >= 2 && moved.contains(&u16::from_le_bytes([t.data[0], t.data[1]])) {
            continue;
        }
        if moved_classes.contains(&i) {
            continue;
        }
        match t.code {
            T_SYMBOLCLASS => push_tag(&mut out, t.code, &filter_symbols(t.data, |id| !moved.contains(&id))?),
            T_EXPORT => push_tag(&mut out, t.code, &filter_symbols(t.data, |id| !moved.contains(&id))?),
            _ => push_tag(&mut out, t.code, t.data),
        }
    }
    let total = out.len() as u32;
    out[4..8].copy_from_slice(&total.to_le_bytes());

    Ok(SplitResult { menu: out })
}

fn name_of_abc(t: &Tag) -> Option<String> {
    cstr(t.data, 4).map(|(n, _)| n.replace('/', "."))
}

/// Rewrites a SymbolClass / ExportAssets tag keeping only some ids.
fn filter_symbols(d: &[u8], keep: impl Fn(u16) -> bool) -> Result<Vec<u8>, String> {
    let n = u16::from_le_bytes([d[0], d[1]]) as usize;
    let mut p = 2;
    let mut kept: Vec<&[u8]> = Vec::new();
    for _ in 0..n {
        let start = p;
        let id = u16::from_le_bytes([d[p], d[p + 1]]);
        let (_, np) = cstr(d, p + 2).ok_or("bad symbol list")?;
        p = np;
        if id == 0 || keep(id) {
            kept.push(&d[start..p]);
        }
    }
    let mut out = (kept.len() as u16).to_le_bytes().to_vec();
    for k in kept {
        out.extend_from_slice(k);
    }
    Ok(out)
}
