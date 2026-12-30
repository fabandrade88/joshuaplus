//! One block of stereo audio as a FLAC frame (RFC 9639, section 9).

use super::BLOCK;

const BITS: u32 = 16;
/// Highest order of the linear prediction.
const MAX_ORDER: usize = 12;
/// Bits of a quantised prediction coefficient, with its sign.
const PRECISION: u32 = 14;
const MAX_SHIFT: i32 = 15;
const MAX_FIXED_ORDER: usize = 4;
/// The residual is split into at most 2^6 parts, each with its own Rice
/// parameter.
const MAX_PARTITION_ORDER: u32 = 6;
/// Largest Rice parameter with a 4-bit and with a 5-bit field; the next value
/// has another meaning.
const MAX_RICE_4: u32 = 14;
const MAX_RICE_5: u32 = 30;

/// Encodes block number `number`. Both channels have the same length, at
/// most [`BLOCK`], and hold 16-bit values.
pub(super) fn encode(number: u32, left: &[i32], right: &[i32]) -> Vec<u8> {
    let mid: Vec<i32> = left.iter().zip(right).map(|(l, r)| (l + r) >> 1).collect();
    let side: Vec<i32> = left.iter().zip(right).map(|(l, r)| l - r).collect();
    let [l, r, m, s] = [
        Subframe::best(left, BITS),
        Subframe::best(right, BITS),
        Subframe::best(&mid, BITS),
        Subframe::best(&side, BITS + 1),
    ];
    // Whichever pair describes both channels in the fewest bits.
    let pairs = [(0b0001, &l, &r), (0b1000, &l, &s), (0b1001, &s, &r), (0b1010, &m, &s)];
    let (mut channels, mut first, mut second) = pairs[0];
    for (code, a, b) in pairs {
        if a.bits + b.bits < first.bits + second.bits {
            (channels, first, second) = (code, a, b);
        }
    }

    let mut out = BitWriter::default();
    out.put(0b1111_1111_1111_1000, 16); // sync code, fixed block size
    let whole = left.len() == usize::from(BLOCK);
    out.put(if whole { 0b1100 } else { 0b0111 }, 4); // 4096, or written below
    out.put(0, 4); // sample rate: see the stream header
    out.put(channels, 4);
    out.put(0b100, 3); // 16 bits
    out.put(0, 1);
    out.number(number);
    if !whole {
        out.put(low_bits(left.len() as i64 - 1, 16), 16);
    }
    out.put(u32::from(crc8(&out.bytes)), 8);
    first.write(&mut out);
    second.write(&mut out);
    out.align();
    out.put(u32::from(crc16(&out.bytes)), 16);
    out.bytes
}

/// The coded form of one channel.
struct Subframe<'a> {
    samples: &'a [i32],
    /// Bits per sample.
    depth: u32,
    kind: Kind,
    /// Size, close to exact: what the choice between forms is based on.
    bits: u64,
}

enum Kind {
    /// All samples are the same.
    Constant,
    /// The samples as they are.
    Verbatim,
    /// One of the five predictors every decoder knows.
    Fixed { order: usize, residual: Residual },
    /// A predictor made for this block.
    Linear { predictor: Predictor, residual: Residual },
}

struct Predictor {
    /// The first one belongs to the most recent sample.
    coefficients: Vec<i32>,
    shift: u32,
}

impl<'a> Subframe<'a> {
    fn best(samples: &'a [i32], depth: u32) -> Self {
        if samples.windows(2).all(|w| w[0] == w[1]) {
            return Self { samples, depth, kind: Kind::Constant, bits: 8 + u64::from(depth) };
        }
        let raw = 8 + samples.len() as u64 * u64::from(depth);
        let mut best = Self { samples, depth, kind: Kind::Verbatim, bits: raw };

        let order = best_fixed_order(samples);
        if let Some(residual) = Residual::new(fixed_residual(samples, order), order) {
            let bits = 8 + order as u64 * u64::from(depth) + residual.bits;
            if bits < best.bits {
                best = Self { samples, depth, kind: Kind::Fixed { order, residual }, bits };
            }
        }
        if let Some(predictor) = Predictor::fit(samples, depth) {
            let order = predictor.coefficients.len();
            if let Some(residual) = predictor.residual(samples).and_then(|r| Residual::new(r, order)) {
                let bits = 8 + 9 + order as u64 * u64::from(depth + PRECISION) + residual.bits;
                if bits < best.bits {
                    best = Self { samples, depth, kind: Kind::Linear { predictor, residual }, bits };
                }
            }
        }
        best
    }

