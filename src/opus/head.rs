//! Identification header: RFC 7845 section 5.1 and RFC 8486 sections 3 and 5.
//! The same bytes form the Matroska/WebM `CodecPrivate` of an `A_OPUS` track.

use super::OpusError;

const MAGIC: &[u8; 8] = b"OpusHead";
const FIXED_LEN: usize = 19;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelMapping {
    /// Families 0, 1, 2 and 255. `table[i]` is the decoded channel for output channel `i`; 255 is silence.
    Table(Vec<u8>),
    /// Family 3: Q15 matrix, column-major, `channels` rows and
    /// `streams + coupled` columns.
    Demixing(Vec<i16>),
    /// Any other family. Nothing after the family byte may be used, and the
    /// packets must not be decoded (RFC 8486 section 5.2).
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpusHead {
    pub version: u8,
    pub channels: u8,
    /// Samples at 48 kHz to discard from the start of the decoded stream.
    pub pre_skip: u16,
    /// Rate of the original input, informational only. Zero means unspecified.
    pub input_sample_rate: u32,
    /// Gain to apply after decoding, in dB as Q7.8.
    pub output_gain_q8: i16,
    pub mapping_family: u8,
    /// Zero for an unknown family, as is the next field.
    pub streams: u8,
    pub coupled_streams: u8,
    pub mapping: ChannelMapping,
}

impl OpusHead {
    /// Parses a complete identification header.
    ///
    /// Versions 0 to 15 are accepted. Bytes after the known fields are rejected
    /// for versions 0 and 1 and ignored for later minor versions. An unknown
    /// mapping family is no error here, so that the first 19 bytes remain
    /// available, but `StreamDecoder` refuses it.
    pub fn parse(data: &[u8]) -> Result<Self, OpusError> {
        let magic = data.get(..8).ok_or(OpusError::Truncated)?;
        if magic != MAGIC {
            return Err(OpusError::BadMagic);
        }
        let version = *data.get(8).ok_or(OpusError::Truncated)?;
        if version > 15 {
            return Err(OpusError::UnsupportedVersion(version));
        }
        let fixed = data.get(..FIXED_LEN).ok_or(OpusError::Truncated)?;
        let channels = fixed[9];
        let family = fixed[18];
        check_channels(family, channels)?;

        let mut end = FIXED_LEN;
        let (streams, coupled_streams, mapping) = match family {
            0 => (
                1,
                channels - 1,
                ChannelMapping::Table((0..channels).collect()),
            ),
            1..=3 | 255 => {
                let counts = data.get(19..21).ok_or(OpusError::Truncated)?;
                let (streams, coupled) = (counts[0], counts[1]);
                let decoded = check_streams(streams, coupled)?;
                let entries = usize::from(channels);
                let mapping = if family == 3 {
                    end = 21 + 2 * entries * decoded;
                    let bytes = data.get(21..end).ok_or(OpusError::Truncated)?;
                    let weights = bytes.as_chunks().0.iter();
                    ChannelMapping::Demixing(weights.map(|&w| i16::from_le_bytes(w)).collect())
                } else {
                    end = 21 + entries;
                    let table = data.get(21..end).ok_or(OpusError::Truncated)?;
                    ChannelMapping::Table(table.to_vec())
                };
                (streams, coupled, mapping)
            }
            _ => {
                end = data.len();
                (0, 0, ChannelMapping::Unknown)
            }
        };
        let head = Self {
            version,
            channels,
            pre_skip: u16::from_le_bytes([fixed[10], fixed[11]]),
            input_sample_rate: u32::from_le_bytes([fixed[12], fixed[13], fixed[14], fixed[15]]),
            output_gain_q8: i16::from_le_bytes([fixed[16], fixed[17]]),
            mapping_family: family,
            streams,
            coupled_streams,
            mapping,
        };
        match head.validate() {
            Ok(()) | Err(OpusError::MappingFamily(_)) => {}
            Err(e) => return Err(e),
        }
        if version <= 1 && data.len() != end {
            return Err(OpusError::TrailingData);
        }

        Ok(head)
    }

    /// Checks every rule that decoding relies on. The fields are public, so a
    /// header need not come from `parse`.
    pub fn validate(&self) -> Result<(), OpusError> {
        if self.version > 15 {
            return Err(OpusError::UnsupportedVersion(self.version));
        }
        check_channels(self.mapping_family, self.channels)?;
        if !matches!(self.mapping_family, 0..=3 | 255) {
            return Err(OpusError::MappingFamily(self.mapping_family));
        }
        let decoded = check_streams(self.streams, self.coupled_streams)?;
        let channels = usize::from(self.channels);
        match (&self.mapping, self.mapping_family) {
            (ChannelMapping::Demixing(matrix), 3) if matrix.len() == channels * decoded => Ok(()),
            (ChannelMapping::Table(table), 0..=2 | 255) if table.len() == channels => {
                for (channel, &index) in (0..self.channels).zip(table) {
                    if index != 255 && usize::from(index) >= decoded {
                        return Err(OpusError::MappingIndex { channel, index });
                    }
                }
                // Family 0 has one stream and no choice of order.
                let only = self.streams == 1 && table.iter().copied().eq(0..decoded as u8);
                if self.mapping_family == 0 && !only {
                    return Err(OpusError::MappingShape);
                }
                Ok(())
            }
            _ => Err(OpusError::MappingShape),
        }
    }

    /// Pre-skip in nanoseconds, rounded to nearest, for comparison with the
    /// Matroska `CodecDelay` element.
    pub fn codec_delay_ns(&self) -> u64 {
        (u64::from(self.pre_skip) * 1_000_000_000 + 24_000) / 48_000
    }

    pub fn output_gain_db(&self) -> f32 {
        f32::from(self.output_gain_q8) / 256.0
    }
}

/// Returns the number of decoded channels.
fn check_streams(streams: u8, coupled: u8) -> Result<usize, OpusError> {
    let decoded = usize::from(streams) + usize::from(coupled);
    if streams == 0 || coupled > streams || decoded > 255 {
        return Err(OpusError::StreamCount { streams, coupled });
    }
    Ok(decoded)
}

fn check_channels(family: u8, channels: u8) -> Result<(), OpusError> {
    let valid = match family {
        0 => (1..=2).contains(&channels),
        1 => (1..=8).contains(&channels),
        // Ambisonics: (order + 1)^2 channels, optionally plus a stereo pair.
        2 | 3 => (1u16..=15).any(|n| {
            let c = u16::from(channels);
            c == n * n || c == n * n + 2
        }),
        _ => channels != 0,
    };
    if valid {
        Ok(())
    } else {
        Err(OpusError::ChannelCount { family, channels })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(channels: u8, family: u8, tail: &[u8]) -> Vec<u8> {
        let mut v = b"OpusHead".to_vec();
        v.extend([1, channels]);
        v.extend(312u16.to_le_bytes());
        v.extend(44_100u32.to_le_bytes());
        v.extend((-512i16).to_le_bytes());
        v.push(family);
        v.extend(tail);
        v
    }

    #[test]
    fn parses_stereo_fields() {
        let h = OpusHead::parse(&head(2, 0, &[])).unwrap();
        assert_eq!((h.version, h.channels, h.pre_skip), (1, 2, 312));
        assert_eq!((h.input_sample_rate, h.output_gain_q8), (44_100, -512));
        assert_eq!((h.streams, h.coupled_streams), (1, 1));
        assert_eq!(h.mapping, ChannelMapping::Table(vec![0, 1]));
        assert_eq!(h.output_gain_db(), -2.0);
        assert_eq!(h.codec_delay_ns(), 6_500_000);
    }

    #[test]
    fn parses_mono_and_surround() {
        let mono = OpusHead::parse(&head(1, 0, &[])).unwrap();
        assert_eq!((mono.streams, mono.coupled_streams), (1, 0));
        let s = OpusHead::parse(&head(6, 1, &[4, 2, 0, 4, 1, 2, 3, 5])).unwrap();
        assert_eq!((s.streams, s.coupled_streams), (4, 2));
        assert_eq!(s.mapping, ChannelMapping::Table(vec![0, 4, 1, 2, 3, 5]));
    }

    #[test]
    fn silent_and_reserved_mappings() {
        assert!(OpusHead::parse(&head(2, 255, &[1, 0, 0, 255])).is_ok());
        assert!(OpusHead::parse(&head(3, 7, &[1, 0, 0, 0, 0])).is_ok());
    }

    #[test]
    fn parses_ambisonics() {
        assert!(OpusHead::parse(&head(4, 2, &[4, 0, 0, 1, 2, 3])).is_ok());
        let mut tail = vec![1, 0];
        tail.extend(32767i16.to_le_bytes());
        let h = OpusHead::parse(&head(1, 3, &tail)).unwrap();
        assert_eq!(h.mapping, ChannelMapping::Demixing(vec![32767]));
        assert!(OpusHead::parse(&head(5, 2, &[1, 0, 0, 0, 0, 0, 0])).is_err());
    }

    #[test]
    fn version_rules() {
        let mut v = head(2, 0, &[9]);
        assert_eq!(OpusHead::parse(&v), Err(OpusError::TrailingData));
        v[8] = 2;
        assert!(OpusHead::parse(&v).is_ok());
        v[8] = 16;
        assert_eq!(OpusHead::parse(&v), Err(OpusError::UnsupportedVersion(16)));
    }

    #[test]
    fn rejects_bad_headers() {
        let mut bad = head(2, 0, &[]);
        bad[0] = b'X';
        assert_eq!(OpusHead::parse(&bad), Err(OpusError::BadMagic));
        for (c, f) in [(0, 0), (3, 0), (9, 1), (0, 255)] {
            assert!(matches!(
                OpusHead::parse(&head(c, f, &[])),
                Err(OpusError::ChannelCount { .. })
            ));
        }
        for counts in [[0, 0], [1, 2], [200, 100]] {
            assert!(matches!(
                OpusHead::parse(&head(1, 1, &[counts[0], counts[1], 0])),
                Err(OpusError::StreamCount { .. })
            ));
        }
        assert_eq!(
            OpusHead::parse(&head(2, 1, &[1, 1, 0, 2])),
            Err(OpusError::MappingIndex {
                channel: 1,
                index: 2
            })
        );
    }

    #[test]
    fn every_truncation_fails() {
        for full in [
            head(2, 0, &[]),
            head(2, 1, &[1, 1, 0, 1]),
            head(1, 3, &[1, 0, 0, 0]),
        ] {
            assert!(OpusHead::parse(&full).is_ok());
            for n in 0..full.len() {
                assert!(OpusHead::parse(&full[..n]).is_err(), "length {n}");
            }
        }
    }

    #[test]
    fn family_255_accepts_all_255_channel_indices() {
        let mut tail = vec![255, 0];
        tail.extend(0..=254);
        let h = OpusHead::parse(&head(255, 255, &tail)).unwrap();
        assert_eq!(h.mapping, ChannelMapping::Table((0..=254).collect()));
    }

    #[test]
    fn family_255_reports_last_invalid_channel() {
        let mut t = vec![1, 0];
        t.extend([0; 254]);
        t.push(1);
        assert_eq!(
            OpusHead::parse(&head(255, 255, &t)),
            Err(OpusError::MappingIndex {
                channel: 254,
                index: 1
            })
        );
    }

    #[test]
    fn unspecified_rate_min_gain_max_pre_skip() {
        let mut input = head(1, 0, &[]);
        input[12..16].copy_from_slice(&0u32.to_le_bytes());
        input[10..12].copy_from_slice(&u16::MAX.to_le_bytes());
        input[16..18].copy_from_slice(&i16::MIN.to_le_bytes());
        let h = OpusHead::parse(&input).unwrap();
        assert_eq!(h.codec_delay_ns(), 1_365_312_500);
        assert_eq!(h.input_sample_rate, 0);
        assert_eq!(h.output_gain_db(), -128.0);
    }

    #[test]
    fn rectangular_demixing_matrix_preserves_signed_coefficients() {
        let mut t = vec![2, 0];
        let m = [-32768i16, 1, 2, 3, 4, 5, 6, 32767];
        for x in m {
            t.extend(x.to_le_bytes())
        }
        let h = OpusHead::parse(&head(4, 3, &t)).unwrap();
        assert_eq!(h.mapping, ChannelMapping::Demixing(m.to_vec()));
    }

    #[test]
    fn unknown_families_expose_only_the_fixed_fields() {
        // RFC 8486 section 5.2, which replaced the fallback to family 255.
        for family in 4..=254 {
            for tail in [&[][..], &[1, 0, 0, 0, 0], &[0, 9, 255], &[7; 300]] {
                let h = OpusHead::parse(&head(3, family, tail)).unwrap();
                assert_eq!((h.mapping_family, h.channels, h.pre_skip), (family, 3, 312));
                assert_eq!((h.streams, h.coupled_streams), (0, 0));
                assert_eq!(h.mapping, ChannelMapping::Unknown);
                assert_eq!(h.validate(), Err(OpusError::MappingFamily(family)));
            }
        }
        for family in [1, 2, 3, 255] {
            let parsed = OpusHead::parse(&head(1, family, &[]));
            assert_eq!(parsed, Err(OpusError::Truncated));
        }
    }

    #[test]
    fn validation_covers_every_field_that_decoding_uses() {
        type Change = fn(&mut OpusHead);
        let shape = OpusError::MappingShape;
        let table = |t: &[u8]| ChannelMapping::Table(t.to_vec());
        let stereo = OpusHead::parse(&head(2, 0, &[])).unwrap();
        let surround = OpusHead::parse(&head(3, 1, &[2, 1, 0, 2, 1])).unwrap();
        let matrix = OpusHead::parse(&head(1, 3, &[1, 0, 0, 64])).unwrap();
        for good in [&stereo, &surround, &matrix] {
            assert_eq!(good.validate(), Ok(()));
        }
        let changes: [(&OpusHead, Change, OpusError); 12] = [
            (
                &stereo,
                |h| h.version = 16,
                OpusError::UnsupportedVersion(16),
            ),
            (
                &stereo,
                |h| h.channels = 0,
                OpusError::ChannelCount {
                    family: 0,
                    channels: 0,
                },
            ),
            (&stereo, |h| h.channels = 1, shape),
            (&stereo, |h| h.streams = 2, shape),
            (
                &stereo,
                |h| h.coupled_streams = 0,
                OpusError::MappingIndex {
                    channel: 1,
                    index: 1,
                },
            ),
            (
                &surround,
                |h| h.streams = 0,
                OpusError::StreamCount {
                    streams: 0,
                    coupled: 1,
                },
            ),
            (
                &surround,
                |h| h.coupled_streams = 3,
                OpusError::StreamCount {
                    streams: 2,
                    coupled: 3,
                },
            ),
            (&surround, |h| h.channels = 4, shape),
            (&surround, |h| h.mapping = ChannelMapping::Unknown, shape),
            (&matrix, |h| h.streams = 2, shape),
            (&matrix, |h| h.mapping_family = 255, shape),
            (
                &matrix,
                |h| h.mapping_family = 77,
                OpusError::MappingFamily(77),
            ),
        ];
        for (i, (good, change, want)) in changes.into_iter().enumerate() {
            let mut bad = good.clone();
            change(&mut bad);
            assert_eq!(bad.validate(), Err(want), "change {i}");
        }
        for wrong in [&[1, 0][..], &[0, 255], &[0], &[0, 0]] {
            let mut bad = stereo.clone();
            bad.mapping = table(wrong);
            assert_eq!(bad.validate(), Err(shape), "{wrong:?}");
        }
    }
}
