//! QR Code encoder (ISO/IEC 18004), byte mode only, versions 1–40.
//! Written from the standard's algorithm; the structure (tables indexed by
//! level and version, the penalty rules) follows common practice such as
//! Project Nayuki's reference description of the format.

/// Error correction level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Level {
    Low,
    Medium,
    Quartile,
    High,
}

impl Level {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_uppercase().as_str() {
            "L" => Some(Self::Low),
            "M" => Some(Self::Medium),
            "Q" => Some(Self::Quartile),
            "H" => Some(Self::High),
            _ => None,
        }
    }

    fn index(self) -> usize {
        self as usize
    }

    /// The two bits written in the format information.
    fn format_bits(self) -> u32 {
        match self {
            Self::Low => 1,
            Self::Medium => 0,
            Self::Quartile => 3,
            Self::High => 2,
        }
    }
}

/// Error correction codewords per block, by level then version (index 0 unused).
const ECC_PER_BLOCK: [[u8; 41]; 4] = [
    [
        0, 7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28,
        30, 30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        0, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28,
        28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28,
    ],
    [
        0, 13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30,
        30, 30, 30, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        0, 17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
];

/// Error correction blocks, by level then version (index 0 unused).
const BLOCKS: [[u8; 41]; 4] = [
    [
        0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13,
        14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25,
    ],
    [
        0, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21,
        23, 25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49,
    ],
    [
        0, 1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27, 29,
        34, 34, 35, 38, 40, 43, 45, 48, 51, 53, 56, 59, 62, 65, 68,
    ],
    [
        0, 1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32,
        35, 37, 40, 42, 45, 48, 51, 54, 57, 60, 63, 66, 70, 74, 77, 81,
    ],
];

/// A QR symbol: `size`×`size` modules, `true` = dark.
pub(crate) struct Qr {
    pub size: usize,
    modules: Vec<bool>,
    function: Vec<bool>,
}

impl Qr {
    pub(crate) fn dark(&self, x: usize, y: usize) -> bool {
        self.modules[y * self.size + x]
    }

    /// The smallest symbol holding `data` at `level`, or `None` if it is too
    /// long for version 40.
    pub(crate) fn encode(data: &[u8], level: Level) -> Option<Self> {
        let version = (1..=40).find(|&v| {
            let count_bits = if v < 10 { 8 } else { 16 };
            let needed = 4 + count_bits + data.len() * 8;
            data.len() < (1 << count_bits) && needed <= data_codewords(v, level) * 8
        })?;
        let codewords = add_ecc(&data_bits(data, version, level), version, level);
        let mut qr = Self::blank(version);
        qr.draw_function_patterns(version, level);
        qr.draw_codewords(&codewords);
        let mask = (0..8)
            .min_by_key(|&mask| {
                qr.apply_mask(mask);
                qr.draw_format(level, mask);
                let penalty = qr.penalty();
                qr.apply_mask(mask); // XOR undoes it
                penalty
            })
            .unwrap_or(0);
        qr.apply_mask(mask);
        qr.draw_format(level, mask);
        Some(qr)
    }

    fn blank(version: usize) -> Self {
        let size = version * 4 + 17;
        Self {
            size,
            modules: vec![false; size * size],
            function: vec![false; size * size],
        }
    }

    fn set_function(&mut self, x: usize, y: usize, dark: bool) {
        let i = y * self.size + x;
        self.modules[i] = dark;
        self.function[i] = true;
    }

    fn draw_function_patterns(&mut self, version: usize, level: Level) {
        let size = self.size;
        for i in 0..size {
            self.set_function(6, i, i % 2 == 0);
            self.set_function(i, 6, i % 2 == 0);
        }
        for (x, y) in [(3, 3), (size - 4, 3), (3, size - 4)] {
            self.draw_finder(x, y);
        }
        let positions = alignment_positions(version);
        let last = positions.len().saturating_sub(1);
        for (i, &x) in positions.iter().enumerate() {
            for (j, &y) in positions.iter().enumerate() {
                let corner = (i == 0 && j == 0) || (i == 0 && j == last) || (i == last && j == 0);
                if !corner {
                    self.draw_alignment(x, y);
                }
            }
        }
        self.draw_format(level, 0); // reserves the area; redrawn with the mask
        self.draw_version(version);
    }

    fn draw_finder(&mut self, cx: usize, cy: usize) {
        for dy in -4i32..=4 {
            for dx in -4i32..=4 {
                let distance = dx.abs().max(dy.abs());
                let (Some(x), Some(y)) = (offset(cx, dx), offset(cy, dy)) else {
                    continue;
                };
                if x < self.size && y < self.size {
                    self.set_function(x, y, distance != 2 && distance != 4);
                }
            }
        }
    }

    fn draw_alignment(&mut self, cx: usize, cy: usize) {
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                if let (Some(x), Some(y)) = (offset(cx, dx), offset(cy, dy)) {
                    self.set_function(x, y, dx.abs().max(dy.abs()) != 1);
                }
            }
        }
    }

    fn draw_format(&mut self, level: Level, mask: u32) {
        let bits = format_bits(level, mask);
        let bit = |i: u32| (bits >> i) & 1 == 1;
        let size = self.size;
        for i in 0..=5 {
            self.set_function(8, i as usize, bit(i));
        }
        self.set_function(8, 7, bit(6));
        self.set_function(8, 8, bit(7));
        self.set_function(7, 8, bit(8));
        for i in 9..15 {
            self.set_function(14 - i as usize, 8, bit(i));
        }
        for i in 0..8 {
            self.set_function(size - 1 - i as usize, 8, bit(i));
        }
        for i in 8..15 {
            self.set_function(8, size - 15 + i as usize, bit(i));
        }
        self.set_function(8, size - 8, true); // the dark module
    }

    fn draw_version(&mut self, version: usize) {
        if version < 7 {
            return;
        }
        let bits = version_bits(version);
        for i in 0..18 {
            let dark = (bits >> i) & 1 == 1;
            let a = self.size - 11 + i % 3;
            let b = i / 3;
            self.set_function(a, b, dark);
            self.set_function(b, a, dark);
        }
    }

    /// Places the codewords in the zigzag order, skipping function modules.
    fn draw_codewords(&mut self, codewords: &[u8]) {
        let size = self.size;
        let total_bits = codewords.len() * 8;
        let mut i = 0;
        let mut right = size - 1;
        loop {
            if right == 6 {
                right = 5;
            }
            for vert in 0..size {
                for j in 0..2 {
                    let x = right - j;
                    let upward = (right + 1) & 2 == 0;
                    let y = if upward { size - 1 - vert } else { vert };
                    let index = y * size + x;
                    if !self.function[index] && i < total_bits {
                        self.modules[index] = (codewords[i >> 3] >> (7 - (i & 7))) & 1 == 1;
                        i += 1;
                    }
                }
            }
            if right < 2 {
                break;
            }
            right -= 2;
        }
    }

    fn apply_mask(&mut self, mask: u32) {
        let size = self.size;
        for y in 0..size {
            for x in 0..size {
                let flip = match mask {
                    0 => (x + y) % 2 == 0,
                    1 => y % 2 == 0,
                    2 => x % 3 == 0,
                    3 => (x + y) % 3 == 0,
                    4 => (x / 3 + y / 2) % 2 == 0,
                    5 => (x * y) % 2 + (x * y) % 3 == 0,
                    6 => ((x * y) % 2 + (x * y) % 3) % 2 == 0,
                    _ => ((x + y) % 2 + (x * y) % 3) % 2 == 0,
                };
                let index = y * size + x;
                if flip && !self.function[index] {
                    self.modules[index] = !self.modules[index];
                }
            }
        }
    }

    /// The standard's four penalty rules (runs, 2×2 blocks, finder-like
    /// patterns, dark/light balance); the lowest score picks the mask.
    fn penalty(&self) -> usize {
        let size = self.size;
        let mut score = 0;
        let line = |i: usize, horizontal: bool| -> Vec<bool> {
            (0..size)
                .map(|j| {
                    if horizontal {
                        self.dark(j, i)
                    } else {
                        self.dark(i, j)
                    }
                })
                .collect()
        };
        for i in 0..size {
            for horizontal in [true, false] {
                score += line_penalty(&line(i, horizontal));
            }
        }
        for y in 0..size - 1 {
            for x in 0..size - 1 {
                let d = self.dark(x, y);
                if d == self.dark(x + 1, y)
                    && d == self.dark(x, y + 1)
                    && d == self.dark(x + 1, y + 1)
                {
                    score += 3;
                }
            }
        }
        let dark = self.modules.iter().filter(|&&d| d).count();
        let total = size * size;
        let k = (dark * 20)
            .abs_diff(total * 10)
            .div_ceil(total)
            .saturating_sub(1);
        score + k * 10
    }
}