    fn write(&self, out: &mut BitWriter) {
        let sample = |out: &mut BitWriter, x: i32| out.put(low_bits(x.into(), self.depth), self.depth);
        // A zero, six bits for the kind, and "no bits were left out".
        match &self.kind {
            Kind::Constant => {
                out.put(0, 8);
                sample(out, self.samples[0]);
            }
            Kind::Verbatim => {
                out.put(0b000_0010, 8);
                self.samples.iter().for_each(|x| sample(out, *x));
            }
            Kind::Fixed { order, residual } => {
                out.put(low_bits((0b00_1000 + *order as i64) << 1, 8), 8);
                self.samples[..*order].iter().for_each(|x| sample(out, *x));
                residual.write(out);
            }
            Kind::Linear { predictor, residual } => {
                let order = predictor.coefficients.len();
                out.put(low_bits((0b10_0000 + order as i64 - 1) << 1, 8), 8);
                self.samples[..order].iter().for_each(|x| sample(out, *x));
                out.put(PRECISION - 1, 4);
                out.put(predictor.shift, 5);
                for c in &predictor.coefficients {
                    out.put(low_bits((*c).into(), PRECISION), PRECISION);
                }
                residual.write(out);
            }
        }
    }
}

/// The order whose differences are smallest.
fn best_fixed_order(samples: &[i32]) -> usize {
    let mut diffs: Vec<i64> = samples.iter().map(|x| i64::from(*x)).collect();
    let skip = MAX_FIXED_ORDER.min(samples.len() - 1);
    let mut best = (u64::MAX, 0);
    for order in 0..=skip {
        let sum: u64 = diffs[skip..].iter().map(|d| d.unsigned_abs()).sum();
        if sum < best.0 {
            best = (sum, order);
        }
        for i in (order + 1..diffs.len()).rev() {
            diffs[i] -= diffs[i - 1];
        }
    }
    best.1
}

/// Differences of the given order, without the first `order` samples.
fn fixed_residual(samples: &[i32], order: usize) -> Vec<i32> {
    // Four differences of 17-bit values need 21 bits.
    let mut diffs = samples.to_vec();
    for done in 0..order {
        for i in (done + 1..diffs.len()).rev() {
            diffs[i] -= diffs[i - 1];
        }
    }
    diffs.drain(..order);
    diffs
}

impl Predictor {
    /// Least-squares prediction (Levinson-Durbin on the windowed
    /// autocorrelation), quantised.
    fn fit(samples: &[i32], depth: u32) -> Option<Self> {
        let n = samples.len();
        if n <= 4 * MAX_ORDER {
            return None;
        }
        let half = (n as f64 - 1.0) / 2.0;
        let windowed: Vec<f64> = samples
            .iter()
            .enumerate()
            .map(|(i, x)| f64::from(*x) * (1.0 - ((i as f64 - half) / (half + 1.0)).powi(2)))
            .collect();
        let auto: Vec<f64> =
            (0..=MAX_ORDER).map(|lag| windowed[lag..].iter().zip(&windowed).map(|(a, b)| a * b).sum()).collect();
        if auto[0] <= 0.0 {
            return None;
        }

        let mut lpc = [0.0_f64; MAX_ORDER];
        let mut error = auto[0];
        let mut best: Option<(f64, Vec<f64>)> = None;
        for order in 1..=MAX_ORDER {
            let i = order - 1;
            let reflection = (auto[order] - (0..i).map(|j| lpc[j] * auto[i - j]).sum::<f64>()) / error;
            let previous = lpc;
            lpc[i] = reflection;
            for j in 0..i {
                lpc[j] = previous[j] - reflection * previous[i - 1 - j];
            }
            error *= 1.0 - reflection * reflection;
            if !error.is_finite() || error <= 0.0 {
                break;
            }
            // Expected size: the residual's spread, and what the order costs.
            let spread = (0.5 * (error / n as f64).log2()).max(0.0);
            let bits = spread * (n - order) as f64 + (order as u32 * (depth + PRECISION)) as f64;
            if best.as_ref().is_none_or(|(b, _)| bits < *b) {
                best = Some((bits, lpc[..order].to_vec()));
            }
        }
        Self::quantise(&best?.1)
    }

