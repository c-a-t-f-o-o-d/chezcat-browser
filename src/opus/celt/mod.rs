//! CELT layer (RFC 6716 section 4.3 with the corrections of RFC 8251).
//!
//! What the RFC leaves to its source code comes from the project's CELT
//! specification, which another author wrote from the standard.

mod alloc;
mod bands;
mod energy;
mod filter;
mod frame;
mod header;
mod layout;
mod mdct;
mod pvq;
mod synthesis;
mod tables;
#[cfg(test)]
mod test_encoder;
#[cfg(test)]
mod test_oracle;
mod tf;

pub use filter::{comb_filter, window};
pub use frame::CeltDecoder;
pub use header::{FramePrefix, PostFilter};
pub use layout::{FrameConfig, FrameSize, BANDS};
pub use synthesis::Synthesis;
#[cfg(test)]
pub(super) use test_encoder::Encoder;
#[cfg(test)]
pub use test_oracle::Random;
