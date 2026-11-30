//! Patches one game file: renames the two AIR-only packages (flash.filesystem,
//! flash.desktop) to our stand-ins, inserts the replacement classes (src/shim.abc)
//! and, for Henry.swf, the data pack and the bug fixes from fixes.rs.
//! Contains no game code.

use crate::inflate::zlib_decompress;

/// Compiled replacement classes (rfix.*), our own code. DoABC2 tag body.
const SHIM_TAG: &[u8] = include_bytes!("shim.abc");

const RENAMES: [(&[u8], &[u8]); 2] = [
    (b"flash.filesystem", b"rfix.filesystem"),
    (b"flash.desktop", b"rfix.desktop"),
];

/// Tag codes whose body starts with a newly defined character id.
const DEFINE_TAGS: [u16; 25] = [2, 6, 7, 10, 11, 14, 20, 21, 22, 32, 33, 34, 35, 36, 37, 39, 46, 48, 60, 75, 83, 84, 87, 90, 91];

const TAG_END: u16 = 0;
const TAG_DOABC: u16 = 72;
const TAG_DOABC2: u16 = 82;
const TAG_SYMBOLCLASS: u16 = 76;
const TAG_BINARYDATA: u16 = 87;

pub struct PatchStats {
    pub renamed: usize,
    pub abc_tags: usize,
    /// messages about game bug fixes (see fixes.rs)
    pub fixes: Vec<String>,
}

