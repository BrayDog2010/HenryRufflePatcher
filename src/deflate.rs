//! Minimal zlib/DEFLATE compressor (RFC 1950/1951), no dependencies: LZ77 with hash
//! chains + dynamic Huffman blocks. Used to write compressed ("CWS") SWF files like
//! the originals.

const WINDOW: usize = 32768;
const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 258;
const HASH_BITS: usize = 16;
const MAX_CHAIN: usize = 32;
const BLOCK_SYMBOLS: usize = 1 << 16;

const LEN_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEN_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

#[derive(Clone, Copy)]
enum Sym {
    Lit(u8),
    Match(u16, u16), // length, distance
}

struct BitWriter {
    out: Vec<u8>,
    buf: u64,
    n: u32,
}

impl BitWriter {
    fn put(&mut self, v: u32, bits: u32) {
        self.buf |= (v as u64) << self.n;
        self.n += bits;
        while self.n >= 8 {
            self.out.push(self.buf as u8);
            self.buf >>= 8;
            self.n -= 8;
        }
    }
    fn flush(&mut self) {
        if self.n > 0 {
            self.out.push(self.buf as u8);
        }
        self.buf = 0;
        self.n = 0;
    }
}

fn len_code(len: u16) -> usize {
    LEN_BASE.iter().rposition(|&b| b <= len).unwrap()
}
fn dist_code(d: u16) -> usize {
    DIST_BASE.iter().rposition(|&b| b <= d).unwrap()
}

/// Huffman code lengths (limited to max_bits) for the given frequencies.
fn code_lengths(freq: &[u32], max_bits: u8) -> Vec<u8> {
    let mut f: Vec<u64> = freq.iter().map(|&x| x as u64).collect();
    loop {
        let lens = huffman_lengths(&f);
        if lens.iter().all(|&l| l <= max_bits) {
            return lens;
        }
        for x in f.iter_mut() {
            if *x > 0 {
                *x = (*x + 1) / 2;
            }
        }
    }
}

fn huffman_lengths(freq: &[u64]) -> Vec<u8> {
    let n = freq.len();
    let mut lens = vec![0u8; n];
    let used: Vec<usize> = (0..n).filter(|&i| freq[i] > 0).collect();
    match used.len() {
        0 => return lens,
        1 => {
            lens[used[0]] = 1;
            return lens;
        }
        _ => {}
    }
    // nodes: (weight, parent)
    let mut weight: Vec<u64> = used.iter().map(|&i| freq[i]).collect();
    let mut parent: Vec<usize> = vec![usize::MAX; used.len()];
    let mut heap: std::collections::BinaryHeap<std::cmp::Reverse<(u64, usize)>> = (0..used.len()).map(|i| std::cmp::Reverse((weight[i], i))).collect();
    while heap.len() > 1 {
        let std::cmp::Reverse((wa, a)) = heap.pop().unwrap();
        let std::cmp::Reverse((wb, b)) = heap.pop().unwrap();
        let node = weight.len();
        weight.push(wa + wb);
        parent.push(usize::MAX);
        parent[a] = node;
        parent[b] = node;
        heap.push(std::cmp::Reverse((wa + wb, node)));
    }
    for (k, &sym) in used.iter().enumerate() {
        let mut d = 0u8;
        let mut x = k;
        while parent[x] != usize::MAX {
            x = parent[x];
            d = d.saturating_add(1);
        }
        lens[sym] = d;
    }
    lens
}

/// Canonical codes, bit-reversed for LSB-first output.
fn codes(lens: &[u8]) -> Vec<u32> {
    let mut count = [0u32; 16];
    for &l in lens {
        count[l as usize] += 1;
    }
    count[0] = 0;
    let mut next = [0u32; 16];
    let mut code = 0;
    for b in 1..16 {
        code = (code + count[b - 1]) << 1;
        next[b] = code;
    }
    lens.iter()
        .map(|&l| {
            if l == 0 {
                return 0;
            }
            let c = next[l as usize];
            next[l as usize] += 1;
            let mut r = 0;
            for i in 0..l {
                if c & (1 << i) != 0 {
                    r |= 1 << (l - 1 - i);
                }
            }
            r
        })
        .collect()
}

