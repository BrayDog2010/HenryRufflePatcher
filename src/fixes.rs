//! Small bug fixes applied to the game's compiled ActionScript (on the user's
//! machine). Only patch rules live here, never game code.
//!
//! Fix 1 - double title screen: Main.ftcLoaded() runs once per loaded game file and
//! shows the title screen when "loaderFtC.content && loaderCtM.content && loaderCtM2"
//! - the last check is missing ".content", so if HenryCtM2.swf finishes loading
//! last (as it does in Ruffle) the title screen (Innersloth logo + title song) is
//! created twice. We insert the missing "getproperty content".
//!
//! Fix 2 - load each game only when it's played: Main creates three
//! flash.display.Loader objects and loads HenryFtC/HenryCtM/HenryCtM2 at startup
//! (~4.3 GB extra in Ruffle). We point Main's "Loader" at rfix.Loader (our shim),
//! which defers each load until that game is started.
//!
//! Fix 3 - build the packed games on demand: see defer_game_starts() below.

pub enum FixResult {
    Applied,
    AlreadyFixed,
    NotFound(String),
}

struct R<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> R<'a> {
    fn u8(&mut self) -> Result<u8, String> {
        let b = *self.d.get(self.p).ok_or("ABC ended early")?;
        self.p += 1;
        Ok(b)
    }
    fn u30(&mut self) -> Result<u32, String> {
        let mut r = 0u32;
        for i in 0..5 {
            let b = self.u8()?;
            r |= ((b & 0x7f) as u32) << (7 * i);
            if b & 0x80 == 0 {
                break;
            }
        }
        Ok(r)
    }
    fn skip(&mut self, n: usize) -> Result<(), String> {
        if self.p + n > self.d.len() {
            return Err("ABC ended early".into());
        }
        self.p += n;
        Ok(())
    }
    fn traits(&mut self, mut each: impl FnMut(u32, u8, u32)) -> Result<(), String> {
        let n = self.u30()?;
        for _ in 0..n {
            let name = self.u30()?;
            let kind = self.u8()?;
            match kind & 0x0f {
                0 | 6 => {
                    self.u30()?;
                    self.u30()?;
                    if self.u30()? != 0 {
                        self.u8()?;
                    }
                }
                1..=5 => {
                    self.u30()?;
                    let idx = self.u30()?;
                    each(name, kind & 0x0f, idx);
                }
                _ => return Err("bad trait kind".into()),
            }
            if kind & 0x40 != 0 {
                let m = self.u30()?;
                for _ in 0..m {
                    self.u30()?;
                }
            }
        }
        Ok(())
    }
}

fn write_u30(out: &mut Vec<u8>, mut v: u32) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            out.push(b | 0x80);
        } else {
            out.push(b);
            return;
        }
    }
}

/// Operand layout of each AVM2 opcode, enough to walk a method body.
enum Op {
    None,
    U30,
    U30x2,
    U8,
    Branch,
    Switch,
    Debug,
}

fn op_kind(op: u8) -> Option<Op> {
    use Op::*;
    Some(match op {
        0x01..=0x03 | 0x07 | 0x09 | 0x1c..=0x1e | 0x1f | 0x20 | 0x21 | 0x23 | 0x26..=0x2b | 0x30 | 0x35..=0x3e | 0x47 | 0x48 | 0x50..=0x52 | 0x57 | 0x64
        | 0x70..=0x78 | 0x81..=0x85 | 0x87..=0x89 | 0x90 | 0x91 | 0x93 | 0x95..=0x97 | 0xa0..=0xb1 | 0xb3 | 0xb4 | 0xc0 | 0xc1 | 0xc4..=0xc7 | 0xd0..=0xd7
        | 0xf3 => None,
        0x04..=0x06 | 0x08 | 0x25 | 0x2c..=0x2f | 0x31 | 0x40..=0x42 | 0x49 | 0x53 | 0x55 | 0x56 | 0x58..=0x5a | 0x5d..=0x63 | 0x66..=0x68 | 0x6a | 0x6c..=0x6f
        | 0x80 | 0x86 | 0x92 | 0x94 | 0xb2 | 0xc2 | 0xc3 | 0xf0..=0xf2 => U30,
        0x32 | 0x43..=0x46 | 0x4a | 0x4c | 0x4e | 0x4f => U30x2,
        0x24 | 0x65 => U8,
        0x0c..=0x1a => Branch,
        0x1b => Switch,
        0xef => Debug,
        _ => return Option::None,
    })
}

pub struct Insn {
    pub at: usize,
    pub op: u8,
    pub arg: u32,
}

