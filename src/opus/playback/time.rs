//! Conversion between container time and samples, in integers only. One sample
//! at 48 kHz lasts 62500/3 ns.

use super::super::SAMPLE_RATE;

const NS_PER_3_SAMPLES: i128 = 3 * 1_000_000_000 / SAMPLE_RATE as i128;

/// The nearest sample. Halves round up.
pub fn samples_from_ns(ns: i64) -> i64 {
    let n = 2 * 3 * i128::from(ns) + NS_PER_3_SAMPLES;
    // Smaller than `ns`, so it fits.
    n.div_euclid(2 * NS_PER_3_SAMPLES) as i64
}

/// The nearest nanosecond, or `None` beyond 292 years.
pub fn ns_from_samples(samples: i64) -> Option<i64> {
    let n = 2 * NS_PER_3_SAMPLES * i128::from(samples) + 3;
    i64::try_from(n.div_euclid(6)).ok()
}

/// Length of a container tick in samples, rounded up.
pub(super) fn ticks_ceil(ns: u64) -> i64 {
    // At most 9e14.
    (3 * i128::from(ns) + NS_PER_3_SAMPLES - 1).div_euclid(NS_PER_3_SAMPLES) as i64
}

/// Timestamp of a block in nanoseconds: RFC 9559 section 11.2 without the
/// `CodecDelay`, which `OpusTrack` handles. `None` if it does not fit.
/// `TrackTimestampScale` is deprecated and must be 1.
pub fn block_timestamp_ns(cluster: u64, block: i16, timestamp_scale_ns: u64) -> Option<i64> {
    let ticks = i128::from(cluster) + i128::from(block);
    // Below 2^64 * 2^64, which could pass 2^127.
    i64::try_from(ticks.checked_mul(i128::from(timestamp_scale_ns))?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions_are_exact_inverses() {
        let ends = [-400_000_000_000_000, -5, 0, 5, 400_000_000_000_000];
        for s in ends.into_iter().flat_map(|e| e - 2000..e + 2000) {
            let ns = ns_from_samples(s).unwrap();
            assert_eq!(samples_from_ns(ns), s);
            // A third of a nanosecond is the largest rounding error.
            let error = 3 * i128::from(ns) - 62_500 * i128::from(s);
            assert!(error.abs() <= 1, "{s}: {error}");
        }
        assert_eq!(samples_from_ns(1_000_000_000), 48_000);
        assert_eq!(samples_from_ns(-6_500_000), -312);
        // Exactly between two samples: 31250/3 ns is no integer, 31250 ns is.
        assert_eq!((samples_from_ns(31_250), samples_from_ns(31_249)), (2, 1));
        assert_eq!(samples_from_ns(-31_250), -1);
    }

    #[test]
    fn extreme_times_do_not_overflow() {
        for ns in [i64::MIN, i64::MAX] {
            let back = ns_from_samples(samples_from_ns(ns));
            assert!(back.is_none_or(|b| b.abs_diff(ns) < 10_418));
        }
        assert_eq!(ns_from_samples(i64::MAX), None);
        assert_eq!(ns_from_samples(i64::MIN), None);
        assert_eq!(ticks_ceil(u64::MAX), 885_443_715_538_059);
        assert_eq!(
            [1, 20_833, 20_834, 1_000_000].map(ticks_ceil),
            [1, 1, 2, 48]
        );
    }

    #[test]
    fn block_timestamps() {
        assert_eq!(block_timestamp_ns(100, -20, 1_000_000), Some(80_000_000));
        assert_eq!(block_timestamp_ns(0, -20, 1_000_000), Some(-20_000_000));
        assert_eq!(block_timestamp_ns(u64::MAX, 0, 1), None);
        assert_eq!(block_timestamp_ns(u64::MAX, i16::MAX, u64::MAX), None);
        assert_eq!(block_timestamp_ns(i64::MAX as u64, 0, 1), Some(i64::MAX));
    }
}