fn write_block(w: &mut BitWriter, syms: &[Sym], last: bool) {
    let mut lf = vec![0u32; 286];
    let mut df = vec![0u32; 30];
    for s in syms {
        match *s {
            Sym::Lit(b) => lf[b as usize] += 1,
            Sym::Match(l, d) => {
                lf[257 + len_code(l)] += 1;
                df[dist_code(d)] += 1;
            }
        }
    }
    lf[256] = 1;
    if df.iter().all(|&x| x == 0) {
        df[0] = 1;
    }
    let ll = code_lengths(&lf, 15);
    let dl = code_lengths(&df, 15);
    let hlit = (257..=286).rev().find(|&n| ll[n - 1] != 0).unwrap_or(257).max(257);
    let hdist = (1..=30).rev().find(|&n| dl[n - 1] != 0).unwrap_or(1).max(1);
    // run-length encode the code lengths
    let all: Vec<u8> = ll[..hlit].iter().chain(dl[..hdist].iter()).copied().collect();
    let mut rle: Vec<(u8, u8)> = Vec::new(); // (symbol, extra)
    let mut i = 0;
    while i < all.len() {
        let v = all[i];
        let mut run = 1;
        while i + run < all.len() && all[i + run] == v {
            run += 1;
        }
        let mut left = run;
        if v == 0 {
            while left >= 11 {
                let r = left.min(138);
                rle.push((18, (r - 11) as u8));
                left -= r;
            }
            if left >= 3 {
                rle.push((17, (left - 3) as u8));
                left = 0;
            }
        } else {
            rle.push((v, 0));
            left -= 1;
            while left >= 3 {
                let r = left.min(6);
                rle.push((16, (r - 3) as u8));
                left -= r;
            }
        }
        for _ in 0..left {
            rle.push((v, 0));
        }
        i += run;
    }
    let mut cf = vec![0u32; 19];
    for &(s, _) in &rle {
        cf[s as usize] += 1;
    }
    let cl = code_lengths(&cf, 7);
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let hclen = (4..=19).rev().find(|&n| cl[ORDER[n - 1]] != 0).unwrap_or(4);
    w.put(last as u32, 1);
    w.put(2, 2);
    w.put((hlit - 257) as u32, 5);
    w.put((hdist - 1) as u32, 5);
    w.put((hclen - 4) as u32, 4);
    for &o in ORDER.iter().take(hclen) {
        w.put(cl[o] as u32, 3);
    }
    let cc = codes(&cl);
    for &(s, e) in &rle {
        w.put(cc[s as usize], cl[s as usize] as u32);
        match s {
            16 => w.put(e as u32, 2),
            17 => w.put(e as u32, 3),
            18 => w.put(e as u32, 7),
            _ => {}
        }
    }
    let lc = codes(&ll);
    let dc = codes(&dl);
    for s in syms {
        match *s {
            Sym::Lit(b) => w.put(lc[b as usize], ll[b as usize] as u32),
            Sym::Match(l, d) => {
                let c = len_code(l);
                w.put(lc[257 + c], ll[257 + c] as u32);
                w.put((l - LEN_BASE[c]) as u32, LEN_EXTRA[c] as u32);
                let k = dist_code(d);
                w.put(dc[k], dl[k] as u32);
                w.put((d - DIST_BASE[k]) as u32, DIST_EXTRA[k] as u32);
            }
        }
    }
    w.put(lc[256], ll[256] as u32);
}

pub fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let mut w = BitWriter { out: Vec::with_capacity(data.len() / 2), buf: 0, n: 0 };
    w.out.extend_from_slice(&[0x78, 0x9c]);
    let mut head = vec![u32::MAX; 1 << HASH_BITS];
    let mut prev = vec![u32::MAX; WINDOW];
    let hash = |p: usize| -> usize {
        let v = (data[p] as u32) | (data[p + 1] as u32) << 8 | (data[p + 2] as u32) << 16;
        (v.wrapping_mul(0x9E37_79B1) >> (32 - HASH_BITS)) as usize
    };
    let mut syms: Vec<Sym> = Vec::with_capacity(BLOCK_SYMBOLS);
    let mut p = 0;
    let n = data.len();
    let insert = |p: usize, head: &mut Vec<u32>, prev: &mut Vec<u32>| {
        if p + MIN_MATCH <= n {
            let h = hash(p);
            prev[p % WINDOW] = head[h];
            head[h] = p as u32;
        }
    };
    while p < n {
        let mut best_len = 0;
        let mut best_dist = 0;
        if p + MIN_MATCH <= n {
            let h = hash(p);
            let mut cand = head[h];
            let mut chain = 0;
            let max = (n - p).min(MAX_MATCH);
            while cand != u32::MAX && chain < MAX_CHAIN {
                let c = cand as usize;
                if p - c > WINDOW - 1 || c >= p {
                    break;
                }
                if data[c + best_len.min(max - 1)] == data[p + best_len.min(max - 1)] {
                    let mut l = 0;
                    while l < max && data[c + l] == data[p + l] {
                        l += 1;
                    }
                    if l > best_len {
                        best_len = l;
                        best_dist = p - c;
                        if l == max {
                            break;
                        }
                    }
                }
                let nx = prev[c % WINDOW];
                if nx == u32::MAX || nx as usize >= c {
                    break;
                }
                cand = nx;
                chain += 1;
            }
        }
        if best_len >= MIN_MATCH {
            syms.push(Sym::Match(best_len as u16, best_dist as u16));
            for k in 0..best_len {
                insert(p + k, &mut head, &mut prev);
            }
            p += best_len;
        } else {
            syms.push(Sym::Lit(data[p]));
            insert(p, &mut head, &mut prev);
            p += 1;
        }
        if syms.len() >= BLOCK_SYMBOLS {
            write_block(&mut w, &syms, false);
            syms.clear();
        }
    }
    write_block(&mut w, &syms, true);
    w.flush();
    // Adler-32
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    w.out.extend_from_slice(&((b << 16) | a).to_be_bytes());
    w.out
}

#[cfg(test)]
mod tests {
    #[test]
    fn roundtrip() {
        let mut data = Vec::new();
        for i in 0..300_000u32 {
            data.push(((i * 7919) % 251) as u8);
            if i % 1000 < 400 {
                data.push(b'a');
            }
        }
        data.extend(std::iter::repeat(0u8).take(100_000));
        let z = super::zlib_compress(&data);
        let back = crate::inflate::zlib_decompress(&z, data.len()).unwrap();
        assert_eq!(back, data);
        assert!(z.len() < data.len());
    }
}

/// FWS (uncompressed SWF) -> CWS (zlib-compressed SWF), like Flash writes them.
pub fn compress_swf(fws: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(fws.len() / 2);
    out.extend_from_slice(b"CWS");
    out.extend_from_slice(&fws[3..8]);
    out.extend_from_slice(&zlib_compress(&fws[8..]));
    out
}

/// Appended after the compressed data of files the patcher writes (players stop
/// reading at the end of the zlib stream), so repair/undo can recognise them.
pub const CONVERTED_MARKER: &[u8; 16] = b"RFIX-CONVERTED\0\0";

pub fn compress_swf_marked(fws: &[u8]) -> Vec<u8> {
    let mut out = compress_swf(fws);
    out.extend_from_slice(CONVERTED_MARKER);
    out
}