pub fn decode(code: &[u8]) -> Result<Vec<Insn>, String> {
    let mut v = Vec::new();
    let mut r = R { d: code, p: 0 };
    while r.p < code.len() {
        let at = r.p;
        let op = r.u8()?;
        let mut arg = 0;
        match op_kind(op).ok_or_else(|| format!("unknown opcode 0x{op:02x}"))? {
            Op::None => {}
            Op::U30 => arg = r.u30()?,
            Op::U30x2 => {
                arg = r.u30()?;
                r.u30()?;
            }
            Op::U8 => {
                r.u8()?;
            }
            Op::Branch => r.skip(3)?,
            Op::Switch => {
                r.skip(3)?;
                let n = r.u30()?;
                r.skip(3 * (n as usize + 1))?;
            }
            Op::Debug => {
                r.u8()?;
                r.u30()?;
                r.u8()?;
                r.u30()?;
            }
        }
        v.push(Insn { at, op, arg });
    }
    Ok(v)
}

fn s24(b: &[u8]) -> i32 {
    ((b[0] as u32 | (b[1] as u32) << 8 | (b[2] as u32) << 16) << 8) as i32 >> 8
}

fn put_s24(b: &mut [u8], v: i32) {
    b[0] = v as u8;
    b[1] = (v >> 8) as u8;
    b[2] = (v >> 16) as u8;
}

/// Inserts 'extra' at byte offset 'pos' of 'code', fixing branch offsets that cross it.
pub fn insert_code(code: &[u8], pos: usize, extra: &[u8]) -> Result<Vec<u8>, String> {
    let insns = decode(code)?;
    let n = extra.len() as i64;
    let moved = |x: usize| if x >= pos { x as i64 + n } else { x as i64 };
    let mut out = code[..pos].to_vec();
    out.extend_from_slice(extra);
    out.extend_from_slice(&code[pos..]);
    for i in &insns {
        let fix = |out: &mut Vec<u8>, field: usize, from: usize| {
            let off = s24(&code[field..field + 3]) as i64;
            let target = from as i64 + off;
            let new_off = moved(target as usize) - moved(from);
            let f = moved(field) as usize;
            put_s24(&mut out[f..f + 3], new_off as i32);
        };
        if (0x0c..=0x1a).contains(&i.op) {
            fix(&mut out, i.at + 1, i.at + 4); // relative to the next instruction
        } else if i.op == 0x1b {
            fix(&mut out, i.at + 1, i.at); // relative to the switch itself
            let mut r = R { d: code, p: i.at + 4 };
            let cases = r.u30()? as usize;
            for k in 0..=cases {
                fix(&mut out, r.p + 3 * k, i.at);
            }
        }
    }
    Ok(out)
}

