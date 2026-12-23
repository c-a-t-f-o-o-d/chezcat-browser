//! Per-band time-frequency choices (RFC 6716 sections 4.3.1 and 4.3.4.5).

use super::super::{OpusError, RangeDecoder};
use super::{FrameConfig, BANDS};

// Tables 60 through 63, indexed by transient, selector, LM, choice.
const TF: [[[[i8; 2]; 4]; 2]; 2] = [
    [
        [[0, -1], [0, -1], [0, -2], [0, -2]],
        [[0, -1], [0, -2], [0, -3], [0, -3]],
    ],
    [
        [[0, -1], [1, 0], [2, 0], [3, 0]],
        [[0, -1], [1, -1], [1, -1], [1, -1]],
    ],
];

/// Reads the selector and the adjustment of every coded band. `total` is the
/// size of the frame in bits.
pub fn decode_tf(
    dec: &mut RangeDecoder<'_>,
    config: &FrameConfig,
    transient: bool,
    total: u32,
) -> Result<(bool, [i8; BANDS]), OpusError> {
    let lm = config.size.lm() as usize;
    let mut cost = if transient { 2 } else { 4 };
    let reserved = lm > 0 && dec.tell() + cost < total;
    let limit = total - u32::from(reserved);
    let mut changes = [false; BANDS];
    let (mut state, mut any) = (false, false);
    for band in config.coded_bands() {
        if dec.tell() + cost <= limit {
            changes[band] = dec.bit_logp(cost)?;
            state ^= changes[band];
            any |= state;
        }
        cost = if transient { 4 } else { 5 };
    }
    let choices = TF[usize::from(transient)].map(|t| t[lm][usize::from(any)]);
    let select = reserved && choices[0] != choices[1] && dec.bit_logp(1)?;
    let options = tf_options(config, transient, &changes);
    Ok((select, options[usize::from(select)]))
}

/// Resolve the relative flags for both values of `tf_select`.
///
/// The first flag is the initial choice and each subsequent true flag
/// switches choices. Only coded bands contribute. If both results are equal,
/// the selector cannot affect this frame. This helper consumes no bits.
/// The caller still has to handle the available bit budget.
pub fn tf_options(
    config: &FrameConfig,
    transient: bool,
    changes: &[bool; BANDS],
) -> [[i8; BANDS]; 2] {
    let table = &TF[usize::from(transient)];
    let lm = config.size.lm() as usize;
    let mut out = [[0; BANDS]; 2];
    let mut choice = 0;
    for band in config.coded_bands() {
        choice ^= usize::from(changes[band]);
        out[0][band] = table[0][lm][choice];
        out[1][band] = table[1][lm][choice];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::super::Toc;
    use super::*;

    #[test]
    fn all_frame_sizes_and_selectors() {
        let mut flags = [false; BANDS];
        flags[1] = true;
        flags[3] = true;
        for lm in 0..=3u8 {
            let config = FrameConfig::from_toc(Toc((28 + lm) << 3)).unwrap();
            for transient in [false, true] {
                let options = tf_options(&config, transient, &flags);
                for (select, bands) in options.iter().enumerate() {
                    let (a, b) = match (lm, transient, select) {
                        (0, _, _) => (0, -1),
                        (_, true, 0) => (lm as i8, 0),
                        (_, true, _) => (1, -1),
                        (_, false, _) => (0, -1 - i8::from(lm >= 2) - select as i8),
                    };
                    assert_eq!(&bands[..4], &[a, b, b, a]);
                    assert!(bands[4..].iter().all(|&x| x == a));
                }
            }
        }
    }

    #[test]
    fn selector_depends_only_on_coded_bands() {
        let c = FrameConfig::from_toc(Toc(12 << 3)).unwrap();
        let mut flags = [false; BANDS];
        flags[16] = true;
        flags[19] = true;
        assert_eq!(tf_options(&c, false, &flags), [[0; BANDS]; 2]);
        flags[17] = true;
        let [a, b] = tf_options(&c, false, &flags);
        assert_eq!(&a[16..20], &[0, -2, -2, 0]);
        assert_eq!(&b[16..20], &[0, -3, -3, 0]);
    }
}