/// Rules 1 and 3 on one row or column: runs of 5 or more modules of one
/// colour, and finder-like runs in the ratio 1:1:3:1:1 with 4 light units
/// before or after them (the quiet zone counts as light).
fn line_penalty(cells: &[bool]) -> usize {
    let size = cells.len();
    let mut score = 0;
    let mut color = false;
    let mut run = 0;
    // Run lengths, most recent first.
    let mut history = [0usize; 7];
    let add = |run: usize, history: &mut [usize; 7]| {
        let run = if history[0] == 0 { run + size } else { run };
        history.copy_within(0..6, 1);
        history[0] = run;
    };
    for &dark in cells {
        if dark == color {
            run += 1;
            if run == 5 {
                score += 3;
            } else if run > 5 {
                score += 1;
            }
        } else {
            add(run, &mut history);
            if !color {
                score += finder_like(&history) * 40;
            }
            color = dark;
            run = 1;
        }
    }
    if color {
        add(run, &mut history);
        run = 0;
    }
    add(run + size, &mut history);
    score + finder_like(&history) * 40
}

fn finder_like(history: &[usize; 7]) -> usize {
    let n = history[1];
    let core =
        n > 0 && history[2] == n && history[3] == n * 3 && history[4] == n && history[5] == n;
    usize::from(core && history[0] >= n * 4 && history[6] >= n)
        + usize::from(core && history[6] >= n * 4 && history[0] >= n)
}