pub fn fix_double_title(abc: &[u8]) -> Result<(Vec<u8>, FixResult), String> {
    let mut r = R { d: abc, p: 4 };
    // constant pool
    let n = r.u30()?;
    for _ in 1..n.max(1) {
        r.u30()?;
    }
    let n = r.u30()?;
    for _ in 1..n.max(1) {
        r.u30()?;
    }
    let n = r.u30()?;
    r.skip(8 * (n.max(1) as usize - 1))?;
    let n = r.u30()?;
    let mut strings: Vec<&[u8]> = vec![b""];
    for _ in 1..n.max(1) {
        let l = r.u30()? as usize;
        strings.push(&abc[r.p..r.p + l]);
        r.skip(l)?;
    }
    let n = r.u30()?;
    let mut ns: Vec<(u8, u32)> = vec![(0, 0)];
    for _ in 1..n.max(1) {
        let k = r.u8()?;
        ns.push((k, r.u30()?));
    }
    let n = r.u30()?;
    for _ in 1..n.max(1) {
        let c = r.u30()?;
        for _ in 0..c {
            r.u30()?;
        }
    }
    let n = r.u30()?;
    let mut mn: Vec<(u32, u32)> = vec![(0, 0)]; // (ns index or 0, name string index)
    for _ in 1..n.max(1) {
        let k = r.u8()?;
        match k {
            0x07 | 0x0d => {
                let a = r.u30()?;
                let b = r.u30()?;
                mn.push((a, b));
            }
            0x0f | 0x10 => mn.push((0, r.u30()?)),
            0x11 | 0x12 => mn.push((0, 0)),
            0x09 | 0x0e => {
                let name = r.u30()?;
                r.u30()?;
                mn.push((0, name));
            }
            0x1b | 0x1c => {
                r.u30()?;
                mn.push((0, 0));
            }
            0x1d => {
                r.u30()?;
                let c = r.u30()?;
                for _ in 0..c {
                    r.u30()?;
                }
                mn.push((0, 0));
            }
            _ => return Err(format!("unknown multiname kind 0x{k:02x}")),
        }
    }
    let name_of = |i: u32| strings.get(mn.get(i as usize).map_or(0, |m| m.1) as usize).copied().unwrap_or(b"");
    let ns_of = |i: u32| {
        let nsi = mn.get(i as usize).map_or(0, |m| m.0) as usize;
        strings.get(ns.get(nsi).map_or(0, |x| x.1) as usize).copied().unwrap_or(b"")
    };
    // methods
    let n = r.u30()?;
    for _ in 0..n {
        let pc = r.u30()?;
        r.u30()?;
        for _ in 0..pc {
            r.u30()?;
        }
        r.u30()?;
        let flags = r.u8()?;
        if flags & 0x08 != 0 {
            let oc = r.u30()?;
            for _ in 0..oc {
                r.u30()?;
                r.u8()?;
            }
        }
        if flags & 0x80 != 0 {
            for _ in 0..pc {
                r.u30()?;
            }
        }
    }
    // metadata
    let n = r.u30()?;
    for _ in 0..n {
        r.u30()?;
        let c = r.u30()?;
        for _ in 0..2 * c {
            r.u30()?;
        }
    }
    // instances
    let classes = r.u30()?;
    let mut target_method: Option<u32> = None;
    for _ in 0..classes {
        let name = r.u30()?;
        r.u30()?;
        let flags = r.u8()?;
        if flags & 0x08 != 0 {
            r.u30()?;
        }
        let ic = r.u30()?;
        for _ in 0..ic {
            r.u30()?;
        }
        r.u30()?;
        let is_main = name_of(name) == b"Main" && ns_of(name) == b"com.innersloth.henry";
        r.traits(|tname, kind, idx| {
            if is_main && kind == 1 && name_of(tname) == b"ftcLoaded" {
                target_method = Some(idx);
            }
        })?;
    }
    for _ in 0..classes {
        r.u30()?;
        r.traits(|_, _, _| {})?;
    }
    let n = r.u30()?;
    for _ in 0..n {
        r.u30()?;
        r.traits(|_, _, _| {})?;
    }
    let Some(target) = target_method else { return Ok((abc.to_vec(), FixResult::NotFound("Main.ftcLoaded not in this block".into()))) };
    let content_mn = (1..mn.len() as u32).find(|&i| name_of(i) == b"content" && ns_of(i).is_empty() && abc_mn_is_qname(&mn, &ns, i));
    let Some(content_mn) = content_mn else { return Ok((abc.to_vec(), FixResult::NotFound("no 'content' name".into()))) };
    // method bodies
    let n = r.u30()?;
    for _ in 0..n {
        let method = r.u30()?;
        for _ in 0..4 {
            r.u30()?;
        }
        let len_at = r.p;
        let code_len = r.u30()? as usize;
        let code_at = r.p;
        r.skip(code_len)?;
        let code = &abc[code_at..code_at + code_len];
        if method == target {
            let insns = decode(code)?;
            // getlocal0; getproperty loaderCtM2; <next>
            for w in insns.windows(3) {
                if w[0].op == 0xd0 && w[1].op == 0x66 && name_of(w[1].arg) == b"loaderCtM2" {
                    if w[2].op == 0x66 && w[2].arg == content_mn {
                        return Ok((abc.to_vec(), FixResult::AlreadyFixed));
                    }
                    let mut extra = vec![0x66];
                    write_u30(&mut extra, content_mn);
                    let new_code = insert_code(code, w[2].at, &extra)?;
                    // exception ranges (none expected here) would also need shifting
                    let mut er = R { d: abc, p: code_at + code_len };
                    if er.u30()? != 0 {
                        return Ok((abc.to_vec(), FixResult::NotFound("unexpected exception table".into())));
                    }
                    let mut out = abc[..len_at].to_vec();
                    write_u30(&mut out, new_code.len() as u32);
                    out.extend_from_slice(&new_code);
                    out.extend_from_slice(&abc[code_at + code_len..]);
                    return Ok((out, FixResult::Applied));
                }
            }
            return Ok((abc.to_vec(), FixResult::NotFound("pattern not found in ftcLoaded".into())));
        }
        let ec = r.u30()?;
        for _ in 0..ec * 5 {
            r.u30()?;
        }
        r.traits(|_, _, _| {})?;
    }
    Ok((abc.to_vec(), FixResult::NotFound("method body not found".into())))
}

