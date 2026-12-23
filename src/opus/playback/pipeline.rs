//! Packets in, timed samples out. The caller supplies packets whenever there
//! is room and reads any number of samples whenever it needs them.

use super::super::{Packet, StreamDecoder};
use super::pcm::{fade_out, sanitize, Layout, Mixer, Volume};
use super::queue::Queue;
use super::time::{ns_from_samples, samples_from_ns};
use super::timeline::{Arrival, Discarded, Timeline, MAX_AHEAD};
use super::track::{OpusTrack, TrackError};
use std::fmt;
use std::hash::{DefaultHasher, Hasher};

/// Longest packet: 120 ms.
const MAX_PACKET: usize = 5760;
/// Longest frame, which is also the longest recovery: 60 ms.
const MAX_FRAME: usize = 2880;
/// Bytes per stream that no reasonable packet exceeds (RFC 7845 section 6).
const MAX_STREAM_BYTES: usize = 61_440;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub layout: Layout,
    /// Frames of decoded audio to hold at most, from `min_capacity` up. The
    /// memory, 4 bytes per frame and output channel, is taken once.
    pub capacity: usize,
    /// How much of a gap is concealed, in frames, besides its last frame, which
    /// leads to the next packet. The rest is silent. Below 120 nothing is made
    /// up. Only redundant copies in the next packet then fill a gap, and only in
    /// the channels of the streams that have them.
    pub conceal: usize,
}

impl Default for Config {
    /// Stereo with a buffer of one second.
    fn default() -> Self {
        Self {
            layout: Layout::Stereo,
            capacity: 48_000,
            conceal: MAX_PACKET,
        }
    }
}

impl Config {
    /// The smallest usable capacity: a gap and the longest packet behind it.
    pub fn min_capacity(&self) -> usize {
        self.conceal.saturating_add(MAX_FRAME + MAX_PACKET)
    }
}

/// One packet from the container. Laced frames are one packet each, and only
/// the first of a block has its timestamp.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EncodedPacket<'a> {
    pub data: &'a [u8],
    /// Timestamp of the block without any correction for `CodecDelay`.
    pub timestamp_ns: Option<i64>,
    /// `DiscardPadding`: at the end, or if negative at the beginning. For laced
    /// frames it belongs to the last or the first of the block, and what exceeds
    /// that frame to its neighbor.
    pub discard_ns: i64,
}

/// Names what packets and samples belong to. Every seek, discontinuity and
/// track change starts a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Epoch(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipelineError {
    /// No room. The packet was not taken. Offer it again after reading.
    Full,
    /// The packet belongs to an earlier epoch.
    Stale,
    /// The stream was declared complete.
    Finished,
    Cancelled,
}

impl fmt::Display for PipelineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Full => "audio buffer is full",
            Self::Stale => "audio packet from before a seek",
            Self::Finished => "audio stream already ended",
            Self::Cancelled => "audio pipeline was cancelled",
        })
    }
}

impl std::error::Error for PipelineError {}

/// What to do after a seek.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeekPlan {
    pub epoch: Epoch,
    /// Position of the first sample to be heard.
    pub target: i64,
    /// Supply packets from the last one with this timestamp or an earlier one.
    pub decode_from_ns: i64,
}

/// Samples that were read. All their positions follow each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chunk {
    pub epoch: Epoch,
    /// Position of the first frame in samples at 48 kHz.
    pub position: i64,
    pub frames: usize,
}

impl Chunk {
    pub fn position_ns(&self) -> i64 {
        ns_from_samples(self.position).unwrap_or(i64::MAX)
    }
}

