//! Minimal zlib/DEFLATE decoder (RFC 1950/1951), no dependencies.
#![allow(dead_code)]

pub fn zlib_decompress(data: &[u8], size_hint: usize) -> Result<Vec<u8>, String> {
    if data.len() < 2 {
        return Err("zlib stream too short".into());
    }
    let (cmf, flg) = (data[0], data[1]);
    if cmf & 0x0f != 8 || ((cmf as u16) << 8 | flg as u16) % 31 != 0 {
        return Err("not a zlib stream".into());
    }
    if flg & 0x20 != 0 {
        return Err("zlib preset dictionary not supported".into());
    }
    inflate(&data[2..], size_hint)
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u64,
    cnt: u32,
    padded: usize, // zero bytes fed after the end of input
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Bits { data, pos: 0, buf: 0, cnt: 0, padded: 0 }
    }
    #[inline]
    fn refill(&mut self) {
        while self.cnt <= 56 {
            let b = if self.pos < self.data.len() {
                self.data[self.pos]
            } else {
                self.padded += 1;
                0
            };
            self.pos += 1;
            self.buf |= (b as u64) << self.cnt;
            self.cnt += 8;
        }
    }
    #[inline]
    fn peek(&mut self, n: u32) -> u32 {
        if self.cnt < n {
            self.refill();
        }
        (self.buf & ((1u64 << n) - 1)) as u32
    }
    #[inline]
    fn consume(&mut self, n: u32) {
        self.buf >>= n;
        self.cnt -= n;
    }
    #[inline]
    fn bits(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let v = self.peek(n);
        self.consume(n);
        v
    }
    fn align_byte(&mut self) {
        let r = self.cnt % 8;
        self.consume(r);
    }
    /// True once more padding bits were consumed than were fed: the input ran out.
    fn overrun(&self) -> bool {
        (self.padded * 8) as i64 - self.cnt as i64 > 0
    }
}

/// Table-driven canonical Huffman decoder.
struct Huff {
    table: Vec<u32>, // (symbol << 4) | length ; 0 = invalid
    max: u32,
}

impl Huff {
    fn new(lengths: &[u8]) -> Result<Huff, String> {
        let max = *lengths.iter().max().unwrap_or(&0) as u32;
        if max == 0 {
            return Ok(Huff { table: vec![0; 2], max: 1 });
        }
        let mut count = [0u32; 16];
        for &l in lengths {
            count[l as usize] += 1;
        }
        count[0] = 0;
        let mut next = [0u32; 16];
        let mut code = 0u32;
        for len in 1..16 {
            code = (code + count[len - 1]) << 1;
            next[len] = code;
        }
        let size = 1usize << max;
        let mut table = vec![0u32; size];
        for (sym, &l) in lengths.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let l = l as u32;
            let c = next[l as usize];
            next[l as usize] += 1;
            if c >= (1 << l) {
                return Err("over-subscribed Huffman code".into());
            }
            let mut rev = 0u32;
            for i in 0..l {
                if c & (1 << i) != 0 {
                    rev |= 1 << (l - 1 - i);
                }
            }
            let step = 1usize << l;
            let mut idx = rev as usize;
            while idx < size {
                table[idx] = ((sym as u32) << 4) | l;
                idx += step;
            }
        }
        Ok(Huff { table, max })
    }
    #[inline]
    fn decode(&self, b: &mut Bits) -> Result<u32, String> {
        let e = self.table[b.peek(self.max) as usize];
        let l = e & 15;
        if l == 0 {
            return Err("invalid Huffman code".into());
        }
        b.consume(l);
        Ok(e >> 4)
    }
}

const LEN_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEN_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

pub fn inflate(data: &[u8], size_hint: usize) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::with_capacity(size_hint);
    let mut b = Bits::new(data);
    let fixed_lit = {
        let mut l = [0u8; 288];
        for (i, v) in l.iter_mut().enumerate() {
            *v = match i {
                0..=143 => 8,
                144..=255 => 9,
                256..=279 => 7,
                _ => 8,
            };
        }
        Huff::new(&l)?
    };
    let fixed_dist = Huff::new(&[5u8; 30])?;
    loop {
        let last = b.bits(1);
        match b.bits(2) {
            0 => {
                b.align_byte();
                let len = b.bits(16);
                let nlen = b.bits(16);
                if len != (!nlen & 0xffff) {
                    return Err("stored block length mismatch".into());
                }
                for _ in 0..len {
                    out.push(b.bits(8) as u8);
                }
            }
            1 => block(&mut b, &mut out, &fixed_lit, &fixed_dist)?,
            2 => {
                let hlit = b.bits(5) as usize + 257;
                let hdist = b.bits(5) as usize + 1;
                let hclen = b.bits(4) as usize + 4;
                const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
                let mut cl = [0u8; 19];
                for &o in ORDER.iter().take(hclen) {
                    cl[o] = b.bits(3) as u8;
                }
                let clh = Huff::new(&cl)?;
                let mut lens = vec![0u8; hlit + hdist];
                let mut i = 0;
                while i < hlit + hdist {
                    let sym = clh.decode(&mut b)?;
                    let (val, n) = match sym {
                        0..=15 => (sym as u8, 1),
                        16 => {
                            if i == 0 {
                                return Err("repeat with no previous length".into());
                            }
                            (lens[i - 1], 3 + b.bits(2) as usize)
                        }
                        17 => (0, 3 + b.bits(3) as usize),
                        18 => (0, 11 + b.bits(7) as usize),
                        _ => return Err("bad code length symbol".into()),
                    };
                    if i + n > lens.len() {
                        return Err("too many code lengths".into());
                    }
                    for _ in 0..n {
                        lens[i] = val;
                        i += 1;
                    }
                }
                let lit = Huff::new(&lens[..hlit])?;
                let dist = Huff::new(&lens[hlit..])?;
                block(&mut b, &mut out, &lit, &dist)?;
            }
            _ => return Err("invalid block type".into()),
        }
        if b.overrun() {
            return Err("compressed data is truncated".into());
        }
        if last == 1 {
            break;
        }
    }
    Ok(out)
}

fn block(b: &mut Bits, out: &mut Vec<u8>, lit: &Huff, dist: &Huff) -> Result<(), String> {
    loop {
        let sym = lit.decode(b)?;
        if sym < 256 {
            out.push(sym as u8);
            continue;
        }
        if sym == 256 {
            return Ok(());
        }
        let li = (sym - 257) as usize;
        if li >= 29 {
            return Err("bad length symbol".into());
        }
        let len = LEN_BASE[li] as usize + b.bits(LEN_EXTRA[li] as u32) as usize;
        let di = dist.decode(b)? as usize;
        if di >= 30 {
            return Err("bad distance symbol".into());
        }
        let d = DIST_BASE[di] as usize + b.bits(DIST_EXTRA[di] as u32) as usize;
        if d > out.len() {
            return Err("distance too far back".into());
        }
        let start = out.len() - d;
        if d >= len {
            out.extend_from_within(start..start + len);
        } else {
            for k in 0..len {
                let v = out[start + k];
                out.push(v);
            }
        }
        if b.overrun() {
            return Err("compressed data is truncated".into());
        }
    }
}