fn abc_mn_is_qname(mn: &[(u32, u32)], ns: &[(u8, u32)], i: u32) -> bool {
    let nsi = mn[i as usize].0 as usize;
    nsi != 0 && ns.get(nsi).is_some_and(|n| n.0 == 0x16) // PackageNamespace("")
}

/// Fix 2: in Main's ABC, QName(PackageNamespace("flash.display"),"Loader") ->
/// QName(PackageNamespace("rfix"),"Loader").
pub fn lazy_loading(abc: &[u8]) -> Result<(Vec<u8>, FixResult), String> {
    let mut r = R { d: abc, p: 4 };
    for _ in 0..2 {
        let n = r.u30()?;
        for _ in 1..n.max(1) {
            r.u30()?;
        }
    }
    let n = r.u30()?;
    r.skip(8 * (n.max(1) as usize - 1))?;
    // strings
    let str_start = r.p;
    let n = r.u30()?;
    let mut strings: Vec<&[u8]> = vec![b""];
    for _ in 1..n.max(1) {
        let l = r.u30()? as usize;
        strings.push(&abc[r.p..r.p + l]);
        r.skip(l)?;
    }
    let str_end = r.p;
    // namespaces
    let n = r.u30()?;
    let mut ns: Vec<(u8, u32)> = vec![(0, 0)];
    for _ in 1..n.max(1) {
        let k = r.u8()?;
        ns.push((k, r.u30()?));
    }
    let ns_end = r.p;
    // namespace sets (copied as-is)
    let n = r.u30()?;
    for _ in 1..n.max(1) {
        let c = r.u30()?;
        for _ in 0..c {
            r.u30()?;
        }
    }
    let nsset_end = r.p;
    // multinames: keep each entry's raw bytes, remember QNames
    let n = r.u30()?;
    let mut entries: Vec<(&[u8], Option<(u8, u32, u32)>)> = Vec::new();
    for _ in 1..n.max(1) {
        let s = r.p;
        let k = r.u8()?;
        let mut q = None;
        match k {
            0x07 | 0x0d => {
                let a = r.u30()?;
                let b = r.u30()?;
                q = Some((k, a, b));
            }
            0x0f | 0x10 | 0x1b | 0x1c => {
                r.u30()?;
            }
            0x11 | 0x12 => {}
            0x09 | 0x0e => {
                r.u30()?;
                r.u30()?;
            }
            0x1d => {
                r.u30()?;
                let c = r.u30()?;
                for _ in 0..c {
                    r.u30()?;
                }
            }
            _ => return Err(format!("unknown multiname kind 0x{k:02x}")),
        }
        entries.push((&abc[s..r.p], q));
    }
    let mn_end = r.p;

    let find_str = |s: &[u8]| strings.iter().position(|x| *x == s).map(|i| i as u32);
    let pkg_ns = |name: Option<u32>| name.and_then(|si| ns.iter().position(|&(k, n)| k == 0x16 && n == si).map(|i| i as u32));
    let loader = find_str(b"Loader");
    let display_ns = pkg_ns(find_str(b"flash.display"));
    let rfix_ns_existing = pkg_ns(find_str(b"rfix"));
    let is_target = |q: &Option<(u8, u32, u32)>, nsi: Option<u32>| matches!((q, nsi, loader), (Some((0x07, a, b)), Some(x), Some(l)) if *a == x && *b == l);
    if entries.iter().any(|(_, q)| is_target(q, rfix_ns_existing)) {
        return Ok((abc.to_vec(), FixResult::AlreadyFixed));
    }
    if !entries.iter().any(|(_, q)| is_target(q, display_ns)) {
        return Ok((abc.to_vec(), FixResult::NotFound("Main doesn't create a Loader".into())));
    }
    // add "rfix" string and PackageNamespace("rfix") at the end of their pools
    let mut out = abc[..str_start].to_vec();
    let rfix_str = match find_str(b"rfix") {
        Some(i) => {
            out.extend_from_slice(&abc[str_start..str_end]);
            i
        }
        None => {
            write_u30(&mut out, strings.len() as u32 + 1);
            for s in &strings[1..] {
                write_u30(&mut out, s.len() as u32);
                out.extend_from_slice(s);
            }
            write_u30(&mut out, 4);
            out.extend_from_slice(b"rfix");
            strings.len() as u32
        }
    };
    let rfix_ns = ns.len() as u32;
    write_u30(&mut out, ns.len() as u32 + 1);
    for (k, n) in &ns[1..] {
        out.push(*k);
        write_u30(&mut out, *n);
    }
    out.push(0x16);
    write_u30(&mut out, rfix_str);
    out.extend_from_slice(&abc[ns_end..nsset_end]);
    write_u30(&mut out, entries.len() as u32 + 1);
    for (raw, q) in &entries {
        if is_target(q, display_ns) {
            out.push(0x07);
            write_u30(&mut out, rfix_ns);
            write_u30(&mut out, loader.unwrap());
        } else {
            out.extend_from_slice(raw);
        }
    }
    out.extend_from_slice(&abc[mn_end..]);
    Ok((out, FixResult::Applied))
}

