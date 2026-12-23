//! Opus stream parsing (RFC 6716, RFC 7845, RFC 8486).
//!
//! `StreamDecoder` turns packets into samples.
#![forbid(unsafe_code)]
// Remove once the media pipeline calls into this module.
#![allow(dead_code, unused_imports)]

pub mod celt;
mod decoder;
mod error;
mod head;
mod packet;
pub mod playback;
mod range;
pub mod silk;

pub use decoder::{Decoder, StreamDecoder};
pub use error::OpusError;
pub use head::{ChannelMapping, OpusHead};
pub use packet::{split_multistream, Bandwidth, Mode, Packet, Toc};
pub use range::{Icdf, RangeDecoder};

/// Opus timestamps, pre-skip and frame durations are expressed at this rate.
pub const SAMPLE_RATE: u32 = 48_000;
