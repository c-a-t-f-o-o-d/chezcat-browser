//! From the packets of an `A_OPUS` track to timed samples for a sound device.
//!
//! `OpusTrack` checks the metadata of the track. `AudioPipeline` takes packets
//! with the timestamps of their blocks and gives samples with positions.
//! `Player` adds what a sound device needs: whole buffers, waiting for data,
//! pauses and the position that is heard. `AudioClock` can also be used alone.
//!
//! Positions count samples at 48 kHz from presentation time zero. Pre-skip,
//! `CodecDelay`, `DiscardPadding` and the output gain are applied here and must
//! not be applied again. A push that returns `Full` has to be repeated after
//! reading. After a seek or a track change packets need the new epoch. Packets
//! that cannot be read should be pushed as well, since they keep their time.
mod clock;
mod pcm;
mod pipeline;
mod player;
mod queue;
mod time;
mod timeline;
mod track;

pub use clock::{AudioClock, ClockReading};
pub use pcm::{to_i16, Layout};
pub use pipeline::{
    AudioPipeline, Chunk, Config, EncodedPacket, Epoch, PipelineError, PipelineTrackError,
    SeekPlan, Stats,
};
pub use player::{Player, PlayerState, Rendered};
pub use time::{block_timestamp_ns, ns_from_samples, samples_from_ns};
pub use timeline::Arrival;
pub use track::{OpusTrack, TrackError, TrackInfo, TrackIssue};
