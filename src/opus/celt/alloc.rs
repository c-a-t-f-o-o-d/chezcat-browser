//! Bit allocation (section 4.3.3 and sections 3 and 4 of the CELT
//! specification). All amounts are in 1/8 bit unless noted.

use super::super::{Icdf, OpusError, RangeDecoder};
use super::energy::Priority;
use super::pvq::log2_frac;
use super::tables::{BAND_EDGES, CAPS, CAP_WIDTHS, STATIC_ALLOCATION};
use super::{FrameConfig, BANDS};

const TRIM: [u8; 11] = [126, 124, 119, 109, 87, 41, 19, 9, 4, 2, 0];
/// Columns of the static table.
const QUALITIES: usize = 11;

/// Bins of a band at 2.5 ms.
pub fn width(band: usize) -> u32 {
    u32::from(BAND_EDGES[band + 1] - BAND_EDGES[band])
}

/// Largest useful allocation of each coded band.
pub fn caps(config: &FrameConfig) -> [i32; BANDS] {
    let row = &CAPS[2 * config.size.lm() as usize + config.channels - 1];
    let mut out = [0; BANDS];
    for band in config.coded_bands() {
        let column = CAP_WIDTHS.iter().position(|&w| u32::from(w) == width(band));
        out[band] = column.map_or(0, |c| i32::from(row[c]));
    }
    out
}

/// Band boosts and their total. `frame` is the size of the frame in 1/8 bit.
pub fn decode_boosts(
    dec: &mut RangeDecoder<'_>,
    config: &FrameConfig,
    frame: u32,
    caps: &[i32; BANDS],
) -> Result<([i32; BANDS], u32), OpusError> {
    let mut boosts = [0; BANDS];
    let mut left = frame;
    let mut first_cost = 6;
    for band in config.coded_bands() {
        let bins = (config.channels as u32 * width(band)) << config.size.lm();
        let quantum = (8 * bins).min(bins.max(48));
        let mut cost = first_cost;
        while dec.tell_frac() + 8 * cost < left && boosts[band] < caps[band] {
            if !dec.bit_logp(cost)? {
                break;
            }
            boosts[band] += quantum as i32;
            left = left.saturating_sub(quantum);
            cost = 1;
        }
        if boosts[band] > 0 && first_cost > 2 {
            first_cost -= 1;
        }
    }
    Ok((boosts, frame - left))
}

/// Allocation trim, 0 to 10, or the default 5 if there is no room to code it.
/// `total` and `boost` are in 1/8 bit.
pub fn decode_trim(dec: &mut RangeDecoder<'_>, total: u32, boost: u32) -> u8 {
    let remaining = total.saturating_sub(boost).saturating_sub(dec.tell_frac());
    match Icdf::new(&TRIM, 7) {
        Some(table) if remaining >= 48 => dec.icdf(table) as u8,
        _ => 5,
    }
}

/// Static allocation for a table column, in 1/8 bit, before trim and boosts.
pub fn static_allocation(config: &FrameConfig, quality: usize) -> Result<[u32; BANDS], OpusError> {
    if quality > 10 {
        return Err(OpusError::CoderParameter);
    }
    let mut out = [0; BANDS];
    let coded = out.iter_mut().zip(&STATIC_ALLOCATION).enumerate();
    for (band, (slot, row)) in coded.take(config.end).skip(config.start) {
        // `bins` already includes the frame size factor.
        let bins = config.bins(band).unwrap_or(0) as u32;
        *slot = (config.channels as u32 * bins * u32::from(row[quality])) >> 2;
    }
    Ok(out)
}

/// Smallest shape allocation worth coding per band, in 1/8 bit.
pub fn minimum_thresholds(config: &FrameConfig) -> [u32; BANDS] {
    let mut out = [0; BANDS];
    for (band, slot) in out
        .iter_mut()
        .enumerate()
        .take(config.end)
        .skip(config.start)
    {
        let bins = config.bins(band).unwrap_or(0) as u32;
        *slot = (24 * bins / 16).max(8 * config.channels as u32);
    }
    out
}

/// How the bits of a frame are spent.
#[derive(Debug, Clone, PartialEq)]
pub struct Allocation {
    /// For the shape of each band, all channels together.
    pub shape: [i32; BANDS],
    /// Raw bits of fine energy per channel, in whole bits.
    pub fine: [u8; BANDS],
    pub priority: [Priority; BANDS],
    /// Left over for the shapes to share.
    pub balance: i32,
    /// One past the last band that has shape bits.
    pub coded_end: usize,
    /// First band with intensity stereo.
    pub intensity: usize,
    pub dual_stereo: bool,
}