fn read_u30(d: &[u8], p: &mut usize) -> Result<u32, String> {
    let mut r: u32 = 0;
    for i in 0..5 {
        let b = *d.get(*p).ok_or("ABC data ended early")?;
        *p += 1;
        r |= ((b & 0x7f) as u32) << (7 * i);
        if b & 0x80 == 0 {
            break;
        }
    }
    Ok(r)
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

/// Renames the AIR package strings in an ABC block's string pool.
fn patch_abc(abc: &[u8], stats: &mut PatchStats) -> Result<Option<Vec<u8>>, String> {
    let mut p = 4; // minor + major version
    let n = read_u30(abc, &mut p)?; // ints
    for _ in 1..n.max(1) {
        read_u30(abc, &mut p)?;
    }
    let n = read_u30(abc, &mut p)?; // uints
    for _ in 1..n.max(1) {
        read_u30(abc, &mut p)?;
    }
    let n = read_u30(abc, &mut p)?; // doubles
    p += 8 * (n.max(1) as usize - 1);
    let pool_start = p;
    let n = read_u30(abc, &mut p)?;
    let mut strings: Vec<&[u8]> = Vec::with_capacity(n as usize);
    for _ in 1..n.max(1) {
        let len = read_u30(abc, &mut p)? as usize;
        let s = abc.get(p..p + len).ok_or("bad ABC string")?;
        strings.push(s);
        p += len;
    }
    let pool_end = p;
    let mut changed = false;
    let mut new_strings: Vec<&[u8]> = Vec::with_capacity(strings.len());
    for s in strings {
        match RENAMES.iter().find(|(from, _)| *from == s) {
            Some((_, to)) => {
                new_strings.push(to);
                stats.renamed += 1;
                changed = true;
            }
            None => new_strings.push(s),
        }
    }
    if !changed {
        return Ok(None);
    }
    let mut out = Vec::with_capacity(abc.len() + 16);
    out.extend_from_slice(&abc[..pool_start]);
    write_u30(&mut out, new_strings.len() as u32 + 1);
    for s in new_strings {
        write_u30(&mut out, s.len() as u32);
        out.extend_from_slice(s);
    }
    out.extend_from_slice(&abc[pool_end..]);
    Ok(Some(out))
}

fn push_tag(out: &mut Vec<u8>, code: u16, data: &[u8]) {
    // always the long form; valid for every tag
    out.extend_from_slice(&((code << 6) | 0x3f).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
}

pub fn decompress_swf(raw: &[u8]) -> Result<(u8, Vec<u8>), String> {
    if raw.len() < 8 {
        return Err("file is too small to be a SWF".into());
    }
    let version = raw[3];
    let declared = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
    match &raw[..3] {
        b"FWS" => Ok((version, raw[8..].to_vec())),
        b"CWS" => Ok((version, zlib_decompress(&raw[8..], declared.saturating_sub(8))?)),
        b"ZWS" => Err("LZMA-compressed SWF is not supported".into()),
        _ => Err("not a SWF file".into()),
    }
}

struct Tag<'a> {
    code: u16,
    data: &'a [u8],
}

fn parse_tags(body: &[u8]) -> Result<(usize, Vec<Tag<'_>>), String> {
    let nbits = (body.first().ok_or("empty SWF")? >> 3) as usize;
    let header_len = (5 + nbits * 4 + 7) / 8 + 4;
    let mut p = header_len;
    let mut tags = Vec::new();
    while p + 2 <= body.len() {
        let h = u16::from_le_bytes([body[p], body[p + 1]]);
        p += 2;
        let code = h >> 6;
        let mut len = (h & 0x3f) as usize;
        if len == 0x3f {
            len = u32::from_le_bytes(body.get(p..p + 4).ok_or("bad tag header")?.try_into().unwrap()) as usize;
            p += 4;
        }
        let data = body.get(p..p + len).ok_or("SWF tag runs past end of file")?;
        tags.push(Tag { code, data });
        p += len;
        if code == TAG_END {
            break;
        }
    }
    Ok((header_len, tags))
}

pub fn is_already_patched(body: &[u8]) -> bool {
    match parse_tags(body) {
        Ok((_, tags)) => tags.iter().any(|t| t.code == TAG_DOABC2 && t.data.get(4..9) == Some(b"rfix\0".as_slice())),
        Err(_) => false,
    }
}

/// Returns the patched SWF uncompressed (FWS); the patcher compresses it when saving.
/// 'defer_games': also make Main build the packed games on demand (only when the
/// result is going to be reorganised by split.rs).
pub fn patch_swf(version: u8, body: &[u8], pack: Option<&[u8]>, defer_games: bool) -> Result<(Vec<u8>, PatchStats), String> {
    let (header_len, tags) = parse_tags(body)?;
    let mut stats = PatchStats { renamed: 0, abc_tags: 0, fixes: Vec::new() };
    let mut max_id: u32 = 0;
    for t in &tags {
        if DEFINE_TAGS.contains(&t.code) && t.data.len() >= 2 {
            max_id = max_id.max(u16::from_le_bytes([t.data[0], t.data[1]]) as u32);
        }
    }
    let mut out: Vec<u8> = Vec::with_capacity(body.len() + pack.map_or(0, |p| p.len()) + SHIM_TAG.len() + 1024);
    out.extend_from_slice(b"FWS");
    out.push(version);
    out.extend_from_slice(&[0, 0, 0, 0]); // length, filled in below
    out.extend_from_slice(&body[..header_len]);
    let mut inserted = false;
    for t in &tags {
        if (t.code == TAG_DOABC || t.code == TAG_DOABC2) && !inserted {
            push_tag(&mut out, TAG_DOABC2, SHIM_TAG);
            if let Some(pack) = pack {
                let id = max_id + 1;
                if id > 0xffff {
                    return Err("no free character id for the data pack".into());
                }
                let mut bin = Vec::with_capacity(pack.len() + 6);
                bin.extend_from_slice(&(id as u16).to_le_bytes());
                bin.extend_from_slice(&[0, 0, 0, 0]);
                bin.extend_from_slice(pack);
                push_tag(&mut out, TAG_BINARYDATA, &bin);
                let mut sym = Vec::new();
                sym.extend_from_slice(&1u16.to_le_bytes());
                sym.extend_from_slice(&(id as u16).to_le_bytes());
                sym.extend_from_slice(b"rfix.Pack\0");
                push_tag(&mut out, TAG_SYMBOLCLASS, &sym);
            }
            inserted = true;
        }
        match t.code {
            TAG_DOABC2 => {
                stats.abc_tags += 1;
                let name_end = t.data[4..].iter().position(|&b| b == 0).ok_or("bad DoABC2 tag")? + 5;
                let mut abc = patch_abc(&t.data[name_end..], &mut stats)?;
                if &t.data[4..name_end - 1] == b"com/innersloth/henry/Main" {
                    let src = abc.clone().unwrap_or_else(|| t.data[name_end..].to_vec());
                    match crate::fixes::fix_double_title(&src) {
                        Ok((fixed, crate::fixes::FixResult::Applied)) => {
                            stats.fixes.push("fixed: title screen (Innersloth logo) shown twice".into());
                            abc = Some(fixed);
                        }
                        Ok((_, crate::fixes::FixResult::AlreadyFixed)) => {}
                        Ok((_, crate::fixes::FixResult::NotFound(why))) => stats.fixes.push(format!("skipped title-screen fix ({why})")),
                        Err(e) => stats.fixes.push(format!("skipped title-screen fix ({e})")),
                    }
                    let src = abc.clone().unwrap_or_else(|| t.data[name_end..].to_vec());
                    match crate::fixes::lazy_loading(&src) {
                        Ok((fixed, crate::fixes::FixResult::Applied)) => {
                            stats.fixes.push("fixed: games now load only when you play them (saves memory)".into());
                            abc = Some(fixed);
                        }
                        Ok((_, crate::fixes::FixResult::AlreadyFixed)) => {}
                        Ok((_, crate::fixes::FixResult::NotFound(why))) => stats.fixes.push(format!("skipped load-on-demand fix ({why})")),
                        Err(e) => stats.fixes.push(format!("skipped load-on-demand fix ({e})")),
                    }
                    if defer_games {
                        let src = abc.clone().unwrap_or_else(|| t.data[name_end..].to_vec());
                        let games: Vec<(&str, &str)> = crate::split::GAMES.iter().map(|(m, f, _)| (*m, *f)).collect();
                        let (fixed, n) = crate::fixes::defer_game_starts(&src, &games)?;
                        if n != games.len() {
                            return Err(format!("could only prepare {n} of {} games for on-demand loading", games.len()));
                        }
                        abc = Some(fixed);
                    }
                }
                match abc {
                    Some(abc) => {
                        let mut d = t.data[..name_end].to_vec();
                        d.extend_from_slice(&abc);
                        push_tag(&mut out, t.code, &d);
                    }
                    None => push_tag(&mut out, t.code, t.data),
                }
            }
            TAG_DOABC => {
                stats.abc_tags += 1;
                match patch_abc(t.data, &mut stats)? {
                    Some(abc) => push_tag(&mut out, t.code, &abc),
                    None => push_tag(&mut out, t.code, t.data),
                }
            }
            _ => push_tag(&mut out, t.code, t.data),
        }
    }
    if !inserted {
        return Err("no ActionScript 3 code found in this SWF".into());
    }
    let total = out.len() as u32;
    out[4..8].copy_from_slice(&total.to_le_bytes());
    Ok((out, stats))
}

/// Pack format read by rfix.Store (big-endian, like flash.utils.ByteArray):
/// "RFX1", u32 count, then per entry: u16 name length, name (UTF-8), u32 data length, data.
pub fn build_pack(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"RFX1");
    b.extend_from_slice(&(entries.len() as u32).to_be_bytes());
    for (name, data) in entries {
        b.extend_from_slice(&(name.len() as u16).to_be_bytes());
        b.extend_from_slice(name.as_bytes());
        b.extend_from_slice(&(data.len() as u32).to_be_bytes());
        b.extend_from_slice(data);
    }
    b
}
