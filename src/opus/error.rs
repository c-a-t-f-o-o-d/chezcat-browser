use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpusError {
    BadMagic,
    Truncated,
    TrailingData,
    UnsupportedVersion(u8),
    ChannelCount {
        family: u8,
        channels: u8,
    },
    StreamCount {
        streams: u8,
        coupled: u8,
    },
    MappingIndex {
        channel: u8,
        index: u8,
    },
    /// A family that this decoder does not know and must not decode.
    MappingFamily(u8),
    /// The mapping has the wrong form or size for its family.
    MappingShape,
    EmptyPacket,
    FrameTooLarge(usize),
    FrameLength,
    FrameCount(u8),
    Padding,
    StreamDuration,
    CoderParameter,
    /// Symbols are out of range or longer than their frame.
    Corrupt,
}

impl fmt::Display for OpusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::BadMagic => f.write_str("missing OpusHead signature"),
            Self::Truncated => f.write_str("truncated Opus data"),
            Self::TrailingData => f.write_str("unexpected data after OpusHead"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported OpusHead version {v}"),
            Self::ChannelCount { family, channels } => {
                write!(
                    f,
                    "{channels} channels is invalid for mapping family {family}"
                )
            }
            Self::StreamCount { streams, coupled } => {
                write!(
                    f,
                    "invalid Opus stream counts: {streams} total, {coupled} coupled"
                )
            }
            Self::MappingIndex { channel, index } => {
                write!(
                    f,
                    "Opus channel {channel} maps to missing decoded channel {index}"
                )
            }
            Self::MappingFamily(n) => write!(f, "unknown Opus mapping family {n}"),
            Self::MappingShape => f.write_str("Opus channel mapping does not fit its family"),
            Self::EmptyPacket => f.write_str("empty Opus packet"),
            Self::FrameTooLarge(n) => write!(f, "Opus frame of {n} bytes exceeds 1275"),
            Self::FrameLength => f.write_str("Opus frame lengths do not fit the packet"),
            Self::FrameCount(n) => write!(f, "invalid Opus frame count {n}"),
            Self::Padding => f.write_str("Opus padding exceeds the packet"),
            Self::CoderParameter => f.write_str("invalid range decoder parameter"),
            Self::Corrupt => f.write_str("corrupt Opus frame"),
            Self::StreamDuration => f.write_str("Opus streams differ in packet duration"),
        }
    }
}

impl std::error::Error for OpusError {}