/// Fix 3 - build the packed games on demand: at the top of Main.StartBtB/StartEtP/
/// StartStD/StartItA insert
///     if (rfix.GameFiles.deferIfNeeded("rfix.GameBtB", this, this.StartBtB, skipIntro)) return;
/// so the game (packed inside Henry.swf by split.rs) is built before it starts.
pub fn defer_game_starts(abc_bytes: &[u8], games: &[(&str, &str)]) -> Result<(Vec<u8>, usize), String> {
    use crate::abc::{write_u30, Abc, R as AR};
    let mut abc = Abc::parse(abc_bytes)?;
    let rfix = abc.add_package_ns(b"rfix");
    let game_files = abc.add_qname(rfix, b"GameFiles");
    let public = abc.add_package_ns(b"");
    let defer = abc.add_qname(public, b"deferIfNeeded");
    let urls: Vec<u32> = games.iter().map(|(_, url)| abc.add_string(url.as_bytes())).collect();
    // the multiname Main itself uses for "this.StartX"
    let method_mn: Vec<Option<u32>> = games
        .iter()
        .map(|(m, _)| {
            (1..abc.mn.len() as u32).find(|&i| abc.simple_name(i) == m.as_bytes() && matches!(abc.mn[i as usize], crate::abc::Mn::QName { .. }))
        })
        .collect();
    let lay = abc.layout()?;
    // (start, end, replacement) ranges in 'rest', applied from the end
    let mut ranges: Vec<(usize, usize, Vec<u8>)> = Vec::new();
    for (gi, (method, _)) in games.iter().enumerate() {
        let Some(&mi) = lay.instance_methods.get(&(b"Main".to_vec(), method.as_bytes().to_vec())) else { continue };
        let Some(mmn) = method_mn[gi] else { continue };
        let Some(body) = lay.bodies.iter().find(|b| b.method == mi) else { continue };
        let code = &abc.rest[body.code_at..body.code_at + body.code_len];
        if code.first() == Some(&0x60) {
            continue; // already patched
        }
        let mut pro = vec![0x60];
        write_u30(&mut pro, game_files);
        pro.push(0x2c);
        write_u30(&mut pro, urls[gi]);
        pro.extend_from_slice(&[0xd0, 0xd0, 0x66]);
        write_u30(&mut pro, mmn);
        pro.push(0xd1);
        pro.push(0x46);
        write_u30(&mut pro, defer);
        write_u30(&mut pro, 4);
        pro.extend_from_slice(&[0x12, 0x01, 0x00, 0x00, 0x47]); // iffalse +1; returnvoid
        let new_code = insert_code(code, 0, &pro)?;
        let mut r = AR::new(&abc.rest, body.max_stack_at);
        let max_stack = r.u30()?;
        let local = r.u30()?;
        let init_scope = r.u30()?;
        let max_scope = r.u30()?;
        let mut seg = Vec::new();
        write_u30(&mut seg, max_stack.max(5));
        write_u30(&mut seg, local);
        write_u30(&mut seg, init_scope);
        write_u30(&mut seg, max_scope);
        write_u30(&mut seg, new_code.len() as u32);
        seg.extend_from_slice(&new_code);
        let mut r = AR::new(&abc.rest, body.code_at + body.code_len);
        let ec = r.u30()?;
        write_u30(&mut seg, ec);
        let shift = pro.len() as u32;
        for _ in 0..ec {
            write_u30(&mut seg, r.u30()? + shift);
            write_u30(&mut seg, r.u30()? + shift);
            write_u30(&mut seg, r.u30()? + shift);
            write_u30(&mut seg, r.u30()?);
            write_u30(&mut seg, r.u30()?);
        }
        ranges.push((body.max_stack_at, r.p, seg));
    }
    let count = ranges.len();
    ranges.sort_by(|a, b| b.0.cmp(&a.0));
    let mut rest = abc.rest.clone();
    for (s, e, bytes) in ranges {
        rest.splice(s..e, bytes);
    }
    abc.rest = rest;
    Ok((abc.serialize(), count))
}