    fn quantise(lpc: &[f64]) -> Option<Self> {
        let largest = lpc.iter().fold(0.0_f64, |m, c| m.max(c.abs()));
        if largest <= 0.0 || !largest.is_finite() {
            return None;
        }
        let limit = f64::from((1_i32 << (PRECISION - 1)) - 1);
        #[allow(clippy::cast_possible_truncation)]
        let shift = ((limit / largest).log2().floor() as i32).min(MAX_SHIFT);
        let shift = u32::try_from(shift).ok()?;
        let scale = f64::from(1_u32 << shift);
        // What rounding takes from one coefficient goes to the next.
        let mut carry = 0.0;
        let coefficients = lpc
            .iter()
            .map(|c| {
                let exact = c * scale + carry;
                let rounded = exact.round().clamp(-limit, limit);
                carry = exact - rounded;
                #[allow(clippy::cast_possible_truncation)]
                let c = rounded as i32;
                c
            })
            .collect();
        Some(Self { coefficients, shift })
    }

    /// What the prediction misses, without the first samples. `None` if it
    /// misses by more than a decoder must accept.
    fn residual(&self, samples: &[i32]) -> Option<Vec<i32>> {
        let order = self.coefficients.len();
        samples
            .windows(order + 1)
            .map(|w| {
                let (past, now) = w.split_at(order);
                let sum: i64 =
                    self.coefficients.iter().zip(past.iter().rev()).map(|(c, x)| i64::from(*c) * i64::from(*x)).sum();
                i32::try_from(i64::from(now[0]) - (sum >> self.shift)).ok().filter(|r| r.unsigned_abs() < 1 << 30)
            })
            .collect()
    }
}

/// Rice-coded residual.
struct Residual {
    /// Zero and positive values become even numbers, negative ones odd.
    folded: Vec<u32>,
    /// Samples at the start of the block that are not in `folded`.
    order: usize,
    partition_order: u32,
    parameters: Vec<u32>,
    bits: u64,
}

impl Residual {
    fn new(residual: Vec<i32>, order: usize) -> Option<Self> {
        if residual.is_empty() {
            return None;
        }
        let folded: Vec<u32> = residual.into_iter().map(|r| low_bits(((r << 1) ^ (r >> 31)).into(), 32)).collect();
        let block = folded.len() + order;
        let mut highest = MAX_PARTITION_ORDER.min(block.trailing_zeros());
        while block >> highest <= order {
            highest -= 1; // the first part must have at least one value
        }
        let mut sums: Vec<(u64, u64)> =
            parts(&folded, order, highest).map(|p| (p.len() as u64, p.iter().map(|v| u64::from(*v)).sum())).collect();
        let mut best: Option<(u64, u32, Vec<u32>)> = None;
        for partition_order in (0..=highest).rev() {
            let choices: Vec<(u64, u32)> = sums.iter().map(|(n, sum)| rice_parameter(*n, *sum)).collect();
            let wide = choices.iter().any(|(_, k)| *k > MAX_RICE_4);
            let bits = 6 + choices.iter().map(|(b, _)| b + if wide { 5 } else { 4 }).sum::<u64>();
            if best.as_ref().is_none_or(|(b, ..)| bits < *b) {
                best = Some((bits, partition_order, choices.into_iter().map(|(_, k)| k).collect()));
            }
            sums = sums.chunks(2).map(|c| c.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))).collect();
        }
        let (bits, partition_order, parameters) = best?;
        Some(Self { folded, order, partition_order, parameters, bits })
    }

    fn write(&self, out: &mut BitWriter) {
        let wide = self.parameters.iter().any(|k| *k > MAX_RICE_4);
        out.put(u32::from(wide), 2);
        out.put(self.partition_order, 4);
        for (part, k) in parts(&self.folded, self.order, self.partition_order).zip(&self.parameters) {
            out.put(*k, if wide { 5 } else { 4 });
            for v in part {
                out.zeros(v >> k);
                out.put(1, 1);
                out.put(v & ((1 << k) - 1), *k);
            }
        }
    }
}