/// Totals since the pipeline was created.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// Packets decoded.
    pub decoded: u64,
    /// Packets passed over on the way to a seek target.
    pub skipped: u64,
    pub duplicate: u64,
    pub late: u64,
    /// Dropped for a timestamp that is missing or far off.
    pub misplaced: u64,
    /// Packets that could not be read.
    pub malformed: u64,
    /// Samples per channel missing between packets, without those that would
    /// have been discarded.
    pub lost: u64,
    /// Those of them that were concealed or recovered instead of silent, in any
    /// channel.
    pub concealed: u64,
    /// Samples that were no finite numbers and became silent.
    pub not_finite: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Open,
    Finished,
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct AudioPipeline {
    config: Config,
    track: OpusTrack,
    decoder: StreamDecoder,
    mixer: Mixer,
    timeline: Timeline,
    queue: Queue,
    volume: Volume,
    /// Position after the last sample queued since the timeline began.
    cursor: Option<i64>,
    epoch: Epoch,
    /// Epoch at which the queue was last emptied.
    valid: Epoch,
    state: State,
    stats: Stats,
    damaged_before: u64,
    /// Decoded and mixed samples, kept for their memory.
    pcm: Vec<f32>,
    mixed: Vec<f32>,
}

impl AudioPipeline {
    pub fn new(track: OpusTrack, config: Config) -> Result<Self, TrackError> {
        if config.capacity < config.min_capacity() {
            return Err(TrackError::Capacity);
        }
        let mixer = Mixer::new(track.head(), config.layout)?;
        Ok(Self {
            decoder: decoder(&track, config.layout)?,
            timeline: Timeline::new(&track),
            queue: Queue::new(mixer.outputs(), config.capacity),
            volume: Volume::new(),
            cursor: Some(0),
            epoch: Epoch(0),
            valid: Epoch(0),
            state: State::Open,
            stats: Stats::default(),
            damaged_before: 0,
            pcm: Vec::new(),
            mixed: Vec::new(),
            mixer,
            track,
            config,
        })
    }

    pub fn track(&self) -> &OpusTrack {
        &self.track
    }

    pub fn channels(&self) -> usize {
        self.queue.channels()
    }

    /// The epoch that packets have to name.
    pub fn epoch(&self) -> Epoch {
        self.epoch
    }

