//! Excitation (section 4.2.7.8).

use super::super::RangeDecoder;
use super::tables::*;
use super::Signal;

const BLOCK: usize = 16;

/// Table 53, by signal type and offset type.
const OFFSET_Q23: [[i32; 2]; 3] = [[25, 60], [25, 60], [8, 25]];

/// Returns `samples` values. A partial last block is parsed in full.
pub fn decode(
    dec: &mut RangeDecoder<'_>,
    signal: Signal,
    high_offset: bool,
    seed: u32,
    samples: usize,
) -> Vec<i32> {
    let blocks = samples.div_ceil(BLOCK);
    let level = dec.icdf(RATE_LEVEL[usize::from(signal == Signal::Voiced)]);
    // Pulses and extra low bits of each block.
    let mut counts = Vec::with_capacity(blocks);
    for _ in 0..blocks {
        let mut bits = 0;
        let mut pulses = dec.icdf(PULSE_COUNT[level]);
        while pulses == 17 {
            bits += 1;
            // Level 10 cannot produce 17, which bounds this loop.
            pulses = dec.icdf(PULSE_COUNT[if bits < 10 { 9 } else { 10 }]);
        }
        counts.push((pulses, bits));
    }

    let mut raw = vec![[0i32; BLOCK]; blocks];
    for (block, &(pulses, _)) in raw.iter_mut().zip(&counts) {
        split(dec, block, pulses);
    }
    for (block, &(_, bits)) in raw.iter_mut().zip(&counts) {
        for x in block {
            for _ in 0..bits {
                *x = 2 * *x + dec.icdf(LSB) as i32;
            }
        }
    }
    let signs = &SIGN[(signal as usize * 2 + usize::from(high_offset)) * 7..][..7];
    for (block, &(pulses, _)) in raw.iter_mut().zip(&counts) {
        for x in block.iter_mut().filter(|x| **x != 0) {
            if dec.icdf(signs[pulses.min(6)]) == 0 {
                *x = -*x;
            }
        }
    }
    let mut raw = raw.into_flattened();
    raw.truncate(samples);
    dither(
        &mut raw,
        OFFSET_Q23[signal as usize][usize::from(high_offset)],
        seed,
    );
    raw
}

/// Distributes `pulses` over a partition by halves (section 4.2.7.8.3).
fn split(dec: &mut RangeDecoder<'_>, part: &mut [i32], pulses: usize) {
    if pulses == 0 {
        return;
    }
    let table = match part.len() {
        16 => &SPLIT_16,
        8 => &SPLIT_8,
        4 => &SPLIT_4,
        2 => &SPLIT_2,
        _ => {
            part[0] = pulses as i32;
            return;
        }
    };
    let left = dec.icdf(table[pulses - 1]);
    let (a, b) = part.split_at_mut(part.len() / 2);
    split(dec, a, left);
    split(dec, b, pulses - left);
}

/// Raw values to Q23 excitation (section 4.2.7.8.6).
fn dither(raw: &mut [i32], offset: i32, mut seed: u32) {
    for x in raw {
        let value = (*x << 8) - x.signum() * 20 + offset;
        seed = seed.wrapping_mul(196_314_165).wrapping_add(907_633_515);
        let flip = seed >> 31 != 0;
        seed = seed.wrapping_add(*x as u32);
        *x = if flip { -value } else { value };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dither_follows_the_printed_recurrence() {
        // Worked by hand from the formulas for seed 1:
        // seed 1103947680 keeps the sign, then 1 is added to the seed.
        let mut x = [1, 0];
        dither(&mut x, 25, 1);
        assert_eq!(x[0], 256 - 20 + 25);
        let next = 1_103_947_681u32
            .wrapping_mul(196_314_165)
            .wrapping_add(907_633_515);
        assert_eq!(x[1], if next >> 31 == 1 { -25 } else { 25 });
    }

    #[test]
    fn splits_conserve_pulses() {
        let data: Vec<u8> = (0..200u32).map(|i| (i * 167 + 13) as u8).collect();
        let mut dec = RangeDecoder::new(&data);
        for pulses in (0..=16).cycle().take(60) {
            let mut block = [0; 16];
            split(&mut dec, &mut block, pulses);
            assert!(block.iter().all(|&x| x >= 0));
            assert_eq!(block.iter().sum::<i32>(), pulses as i32);
        }
    }
}