fn offset(base: usize, delta: i32) -> Option<usize> {
    let value = i64::try_from(base).ok()? + i64::from(delta);
    usize::try_from(value).ok()
}

/// Centres of the alignment patterns on each axis.
fn alignment_positions(version: usize) -> Vec<usize> {
    if version == 1 {
        return Vec::new();
    }
    let count = version / 7 + 2;
    let step = if version == 32 {
        26
    } else {
        (version * 4 + count * 2 + 1) / (count * 2 - 2) * 2
    };
    let size = version * 4 + 17;
    let mut positions: Vec<usize> = (0..count - 1).map(|i| size - 7 - i * step).collect();
    positions.push(6);
    positions.reverse();
    positions
}

/// Format information: level and mask with their BCH code, masked.
fn format_bits(level: Level, mask: u32) -> u32 {
    let data = (level.format_bits() << 3) | mask;
    let mut rem = data;
    for _ in 0..10 {
        rem = (rem << 1) ^ ((rem >> 9) * 0x537);
    }
    ((data << 10) | rem) ^ 0x5412
}

/// Version information (versions 7 and up) with its BCH code.
fn version_bits(version: usize) -> usize {
    let mut rem = version;
    for _ in 0..12 {
        rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
    }
    (version << 12) | rem
}

/// Modules left for data and error correction once function patterns are drawn.
fn raw_data_modules(version: usize) -> usize {
    let mut result = (16 * version + 128) * version + 64;
    if version >= 2 {
        let count = version / 7 + 2;
        result -= (25 * count - 10) * count - 55;
        if version >= 7 {
            result -= 36;
        }
    }
    result
}

fn data_codewords(version: usize, level: Level) -> usize {
    raw_data_modules(version) / 8
        - usize::from(ECC_PER_BLOCK[level.index()][version])
            * usize::from(BLOCKS[level.index()][version])
}

/// Mode, count, data, terminator and padding, as codewords.
fn data_bits(data: &[u8], version: usize, level: Level) -> Vec<u8> {
    let capacity = data_codewords(version, level) * 8;
    let mut bits: Vec<bool> = Vec::with_capacity(capacity);
    let mut push = |value: usize, count: usize| {
        for i in (0..count).rev() {
            bits.push((value >> i) & 1 == 1);
        }
    };
    push(0b0100, 4);
    push(data.len(), if version < 10 { 8 } else { 16 });
    for &byte in data {
        push(usize::from(byte), 8);
    }
    let terminator = (capacity - bits.len()).min(4);
    bits.extend(std::iter::repeat_n(false, terminator));
    bits.extend(std::iter::repeat_n(false, (8 - bits.len() % 8) % 8));
    let mut bytes: Vec<u8> = bits
        .chunks(8)
        .map(|c| c.iter().fold(0u8, |acc, &b| (acc << 1) | u8::from(b)))
        .collect();
    for pad in [0xEC, 0x11].iter().cycle() {
        if bytes.len() * 8 >= capacity {
            break;
        }
        bytes.push(*pad);
    }
    bytes
}

