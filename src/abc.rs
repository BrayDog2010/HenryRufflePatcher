//! Just enough of the AVM2 (ActionScript 3) bytecode format to read names, find
//! methods, and append constants. Used by the patch rules in fixes.rs / split.rs.

use std::collections::HashMap;

pub struct R<'a> {
    pub d: &'a [u8],
    pub p: usize,
}

impl<'a> R<'a> {
    pub fn new(d: &'a [u8], p: usize) -> Self {
        R { d, p }
    }
    pub fn u8(&mut self) -> Result<u8, String> {
        let b = *self.d.get(self.p).ok_or("ABC ended early")?;
        self.p += 1;
        Ok(b)
    }
    pub fn u30(&mut self) -> Result<u32, String> {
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
    pub fn skip(&mut self, n: usize) -> Result<(), String> {
        if self.p + n > self.d.len() {
            return Err("ABC ended early".into());
        }
        self.p += n;
        Ok(())
    }
}

pub fn write_u30(out: &mut Vec<u8>, mut v: u32) {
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

#[derive(Clone)]
pub enum Mn {
    QName { kind: u8, ns: u32, name: u32 },
    Multi { name: u32, raw: Vec<u8> },
    Other(Vec<u8>),
}

/// An ABC block with its constant pool parsed (everything after it kept as bytes).
pub struct Abc {
    head: Vec<u8>,
    pub strings: Vec<Vec<u8>>, // [0] = "" placeholder
    pub ns: Vec<(u8, u32)>,    // [0] = placeholder
    nssets: Vec<u8>,
    pub mn: Vec<Mn>, // [0] = placeholder
    pub rest: Vec<u8>,
}

impl Abc {
    pub fn parse(abc: &[u8]) -> Result<Abc, String> {
        let mut r = R::new(abc, 4);
        for _ in 0..2 {
            let n = r.u30()?;
            for _ in 1..n.max(1) {
                r.u30()?;
            }
        }
        let n = r.u30()?;
        r.skip(8 * (n.max(1) as usize - 1))?;
        let head = abc[..r.p].to_vec();
        let n = r.u30()?;
        let mut strings = vec![Vec::new()];
        for _ in 1..n.max(1) {
            let l = r.u30()? as usize;
            strings.push(abc.get(r.p..r.p + l).ok_or("bad string")?.to_vec());
            r.skip(l)?;
        }
        let n = r.u30()?;
        let mut ns = vec![(0u8, 0u32)];
        for _ in 1..n.max(1) {
            let k = r.u8()?;
            ns.push((k, r.u30()?));
        }
        let s = r.p;
        let n = r.u30()?;
        for _ in 1..n.max(1) {
            let c = r.u30()?;
            for _ in 0..c {
                r.u30()?;
            }
        }
        let nssets = abc[s..r.p].to_vec();
        let n = r.u30()?;
        let mut mn = vec![Mn::Other(Vec::new())];
        for _ in 1..n.max(1) {
            let s = r.p;
            let k = r.u8()?;
            match k {
                0x07 | 0x0d => {
                    let a = r.u30()?;
                    let b = r.u30()?;
                    mn.push(Mn::QName { kind: k, ns: a, name: b });
                }
                0x09 | 0x0e => {
                    let name = r.u30()?;
                    r.u30()?;
                    mn.push(Mn::Multi { name, raw: abc[s..r.p].to_vec() });
                }
                0x0f | 0x10 | 0x1b | 0x1c => {
                    r.u30()?;
                    mn.push(Mn::Other(abc[s..r.p].to_vec()));
                }
                0x11 | 0x12 => mn.push(Mn::Other(abc[s..r.p].to_vec())),
                0x1d => {
                    r.u30()?;
                    let c = r.u30()?;
                    for _ in 0..c {
                        r.u30()?;
                    }
                    mn.push(Mn::Other(abc[s..r.p].to_vec()));
                }
                _ => return Err(format!("unknown multiname kind 0x{k:02x}")),
            }
        }
        Ok(Abc { head, strings, ns, nssets, mn, rest: abc[r.p..].to_vec() })
    }

    pub fn serialize(&self) -> Vec<u8> {
        let mut out = self.head.clone();
        write_u30(&mut out, self.strings.len() as u32);
        for s in &self.strings[1..] {
            write_u30(&mut out, s.len() as u32);
            out.extend_from_slice(s);
        }
        write_u30(&mut out, self.ns.len() as u32);
        for (k, n) in &self.ns[1..] {
            out.push(*k);
            write_u30(&mut out, *n);
        }
        out.extend_from_slice(&self.nssets);
        write_u30(&mut out, self.mn.len() as u32);
        for m in &self.mn[1..] {
            match m {
                Mn::QName { kind, ns, name } => {
                    out.push(*kind);
                    write_u30(&mut out, *ns);
                    write_u30(&mut out, *name);
                }
                Mn::Multi { raw, .. } | Mn::Other(raw) => out.extend_from_slice(raw),
            }
        }
        out.extend_from_slice(&self.rest);
        out
    }

    pub fn string(&self, i: u32) -> &[u8] {
        self.strings.get(i as usize).map(|v| v.as_slice()).unwrap_or(b"")
    }

    /// "pkg.Name" (or "Name") for QNames; bare name for multinames with namespace sets.
    pub fn full_name(&self, i: u32) -> Option<String> {
        match self.mn.get(i as usize)? {
            Mn::QName { ns, name, .. } => {
                let n = String::from_utf8_lossy(self.string(*name)).into_owned();
                let p = String::from_utf8_lossy(self.string(self.ns.get(*ns as usize).map_or(0, |x| x.1))).into_owned();
                Some(if p.is_empty() { n } else { format!("{p}.{n}") })
            }
            Mn::Multi { name, .. } => Some(String::from_utf8_lossy(self.string(*name)).into_owned()),
            Mn::Other(_) => None,
        }
    }

    pub fn simple_name(&self, i: u32) -> &[u8] {
        match self.mn.get(i as usize) {
            Some(Mn::QName { name, .. }) | Some(Mn::Multi { name, .. }) => self.string(*name),
            _ => b"",
        }
    }

    /// Every class-like name this ABC block mentions.
    pub fn all_names(&self) -> Vec<String> {
        (1..self.mn.len() as u32).filter_map(|i| self.full_name(i)).collect()
    }

    pub fn add_string(&mut self, s: &[u8]) -> u32 {
        if let Some(i) = self.strings.iter().skip(1).position(|x| x == s) {
            return i as u32 + 1;
        }
        self.strings.push(s.to_vec());
        self.strings.len() as u32 - 1
    }

    pub fn add_package_ns(&mut self, name: &[u8]) -> u32 {
        let si = self.add_string(name);
        if let Some(i) = self.ns.iter().skip(1).position(|&(k, n)| k == 0x16 && n == si) {
            return i as u32 + 1;
        }
        self.ns.push((0x16, si));
        self.ns.len() as u32 - 1
    }

    pub fn add_qname(&mut self, ns: u32, name: &[u8]) -> u32 {
        let ni = self.add_string(name);
        if let Some(i) = self.mn.iter().skip(1).position(|m| matches!(m, Mn::QName { kind: 0x07, ns: a, name: b } if *a == ns && *b == ni)) {
            return i as u32 + 1;
        }
        self.mn.push(Mn::QName { kind: 0x07, ns, name: ni });
        self.mn.len() as u32 - 1
    }
}

/// Where one method body sits inside 'rest'.
pub struct Body {
    pub method: u32,
    pub max_stack_at: usize,
    pub code_at: usize,
    pub code_len: usize,
}

pub struct Layout {
    pub bodies: Vec<Body>,
    /// (class simple name, trait simple name) -> method index, for instance methods
    pub instance_methods: HashMap<(Vec<u8>, Vec<u8>), u32>,
}

fn skip_traits(r: &mut R, abc: &Abc, class: Option<&[u8]>, out: &mut HashMap<(Vec<u8>, Vec<u8>), u32>) -> Result<(), String> {
    let n = r.u30()?;
    for _ in 0..n {
        let name = r.u30()?;
        let kind = r.u8()?;
        match kind & 0x0f {
            0 | 6 => {
                r.u30()?;
                r.u30()?;
                if r.u30()? != 0 {
                    r.u8()?;
                }
            }
            1..=5 => {
                r.u30()?;
                let idx = r.u30()?;
                if let (Some(c), 1) = (class, kind & 0x0f) {
                    out.insert((c.to_vec(), abc.simple_name(name).to_vec()), idx);
                }
            }
            _ => return Err("bad trait kind".into()),
        }
        if kind & 0x40 != 0 {
            let m = r.u30()?;
            for _ in 0..m {
                r.u30()?;
            }
        }
    }
    Ok(())
}

impl Abc {
    pub fn layout(&self) -> Result<Layout, String> {
        let d = &self.rest;
        let mut r = R::new(d, 0);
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
        let n = r.u30()?;
        for _ in 0..n {
            r.u30()?;
            let c = r.u30()?;
            for _ in 0..2 * c {
                r.u30()?;
            }
        }
        let classes = r.u30()?;
        let mut instance_methods = HashMap::new();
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
            let cname = self.simple_name(name).to_vec();
            skip_traits(&mut r, self, Some(&cname), &mut instance_methods)?;
        }
        let mut sink = HashMap::new();
        for _ in 0..classes {
            r.u30()?;
            skip_traits(&mut r, self, None, &mut sink)?;
        }
        let n = r.u30()?;
        for _ in 0..n {
            r.u30()?;
            skip_traits(&mut r, self, None, &mut sink)?;
        }
        let n = r.u30()?;
        let mut bodies = Vec::new();
        for _ in 0..n {
            let method = r.u30()?;
            let max_stack_at = r.p;
            r.u30()?;
            r.u30()?;
            r.u30()?;
            r.u30()?;
            let code_len = r.u30()? as usize;
            let code_at = r.p;
            r.skip(code_len)?;
            let ec = r.u30()?;
            for _ in 0..ec * 5 {
                r.u30()?;
            }
            skip_traits(&mut r, self, None, &mut sink)?;
            bodies.push(Body { method, max_stack_at, code_at, code_len });
        }
        Ok(Layout { bodies, instance_methods })
    }
}