struct Allocator<'a> {
    config: &'a FrameConfig,
    boosts: &'a [i32; BANDS],
    caps: &'a [i32; BANDS],
    thresholds: [i32; BANDS],
    tilt: [i32; BANDS],
    /// Smallest nonzero amount: one bit per channel.
    floor: i32,
}

impl Allocator<'_> {
    /// Amounts for a column of the static table. The last one is the caps.
    fn column(&self, quality: usize) -> [i32; BANDS] {
        let mut out = match static_allocation(self.config, quality) {
            Ok(row) => row.map(|x| x as i32),
            Err(_) => *self.caps,
        };
        for band in self.config.coded_bands() {
            let x = &mut out[band];
            if *x > 0 {
                *x = (*x + self.tilt[band]).max(0);
            }
            if quality > 0 {
                *x += self.boosts[band];
            }
        }
        out
    }

    /// Drops or limits amounts that are too small or too large. Returns the sum.
    fn trim(&self, amounts: &mut [i32; BANDS]) -> i32 {
        let mut full = false;
        let mut sum = 0;
        for band in self.config.coded_bands().rev() {
            let x = &mut amounts[band];
            full |= *x >= self.thresholds[band];
            if !full {
                *x = if *x >= self.floor { self.floor } else { 0 };
            }
            *x = (*x).min(self.caps[band]);
            sum += *x;
        }
        sum
    }

    /// The largest mix of adjacent columns that costs at most `total`, with
    /// its cost.
    fn search(&self, total: i32) -> ([i32; BANDS], i32) {
        let (mut low, mut high) = (0, QUALITIES);
        while high - low > 1 {
            let middle = (low + high) / 2;
            if self.trim(&mut self.column(middle)) <= total {
                low = middle;
            } else {
                high = middle;
            }
        }
        let (a, b) = (self.column(low), self.column(low + 1));
        let mix = |k: i32| {
            let mut out: [i32; BANDS] =
                std::array::from_fn(|i| a[i] + ((k * (b[i] - a[i]).max(0)) >> 6));
            let sum = self.trim(&mut out);
            (out, sum)
        };
        let (mut low, mut high) = (0, 64);
        while high - low > 1 {
            let middle = (low + high) / 2;
            if mix(middle).1 <= total {
                low = middle;
            } else {
                high = middle;
            }
        }
        mix(low)
    }
}

/// Splits `left` evenly over the 2.5 ms bins of the bands from `start` to `end`
/// and returns the part of one band. The earliest bins take the remainder.
fn share(left: i32, start: usize, end: usize, band: usize) -> i32 {
    let edge = |b: usize| i32::from(BAND_EDGES[b]);
    let bins = edge(end) - edge(start);
    let bin = left / bins;
    let rest = left - bin * bins - (edge(band) - edge(start));
    let width = width(band) as i32;
    bin * width + rest.clamp(0, width)
}