    /// Whether samples read earlier may still be played. They may not after a
    /// seek, a track change without `append`, or cancellation.
    pub fn is_current(&self, chunk: &Chunk) -> bool {
        self.state != State::Cancelled && chunk.epoch >= self.valid
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Frames inside of packets that were damaged and concealed.
    pub fn damaged_frames(&self) -> u64 {
        self.damaged_before + self.decoder.damaged_frames()
    }

    /// Frames that can be read now.
    pub fn available(&self) -> u64 {
        self.queue.frames()
    }

    /// Position of the next frame to be read.
    pub fn position(&self) -> Option<i64> {
        self.queue.position()
    }

    /// Whether no more packets are expected.
    pub fn is_finished(&self) -> bool {
        self.state != State::Open
    }

    /// Whether every sample of a finished stream has been read.
    pub fn is_drained(&self) -> bool {
        self.is_finished() && self.queue.frames() == 0
    }

    /// Bytes held for samples. Bounded by the configuration.
    pub fn memory(&self) -> usize {
        self.queue.memory() + (self.pcm.capacity() + self.mixed.capacity()) * size_of::<f32>()
    }

    /// Volume for all samples read from now on, 1 for no change. The gain of
    /// the header is always applied in addition.
    pub fn set_volume(&mut self, volume: f32) {
        self.volume.set(volume);
    }

    /// Takes one packet, decodes it and queues its samples. On an error the
    /// pipeline has not changed.
    pub fn push(
        &mut self,
        epoch: Epoch,
        packet: &EncodedPacket<'_>,
    ) -> Result<Arrival, PipelineError> {
        self.accepts(epoch)?;
        let streams = usize::from(self.track.head().streams);
        if packet.data.len() > MAX_STREAM_BYTES * streams {
            self.skip_unreadable(packet, None);
            return Ok(Arrival::TooLarge);
        }
        let packets = match self.decoder.split(packet.data) {
            Ok(packets) => packets,
            Err(e) => {
                self.skip_unreadable(packet, first_duration(packet.data));
                return Ok(Arrival::Malformed(e));
            }
        };
        let duration = packets.first().map_or(0, |p| i64::from(p.samples()));
        let discard = samples_from_ns(packet.discard_ns).clamp(-duration, duration);

        let mut timeline = self.timeline;
        timeline.identify(content(packet));
        let step = timeline.place(packet.timestamp_ns, duration, discard);
        if !step.decodes() {
            self.timeline = timeline;
            let stats = &mut self.stats;
            *match step.arrival {
                Arrival::Skipped => &mut stats.skipped,
                Arrival::Duplicate => &mut stats.duplicate,
                Arrival::Late => &mut stats.late,
                _ => &mut stats.misplaced,
            } += 1;
            return Ok(step.arrival);
        }
        let end = step.start + duration - discard.max(0);
        let lost = step.lost as usize;
        if end > timeline.floor() {
            let gap = lost.min(self.config.conceal.saturating_add(MAX_FRAME));
            if !self.queue.has_room(gap + duration as usize) {
                return Err(PipelineError::Full);
            }
        }

        self.timeline = timeline;
        if step.is_fresh() {
            self.decoder.seek(0);
        }
        if step.arrival == Arrival::Jumped {
            self.cursor = None;
        }
        let conceal = self.config.conceal;
        self.fill(
            step.start - step.lost,
            lost,
            step.discarded,
            conceal,
            &packets,
        );
        self.pcm.clear();
        if self.decoder.decode_into(&packets, &mut self.pcm).is_err() {
            // Not possible for packets from `split`. Whatever is missing
            // becomes silence.
            self.pcm.clear();
        }
        self.queue_pcm(step.start, (-discard).max(0) as usize, end);
        self.stats.decoded += 1;
        Ok(step.arrival)
    }

    fn accepts(&self, epoch: Epoch) -> Result<(), PipelineError> {
        match self.state {
            State::Cancelled => Err(PipelineError::Cancelled),
            _ if epoch != self.epoch => Err(PipelineError::Stale),
            State::Finished => Err(PipelineError::Finished),
            State::Open => Ok(()),
        }
    }

    fn skip_unreadable(&mut self, packet: &EncodedPacket<'_>, duration: Option<i64>) {
        self.stats.malformed += 1;
        let discard = samples_from_ns(packet.discard_ns);
        self.timeline.identify(content(packet));
        self.timeline
            .skip_unreadable(packet.timestamp_ns, duration, discard);
    }

    /// Fills `lost` samples from `start`: up to `conceal` of concealment, silence
    /// if the gap is longer, and what the packet behind the gap knows about its
    /// end. What is `discarded` is silent.
    fn fill(
        &mut self,
        start: i64,
        lost: usize,
        discarded: Discarded,
        conceal: usize,
        next: &[Packet<'_>],
    ) {
        if lost == 0 {
            return;
        }
        let conceal = conceal / 120 * 120;
        let frame = next.iter().map(|p| p.toc.frame_samples() as usize).max();
        let mut end = frame.unwrap_or(0).min(lost) / 120 * 120;
        if conceal == 0 && end > 0 {
            // Only what the copies of some streams cover is not silent.
            self.pcm.clear();
            let copies = self.decoder.recover_copies_into(next, end, &mut self.pcm);
            let covered = copies.unwrap_or(0);
            let silent = (end - covered) * self.decoder.channels();
            self.pcm.drain(..silent.min(self.pcm.len()));
            end = covered;
        }
        let concealed = (lost - end).min(conceal);
        let mut at = 0;
        while at < concealed {
            let n = (concealed - at).min(MAX_PACKET);
            self.pcm.clear();
            let whole = n.next_multiple_of(120);
            if self.decoder.conceal_into(whole, &mut self.pcm).is_err() {
                self.pcm.clear();
            }
            if at + n == concealed && concealed + end < lost {
                fade_out(&mut self.pcm, self.decoder.channels());
            }
            self.queue_part(start, at, at + n, discarded);
            at += n;
        }
        // Whatever comes next closes a hole, so the end stays open if nothing
        // is to be heard there.
        let mut silent = (lost - end) as i64;
        if !next.is_empty() {
            silent = discarded.audible(0, silent).last().map_or(0, |part| part.1);
        }
        if silent > 0 {
            self.queue_silence(start, start + silent);
        }
        if end > 0 {
            if conceal > 0 {
                self.pcm.clear();
                let done = self.decoder.recover_into(next, end, &mut self.pcm);
                if done.is_err() {
                    self.pcm.clear();
                }
            }
            self.queue_part(start, lost - end, lost, discarded);
        }
        let audible = |from: usize, to: usize| {
            let parts = discarded.audible(from as i64, to as i64);
            parts.map(|(from, to)| (to - from) as u64).sum::<u64>()
        };
        self.stats.lost += audible(0, lost);
        self.stats.concealed += audible(0, concealed) + audible(lost - end, lost);
    }

    /// Queues decoded samples for a part of a loss that began at `start`, without
    /// what is `discarded`.
    fn queue_part(&mut self, start: i64, from: usize, to: usize, discarded: Discarded) {
        let from = from as i64;
        for (a, b) in discarded.audible(from, to as i64) {
            self.queue_pcm(start + from, (a - from) as usize, start + b);
        }
    }

    /// Queues silence up to `end` for a loss that began at `start`, as far as
    /// nothing else has been queued.
    fn queue_silence(&mut self, start: i64, end: i64) {
        let start = start.max(self.timeline.floor());
        let from = self.cursor.map_or(start, |cursor| {
            // Not all the time before a track that begins late.
            if start - cursor <= MAX_AHEAD {
                cursor
            } else {
                start
            }
        });
        if from.max(self.timeline.floor()) < end {
            self.queue.push_silence(from, (end - from) as u64);
            self.cursor = Some(end);
        }
    }

    /// Queues decoded samples, the first of which is at `start`, except for
    /// `skip` samples, those from `end` on, and any that must not be heard or
    /// have been queued already. Closes a hole before them with silence.
    fn queue_pcm(&mut self, start: i64, skip: usize, end: i64) {
        let channels = self.decoder.channels();
        let mut from = (start + skip as i64).max(self.timeline.floor());
        if let Some(cursor) = self.cursor {
            from = from.max(cursor);
        }
        let end = end.min(start + (self.pcm.len() / channels) as i64);
        if from >= end {
            return;
        }
        if let Some(cursor) = self.cursor {
            if from - cursor <= MAX_AHEAD {
                self.queue.push_silence(cursor, (from - cursor) as u64);
            }
        }
        let range = [from, end].map(|at| (at - start) as usize * channels);
        let pcm = &mut self.pcm[range[0]..range[1]];
        let mixed = self.mixer.mix(pcm, &mut self.mixed);
        // Damaged packets can give samples so large that a mix overflows.
        self.stats.not_finite += sanitize(mixed);
        self.queue.push(from, mixed);
        self.cursor = Some(end);
    }

    /// Declares that no more packets follow in this epoch. A seek or another
    /// track opens the pipeline again.
    pub fn finish(&mut self, epoch: Epoch) -> Result<(), PipelineError> {
        self.accepts(epoch)?;
        let (next, lost) = self.timeline.unread();
        let end = next.saturating_add(lost);
        let mut start = next;
        let mut conceal = self.config.conceal;
        if !self.timeline.is_placed() {
            // There is no audio that concealment could continue.
            start = start.max(self.timeline.floor());
            conceal = 0;
        }
        let lost = usize::try_from(end - start).unwrap_or(0);
        // Silence takes no room.
        if !self.queue.has_room(lost.min(conceal)) {
            return Err(PipelineError::Full);
        }
        let discarded = self.timeline.discarded().after(start - next);
        self.fill(start, lost, discarded, conceal, &[]);
        self.state = State::Finished;
        Ok(())
    }

    /// Drops all samples and prepares to continue exactly at `target_ns`, or at
    /// zero if that is negative.
    pub fn seek(&mut self, target_ns: i64) -> Result<SeekPlan, PipelineError> {
        self.reopen()?;
        let target = samples_from_ns(target_ns).max(0);
        let from = self.timeline.seek(target) + self.track.delay();
        self.discard_queue();
        self.cursor = Some(target);
        Ok(SeekPlan {
            epoch: self.epoch,
            target,
            decode_from_ns: ns_from_samples(from).unwrap_or(i64::MAX).max(0),
        })
    }

    /// Declares that the next packet does not continue the last one, wherever
    /// its timestamp is. Queued samples stay. The time of unreadable packets at
    /// the end is lost without a call of `finish` before.
    pub fn discontinuity(&mut self) -> Result<Epoch, PipelineError> {
        self.reopen()?;
        self.timeline.disconnect();
        self.cursor = None;
        Ok(self.epoch)
    }

    /// Changes to the beginning of another track at once.
    pub fn replace_track(&mut self, track: OpusTrack) -> Result<Epoch, PipelineTrackError> {
        self.set_track(track, false)
    }

    /// Lets another track follow what is queued. The number of output channels
    /// must stay the same. Call `finish` before, or the time of unreadable
    /// packets at the end of the old track is lost.
    pub fn append_track(&mut self, track: OpusTrack) -> Result<Epoch, PipelineTrackError> {
        self.set_track(track, true)
    }

    fn set_track(&mut self, track: OpusTrack, keep: bool) -> Result<Epoch, PipelineTrackError> {
        let mixer = Mixer::new(track.head(), self.config.layout)?;
        if keep && mixer.outputs() != self.channels() {
            return Err(TrackError::ChannelChange.into());
        }
        let decoder = decoder(&track, self.config.layout)?;
        self.reopen()?;
        self.damaged_before += self.decoder.damaged_frames();
        self.decoder = decoder;
        self.timeline = Timeline::new(&track);
        self.track = track;
        self.cursor = Some(0);
        if !keep {
            if mixer.outputs() != self.channels() {
                self.queue = Queue::new(mixer.outputs(), self.config.capacity);
            }
            self.discard_queue();
        }
        self.mixer = mixer;
        Ok(self.epoch)
    }

    fn reopen(&mut self) -> Result<(), PipelineError> {
        if self.state == State::Cancelled {
            return Err(PipelineError::Cancelled);
        }
        self.state = State::Open;
        self.epoch.0 += 1;
        Ok(())
    }

    fn discard_queue(&mut self) {
        self.queue.clear();
        self.valid = self.epoch;
    }

    /// Ends all use and frees the memory for samples now.
    pub fn cancel(&mut self) {
        self.state = State::Cancelled;
        self.queue = Queue::new(self.channels(), 0);
        self.pcm = Vec::new();
        self.mixed = Vec::new();
    }

    /// Reads whole frames into `output`, as many as there are and as fit. Stops
    /// before a frame that does not follow in time, which the next call starts
    /// with. `None` means that nothing is queued.
    pub fn read(&mut self, output: &mut [f32]) -> Option<Chunk> {
        let channels = self.channels();
        let (position, frames) = self.queue.read(output)?;
        self.volume
            .finish(&mut output[..frames * channels], channels);
        Some(Chunk {
            epoch: self.valid,
            position,
            frames,
        })
    }
}

/// Channels in opposite phase would cancel each other in a mono mix (RFC 8251
/// section 10).
fn decoder(track: &OpusTrack, layout: Layout) -> Result<StreamDecoder, TrackError> {
    let mut decoder = StreamDecoder::untrimmed(track.head().clone())?;
    decoder.set_phase_inversion(layout != Layout::Mono);
    Ok(decoder)
}

/// Stands for the bytes of a packet, which matter only if samples are discarded.
fn content(packet: &EncodedPacket<'_>) -> u64 {
    if packet.discard_ns == 0 {
        return 0;
    }
    let mut hasher = DefaultHasher::new();
    hasher.write(packet.data);
    hasher.finish()
}

/// Duration of the first stream of an unreadable packet, if that can be read.
fn first_duration(data: &[u8]) -> Option<i64> {
    let whole = Packet::parse(data).ok();
    let packet = whole.or_else(|| Packet::parse_self_delimited(data).ok().map(|p| p.0))?;
    Some(packet.samples().into())
}

/// Why a track could not be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipelineTrackError {
    Track(TrackError),
    Pipeline(PipelineError),
}

impl From<TrackError> for PipelineTrackError {
    fn from(e: TrackError) -> Self {
        Self::Track(e)
    }
}

impl From<PipelineError> for PipelineTrackError {
    fn from(e: PipelineError) -> Self {
        Self::Pipeline(e)
    }
}

impl fmt::Display for PipelineTrackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Track(e) => e.fmt(f),
            Self::Pipeline(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for PipelineTrackError {}

#[cfg(test)]
#[path = "pipeline_tests.rs"]
mod tests;