/// Splits into blocks, adds Reed–Solomon codewords and interleaves.
fn add_ecc(data: &[u8], version: usize, level: Level) -> Vec<u8> {
    let blocks = usize::from(BLOCKS[level.index()][version]);
    let ecc_len = usize::from(ECC_PER_BLOCK[level.index()][version]);
    let raw = raw_data_modules(version) / 8;
    let short_blocks = blocks - raw % blocks;
    let short_len = raw / blocks;
    let divisor = rs_divisor(ecc_len);
    let mut split: Vec<(Vec<u8>, Vec<u8>)> = Vec::with_capacity(blocks);
    let mut at = 0;
    for i in 0..blocks {
        let len = short_len - ecc_len + usize::from(i >= short_blocks);
        let block = data[at..at + len].to_vec();
        at += len;
        let ecc = rs_remainder(&block, &divisor);
        split.push((block, ecc));
    }
    let mut out = Vec::with_capacity(raw);
    for i in 0..=short_len - ecc_len {
        for (block, _) in &split {
            if let Some(&b) = block.get(i) {
                out.push(b);
            }
        }
    }
    for i in 0..ecc_len {
        for (_, ecc) in &split {
            out.push(ecc[i]);
        }
    }
    out
}

fn gf_multiply(x: u8, y: u8) -> u8 {
    let mut z: u16 = 0;
    for i in (0..8).rev() {
        z = (z << 1) ^ ((z >> 7) * 0x11D);
        z ^= u16::from((y >> i) & 1) * u16::from(x);
    }
    u8::try_from(z & 0xFF).unwrap_or(0)
}

fn rs_divisor(degree: usize) -> Vec<u8> {
    let mut result = vec![0u8; degree];
    result[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            result[j] = gf_multiply(result[j], root);
            if j + 1 < degree {
                result[j] ^= result[j + 1];
            }
        }
        root = gf_multiply(root, 0x02);
    }
    result
}

fn rs_remainder(data: &[u8], divisor: &[u8]) -> Vec<u8> {
    let mut result = vec![0u8; divisor.len()];
    for &b in data {
        let factor = b ^ result.remove(0);
        result.push(0);
        for (r, &d) in result.iter_mut().zip(divisor) {
            *r ^= gf_multiply(d, factor);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finder_like_runs_are_counted_at_any_scale_and_at_the_edges() {
        let line = |pattern: &str| -> Vec<bool> { pattern.chars().map(|c| c == '1').collect() };
        // 1:1:3:1:1 at the start (the quiet zone before it counts as light,
        // so it counts on both sides: 2 × 40), plus 4 for the run of 6 light.
        assert_eq!(line_penalty(&line("1011101000000")), 84);
        // The same at twice the scale, with 8 light modules after it.
        assert!(line_penalty(&line("1100111111001100000000")) >= 80);
        assert_eq!(line_penalty(&line("1010101010")), 0);
    }

    #[test]
    fn reed_solomon_matches_the_hello_world_example() {
        // Version 1-M "HELLO WORLD" (alphanumeric), the widely published example.
        let data = [
            32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17,
        ];
        assert_eq!(
            rs_remainder(&data, &rs_divisor(10)),
            [196, 35, 39, 119, 235, 215, 231, 226, 93, 23]
        );
    }

    #[test]
    fn format_and_version_information_match_the_standard_tables() {
        assert_eq!(format_bits(Level::Low, 0), 0b111011111000100);
        assert_eq!(format_bits(Level::Medium, 0), 0b101010000010010);
        assert_eq!(format_bits(Level::Low, 4), 0b110011000101111);
        assert_eq!(version_bits(7), 0b000111110010010100);
    }

    #[test]
    fn capacities_match_the_standard() {
        // Byte-mode capacity of version 1 at L/M/Q/H, and 40-L.
        assert_eq!(data_codewords(1, Level::Low), 19);
        assert_eq!(data_codewords(1, Level::High), 9);
        assert_eq!(data_codewords(40, Level::Low), 2956);
        assert!(Qr::encode(&[b'a'; 2953], Level::Low).is_some());
        assert!(Qr::encode(&[b'a'; 2954], Level::Low).is_none());
        assert_eq!(alignment_positions(7), [6, 22, 38]);
        assert_eq!(alignment_positions(32), [6, 34, 60, 86, 112, 138]);
    }

    #[test]
    fn symbols_have_finders_timing_and_the_dark_module() {
        let qr = Qr::encode(b"https://example.com/order/12345", Level::Medium).unwrap();
        assert_eq!(qr.size, 29); // version 3: 31 bytes do not fit version 2-M's 26
        let s = qr.size;
        for (x, y) in [(0, 0), (s - 7, 0), (0, s - 7)] {
            assert!(qr.dark(x, y) && qr.dark(x + 6, y + 6) && !qr.dark(x + 1, y + 1));
            assert!(qr.dark(x + 3, y + 3));
        }
        assert!((8..s - 8).all(|i| qr.dark(i, 6) == (i % 2 == 0)));
        assert!(qr.dark(8, s - 8));
    }
}