/// Reads the skip and stereo decisions and divides `total` between the bands.
pub fn allocate(
    dec: &mut RangeDecoder<'_>,
    config: &FrameConfig,
    boosts: &[i32; BANDS],
    trim: u8,
    mut total: i32,
) -> Result<Allocation, OpusError> {
    let caps = &caps(config);
    let channels = config.channels as i32;
    let floor = 8 * channels;
    let lm = config.size.lm() as i32;
    let (start, end) = (config.start, config.end);
    let bins = |band: usize| (width(band) << lm) as i32;
    let stereo_cost = |end: usize| log2_frac((end - start + 1) as u32);

    let mut reserve = |amount: i32| {
        let ok = total >= amount;
        total -= if ok { amount } else { 0 };
        if ok {
            amount
        } else {
            0
        }
    };
    let skip_reserve = reserve(8);
    let mut intensity_reserve = 0;
    let mut dual_reserve = 0;
    if channels == 2 {
        intensity_reserve = reserve(stereo_cost(end));
        if intensity_reserve > 0 {
            dual_reserve = reserve(8);
        }
    }

    let mut tilt = [0; BANDS];
    for band in config.coded_bands() {
        let slope = i32::from(trim) - 5 - lm;
        tilt[band] = (channels * bins(band) * slope * (end - 1 - band) as i32) >> 3;
        if bins(band) == 1 {
            tilt[band] -= floor;
        }
    }
    let allocator = Allocator {
        config,
        boosts,
        caps,
        thresholds: minimum_thresholds(config).map(|x| x as i32),
        tilt,
        floor,
    };
    let (mut amounts, mut used) = allocator.search(total);

    // Give up the highest bands, except below a boosted one.
    let protected = config
        .coded_bands()
        .rev()
        .find(|&b| boosts[b] > 0)
        .unwrap_or(start);
    let mut coded_end = end;
    loop {
        let band = coded_end - 1;
        if band <= protected {
            total += skip_reserve;
            break;
        }
        let mut amount = amounts[band] + share(total - used, start, coded_end, band);
        if amount >= allocator.thresholds[band].max(floor + 8) {
            if dec.bit_logp(1)? {
                break;
            }
            used += 8;
            amount -= 8;
        }
        used -= amounts[band] + intensity_reserve;
        amounts[band] = if amount >= floor { floor } else { 0 };
        coded_end = band;
        if intensity_reserve > 0 {
            intensity_reserve = stereo_cost(coded_end);
        }
        used += amounts[band] + intensity_reserve;
    }

    let mut intensity = 0;
    if intensity_reserve > 0 {
        intensity = start + dec.uint((coded_end - start + 1) as u32)? as usize;
    }
    if intensity <= start {
        total += dual_reserve;
        dual_reserve = 0;
    }
    let dual_stereo = dual_reserve > 0 && dec.bit_logp(1)?;
    let left = total - used;
    let coded = amounts.iter_mut().enumerate().take(coded_end);
    for (band, amount) in coded.skip(start) {
        *amount += share(left, start, coded_end, band);
    }

    let mut out = Allocation {
        shape: [0; BANDS],
        fine: [0; BANDS],
        priority: [Priority::First; BANDS],
        balance: 0,
        coded_end,
        intensity,
        dual_stereo,
    };
    for band in start..coded_end {
        let n = bins(band);
        let wanted = amounts[band] + out.balance;
        let cap = if n == 1 { floor } else { caps[band] };
        let bits = wanted.min(cap);
        let mut excess = wanted - bits;
        let mut fine = 0;
        let mut second = true;
        if n > 1 {
            let joint = channels == 2 && n > 2 && !dual_stereo && band < intensity;
            let freedom = channels * n + i32::from(joint);
            let g = freedom * (log2_frac(width(band)) + 8 * lm);
            let mut offset = (g >> 1) - 21 * freedom;
            if n == 2 {
                offset += 2 * freedom;
            }
            if bits + offset < 16 * freedom {
                offset += g >> 2;
            } else if bits + offset < 24 * freedom {
                offset += g >> 3;
            }
            fine = (bits + offset + 4 * freedom)
                .div_euclid(8 * freedom)
                .min(bits / floor)
                .clamp(0, 8);
            second = 8 * freedom * fine >= bits + offset;
        }
        out.shape[band] = bits - floor * fine;
        if excess > 0 {
            let extra = (excess / floor).min(8 - fine);
            fine += extra;
            second = floor * extra >= excess - out.balance;
            excess -= floor * extra;
        }
        out.balance = excess;
        out.fine[band] = fine as u8;
        out.priority[band] = Priority::from_second(second);
    }
    for (band, amount) in amounts.iter().enumerate().take(end).skip(coded_end) {
        out.fine[band] = (amount / floor) as u8;
        out.priority[band] = Priority::from_second(out.fine[band] < 1);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::super::Toc;
    use super::super::test_encoder::Encoder;
    use super::*;

    #[test]
    fn trim_symbols_and_gate() {
        let cumulative = [0, 2, 4, 9, 19, 41, 87, 109, 119, 124, 126, 128];
        for s in 0..11 {
            let mut e = Encoder::new();
            e.encode(cumulative[s], cumulative[s + 1], 128);
            let data = e.finish(8);
            assert_eq!(decode_trim(&mut RangeDecoder::new(&data), 64, 0), s as u8);
        }
        let mut dec = RangeDecoder::new(&[0; 8]);
        assert_eq!(decode_trim(&mut dec, 64, 20), 5);
        assert_eq!(dec.tell(), 1);
    }

    #[test]
    fn vectors_and_thresholds() {
        let c = FrameConfig::from_toc(Toc((31 << 3) | 4)).unwrap();
        let a = static_allocation(&c, 1).unwrap();
        // 2 channels, 8 and 144 bins.
        assert_eq!((a[0], a[19]), (360, 0));
        assert_eq!(static_allocation(&c, 10).unwrap()[19], 2 * 144 * 129 / 4);
        assert!(static_allocation(&c, 11).is_err());
        let t = minimum_thresholds(&c);
        assert_eq!((t[0], t[20]), (16, 264));
    }

    #[test]
    fn trim_uses_exact_six_bit_boundary() {
        let mut dec = RangeDecoder::new(&[0; 8]);
        let prior = dec.tell_frac();
        let boost = 12;
        for total in [0, prior + boost + 47] {
            assert_eq!(decode_trim(&mut dec, total, boost), 5);
            assert_eq!(dec.tell_frac(), prior);
        }
        assert_eq!(decode_trim(&mut dec, prior + boost + 48, boost), 0);
        assert!(dec.tell_frac() > prior);
    }

    #[test]
    fn boosts_cost_less_each_time() {
        for toc in [31 << 3, 30 << 3 | 4, 28 << 3 | 4] {
            let c = FrameConfig::from_toc(Toc(toc)).unwrap();
            let mut counts = [0; BANDS];
            counts[..8].copy_from_slice(&[2, 0, 1, 1, 3, 1, 1, 0]);
            let mut e = Encoder::new();
            let mut first = 6;
            for n in counts {
                let mut cost = first;
                for _ in 0..n {
                    e.encode((1 << cost) - 1, 1 << cost, 1 << cost);
                    cost = 1;
                }
                e.encode(0, (1 << cost) - 1, 1 << cost);
                if n > 0 && first > 2 {
                    first -= 1;
                }
            }
            let data = e.finish(200);
            let wide = [100_000; BANDS];
            let mut dec = RangeDecoder::new(&data);
            let (boosts, total) = decode_boosts(&mut dec, &c, 1600 * 8, &wide).unwrap();
            for (b, n) in counts.iter().enumerate() {
                let bins = (c.channels * c.bins(b).unwrap()) as i32;
                assert_eq!(boosts[b], n * (8 * bins).min(bins.max(48)));
            }
            assert_eq!(total as i32, boosts.iter().sum::<i32>());

            // No symbols where the caps are zero or the frame is full.
            let mut dec = RangeDecoder::new(&data);
            let before = dec.tell_frac();
            let none = Ok(([0; BANDS], 0));
            assert_eq!(decode_boosts(&mut dec, &c, 1600 * 8, &[0; BANDS]), none);
            assert_eq!(decode_boosts(&mut dec, &c, before + 48, &wide), none);
            assert_eq!(dec.tell_frac(), before);
        }
    }

    #[test]
    fn specified_allocations() {
        let config = FrameConfig {
            size: super::super::FrameSize::Ms10,
            channels: 2,
            start: 17,
            end: 21,
        };
        type Case = (
            &'static [u32],
            u32,
            i32,
            usize,
            [i32; 4],
            [u8; 4],
            [bool; 4],
        );
        // Skip symbols, stereo symbol, boost, end, shapes, fine bits, priority.
        let cases: [Case; 2] = [
            (
                &[1],
                3,
                0,
                20,
                [241, 202, 190, 0],
                [2, 2, 2, 1],
                [true, true, false, false],
            ),
            (
                &[0, 1],
                1,
                48,
                19,
                [352, 292, 0, 0],
                [2, 2, 1, 1],
                [true, false, false, false],
            ),
        ];
        for (skips, stereo, boost, end, shape, fine, second) in cases {
            let mut e = Encoder::new();
            for &s in skips {
                e.encode(s, s + 1, 2);
            }
            e.uint(stereo, (end - 17 + 1) as u32);
            e.encode(0, 1, 2);
            let data = e.finish(100);
            let mut boosts = [0; BANDS];
            boosts[17] = boost;
            let mut dec = RangeDecoder::new(&data);
            let a = allocate(&mut dec, &config, &boosts, 5, 777).unwrap();
            assert_eq!((a.coded_end, a.dual_stereo, a.balance), (end, false, 0));
            assert_eq!(a.intensity, 17 + stereo as usize);
            assert_eq!(a.shape[17..], shape);
            assert_eq!(a.fine[17..], fine);
            assert_eq!(a.priority[17..], second.map(Priority::from_second));
        }
    }

    #[test]
    fn allocations_never_exceed_the_total() {
        use super::super::test_oracle::Random;
        let mut random = Random::new(9);
        for _ in 0..4000 {
            let toc = (12 + random.below(20) as u8) << 3 | (random.below(2) as u8) << 2;
            let config = FrameConfig::from_toc(Toc(toc)).unwrap();
            let scale = 4 + random.below(10);
            let total = random.below(1 << scale) as i32;
            let mut boosts = [0; BANDS];
            for b in config.coded_bands() {
                boosts[b] = 48 * (random.below(12) as i32 - 9).max(0);
            }
            let data: Vec<u8> = (0..64).map(|_| random.below(256) as u8).collect();
            let trim = random.below(11) as u8;
            let mut dec = RangeDecoder::new(&data);
            let before = dec.tell_frac() as i32;
            let a = allocate(&mut dec, &config, &boosts, trim, total).unwrap();
            let side = dec.tell_frac() as i32 - before;
            let fine: i32 = a.fine.iter().map(|&f| i32::from(f)).sum();
            let spent = a.shape.iter().sum::<i32>() + 8 * config.channels as i32 * fine;
            assert!(a.shape.iter().all(|&x| x >= 0), "{a:?}");
            assert!(a.fine.iter().all(|&f| f <= 8));
            assert!(
                spent + a.balance + side <= total + 1,
                "{spent} {side} {total}"
            );
        }
    }
}