/// The parts of a residual. The first one is shorter by the samples that
/// started the prediction.
fn parts(folded: &[u32], order: usize, partition_order: u32) -> impl Iterator<Item = &[u32]> {
    let size = (folded.len() + order) >> partition_order;
    (0..1_usize << partition_order).map(move |i| &folded[(i * size).saturating_sub(order)..(i + 1) * size - order])
}

/// The Rice parameter for `n` values with this sum, and about how many bits
/// they take.
fn rice_parameter(n: u64, sum: u64) -> (u64, u32) {
    let bits = |k: u32| n * u64::from(k + 1) + (sum >> k);
    let mut k = 0;
    while k < MAX_RICE_5 && bits(k + 1) < bits(k) {
        k += 1;
    }
    (bits(k), k)
}

/// The lowest `bits` bits of a number, in two's complement.
fn low_bits(value: i64, bits: u32) -> u32 {
    // Truncation is the point.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let v = (value as u64 & ((1 << bits) - 1)) as u32;
    v
}

#[derive(Default)]
struct BitWriter {
    bytes: Vec<u8>,
    /// Bits that do not fill a byte yet, right-aligned.
    pending: u64,
    count: u32,
}

impl BitWriter {
    /// Appends the lowest `bits` bits (at most 32) of `value`, which has no
    /// others.
    fn put(&mut self, value: u32, bits: u32) {
        self.pending = (self.pending << bits) | u64::from(value);
        self.count += bits;
        while self.count >= 8 {
            self.count -= 8;
            #[allow(clippy::cast_possible_truncation)]
            self.bytes.push((self.pending >> self.count) as u8);
        }
        self.pending &= (1 << self.count) - 1;
    }

    fn zeros(&mut self, mut n: u32) {
        while n > 0 {
            let step = n.min(32);
            self.put(0, step);
            n -= step;
        }
    }

    fn align(&mut self) {
        self.zeros((8 - self.count) % 8);
    }

    /// The block number, in the scheme UTF-8 uses, extended to 31 bits.
    fn number(&mut self, n: u32) {
        if n < 0x80 {
            return self.put(n, 8);
        }
        // Bytes that carry six bits each, after the first one.
        let mut more = 1;
        while more < 5 && n >> (6 * more + 6 - more) != 0 {
            more += 1;
        }
        let marker = (0xFF00_u32 >> (more + 1)) & 0xFF;
        self.put(marker | (n >> (6 * more)), 8);
        for i in (0..more).rev() {
            self.put(0x80 | ((n >> (6 * i)) & 0x3F), 8);
        }
    }
}

fn crc8(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |crc, b| (0..8).fold(crc ^ b, |c, _| if c & 0x80 == 0 { c << 1 } else { (c << 1) ^ 0x07 }))
}

const CRC16: [u16; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = (i as u16) << 8;
        let mut bit = 0;
        while bit < 8 {
            c = if c & 0x8000 == 0 { c << 1 } else { (c << 1) ^ 0x8005 };
            bit += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

fn crc16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0, |crc, b| (crc << 8) ^ CRC16[usize::from((crc >> 8) as u8 ^ b)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_match_the_published_ones() {
        // CRC-8/SMBUS and CRC-16/UMTS, over "123456789".
        assert_eq!(crc8(b"123456789"), 0xF4);
        assert_eq!(crc16(b"123456789"), 0xFEE8);
    }

    #[test]
    fn block_numbers_grow_like_utf8() {
        for n in [0, 0x7F, 0x80, 0x7FF, 0x800, 0xFFFF, 0x1_0000, 0x10_FFFF] {
            let mut w = BitWriter::default();
            w.number(n);
            if let Some(c) = char::from_u32(n) {
                assert_eq!(w.bytes, c.to_string().as_bytes(), "{n:#x}");
            }
        }
        let mut w = BitWriter::default();
        w.number(0x7FFF_FFFF);
        assert_eq!(w.bytes, [0xFD, 0xBF, 0xBF, 0xBF, 0xBF, 0xBF]);
    }

    #[test]
    fn bits_are_packed_from_the_left() {
        let mut w = BitWriter::default();
        w.put(0b101, 3);
        w.zeros(40);
        w.put(1, 1);
        w.align();
        assert_eq!(w.bytes, [0b1010_0000, 0, 0, 0, 0, 0b0001_0000]);
        assert_eq!(low_bits(-1, 5), 0b11111);
    }
}
