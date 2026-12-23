//! Packets to 48 kHz samples, for one stream and for a whole `OpusHead`
//! configuration (RFC 6716 section 4 and section 9 of the CELT specification).

use super::celt::{window, CeltDecoder, FrameConfig};
use super::silk::{Layer, Rate, Resampler, SilkDecoder};
use super::{split_multistream, Bandwidth, ChannelMapping, Mode, OpusError, OpusHead, Packet};
use super::{RangeDecoder, Toc};

/// Longest gap that one call conceals: 120 ms at 48 kHz.
const MAX_SAMPLES: usize = 5760;
/// Shortest frame, and the length of every fade.
const FADE: usize = 120;
/// Longest frame that CELT codes or conceals at once.
const CELT_FRAME: usize = 960;

/// Decoder for one elementary stream.
#[derive(Debug, Clone)]
pub struct Decoder {
    channels: usize,
    silk: SilkDecoder,
    resamplers: Option<(Rate, [Resampler; 2])>,
    celt: CeltDecoder,
    fade: [f32; FADE],
    /// Mode of the last frame that was not lost.
    mode: Option<Mode>,
    /// Whether the last frame ended with a redundant CELT frame, which leaves
    /// the CELT decoder ready for the next one.
    warmed: bool,
    final_range: Option<u32>,
    damaged: u64,
}

/// Samples of one frame. The second channel is unused for one output.
type Frame = [Vec<f32>; 2];

impl Decoder {
    /// `channels` is the number of outputs, 1 or 2, whatever is coded.
    pub fn new(channels: usize) -> Result<Self, OpusError> {
        Ok(Self {
            channels,
            celt: CeltDecoder::new(channels)?,
            silk: SilkDecoder::default(),
            resamplers: None,
            fade: window().map(|w| w * w),
            mode: None,
            warmed: false,
            final_range: None,
            damaged: 0,
        })
    }

    /// Forgets all history, for example after a seek.
    pub fn reset(&mut self) {
        self.silk.reset();
        self.resamplers = None;
        self.celt.reset();
        self.mode = None;
        self.warmed = false;
        self.final_range = None;
    }

    /// See `CeltDecoder::set_phase_inversion`. On by default for two outputs.
    pub fn set_phase_inversion(&mut self, on: bool) {
        self.celt.set_phase_inversion(on);
    }

    /// Range coder state after the last frame, for conformance checks. Zero if
    /// the frame was empty, `None` if it was lost or damaged.
    pub fn final_range(&self) -> Option<u32> {
        self.final_range
    }

    /// Frames concealed so far because their contents were damaged.
    pub fn damaged_frames(&self) -> u64 {
        self.damaged
    }

    /// Appends `packet.samples()` samples to each output channel. Empty and
    /// damaged frames are concealed.
    pub fn decode(
        &mut self,
        packet: &Packet<'_>,
        output: &mut [Vec<f32>],
    ) -> Result<(), OpusError> {
        if output.len() != self.channels {
            return Err(OpusError::CoderParameter);
        }
        let samples = packet.toc.frame_samples() as usize;
        for data in packet.frames() {
            // One byte cannot hold a frame. It marks a pause.
            let frame = if data.len() > 1 {
                self.try_frame(data, packet.toc)
            } else {
                self.final_range = Some(0);
                None
            };
            let frame = match frame {
                Some(frame) => frame,
                None => self.continuation(samples)?,
            };
            append(output, frame);
        }
        Ok(())
    }

    /// Decodes a frame, or changes nothing but `final_range` if it is damaged.
    /// Damage can show after the SILK layer or a redundant frame has already
    /// moved on. Concealment must then start where the last good frame ended.
    fn try_frame(&mut self, data: &[u8], toc: Toc) -> Option<Frame> {
        // The CELT decoder keeps its own state on failure, and nothing else
        // happens between two CELT-only frames.
        let celt = Some(Mode::Celt);
        let before = (self.mode != celt || toc.mode() != Mode::Celt).then(|| self.clone());
        let frame = self.frame(data, toc);
        if frame.is_err() {
            if let Some(before) = before {
                *self = before;
            }
            self.final_range = None;
            self.damaged += 1;
        }
        frame.ok()
    }

    fn frame(&mut self, data: &[u8], toc: Toc) -> Result<Frame, OpusError> {
        let mode = toc.mode();
        let samples = toc.frame_samples() as usize;
        let mut dec = RangeDecoder::new(data);
        let mut frame = [vec![], vec![]];
        let mut main = data.len();
        let mut redundancy = None;
        if mode != Mode::Celt {
            if self.mode == Some(Mode::Celt) {
                self.silk.reset();
                self.resamplers = None;
            }
            let rate = silk_rate(toc);
            let coded = 1 + usize::from(toc.is_stereo());
            let signals = self
                .silk
                .decode(&mut dec, rate, samples / 48, coded, Layer::Regular)?;
            self.resample(rate, signals, &mut frame);
            redundancy = find_redundancy(&mut dec, mode, data.len())?;
            if let Some((_, len)) = redundancy {
                main -= len;
            }
        }
        frame.iter_mut().for_each(|c| c.resize(samples, 0.0));
        let extra_config = FrameConfig::redundant(toc);
        let mut range = 0;
        let mut extra = None;
        if let Some((true, _)) = redundancy {
            extra = Some(self.extra(&data[main..], &extra_config, &mut range)?);
        }

        let warmed = std::mem::take(&mut self.warmed);
        if mode != Mode::Silk {
            if self.mode.is_some_and(|m| m != mode) && !warmed {
                self.celt.reset();
            }
            let config = FrameConfig::from_toc(toc)?;
            let mut out = vec![0.0; samples * self.channels];
            self.celt.decode(&mut dec, &config, main, &mut out)?;
            self.add(&mut frame, &out);
        } else if self.mode == Some(Mode::Hybrid) && !(warmed && extra.is_some()) {
            // Let the last high band ring out.
            let mut out = vec![0.0; FADE * self.channels];
            self.celt.release(&mut out)?;
            self.add(&mut frame, &out);
        }

        if let Some(extra) = extra {
            for (y, x) in frame.iter_mut().zip(&extra) {
                y[..FADE].copy_from_slice(&x[..FADE]);
                for ((y, x), w) in y[FADE..].iter_mut().zip(&x[FADE..]).zip(&self.fade) {
                    *y = w * *y + (1.0 - w) * x;
                }
            }
        } else if redundancy.is_some() {
            self.celt.reset();
            let extra = self.extra(&data[main..], &extra_config, &mut range)?;
            for (y, x) in frame.iter_mut().zip(&extra) {
                let end = &mut y[samples - FADE..];
                for ((y, x), w) in end.iter_mut().zip(&x[FADE..]).zip(&self.fade) {
                    *y = w * x + (1.0 - w) * *y;
                }
            }
            self.warmed = true;
        }
        self.mode = Some(mode);
        self.final_range = Some(dec.final_range() ^ range);
        Ok(frame)
    }

    /// Decodes a redundant CELT frame.
    fn extra(
        &mut self,
        data: &[u8],
        config: &FrameConfig,
        range: &mut u32,
    ) -> Result<Frame, OpusError> {
        let mut dec = RangeDecoder::new(data);
        let mut out = vec![0.0; 2 * FADE * self.channels];
        self.celt.decode(&mut dec, config, data.len(), &mut out)?;
        *range = dec.final_range();
        let mut frame = [vec![0.0; 2 * FADE], vec![0.0; 2 * FADE]];
        self.add(&mut frame, &out);
        Ok(frame)
    }

    /// Adds interleaved samples to the start of a frame.
    fn add(&self, frame: &mut Frame, samples: &[f32]) {
        for (c, y) in frame.iter_mut().enumerate().take(self.channels) {
            for (y, x) in y
                .iter_mut()
                .zip(samples.iter().skip(c).step_by(self.channels))
            {
                *y += x;
            }
        }
    }

    /// Whether `packet` has a low-rate copy of the frame before it that can be
    /// used now.
    fn has_copy(&self, packet: &Packet<'_>) -> bool {
        let toc = packet.toc;
        let first = packet.frames().first().copied().unwrap_or_default();
        let coded = 1 + usize::from(toc.is_stereo());
        let milliseconds = toc.frame_samples() as usize / 48;
        let mut dec = RangeDecoder::new(first);
        toc.mode() != Mode::Celt
            && self.mode != Some(Mode::Celt)
            && first.len() > 1
            && SilkDecoder::has_redundancy(&mut dec, milliseconds, coded) == Ok(true)
    }

    /// Appends a replacement for the lost packet just before `packet`, which
    /// must be decoded next. It lasts one frame of `packet` and uses the
    /// low-rate copy inside where there is one, else concealment.
    pub fn recover(
        &mut self,
        packet: &Packet<'_>,
        output: &mut [Vec<f32>],
    ) -> Result<(), OpusError> {
        if self.recover_copy(packet, true, output)? {
            return Ok(());
        }
        self.conceal(packet.toc.frame_samples() as usize, output)
    }

    /// Like `recover`, but appends and changes nothing and returns `false` if
    /// there is no copy or it is damaged. Whether to `conceal` what a copy does
    /// not cover: 20 ms of a longer frame, the side channel, or the high band.
    fn recover_copy(
        &mut self,
        packet: &Packet<'_>,
        conceal: bool,
        output: &mut [Vec<f32>],
    ) -> Result<bool, OpusError> {
        if output.len() != self.channels {
            return Err(OpusError::CoderParameter);
        }
        if !self.has_copy(packet) {
            return Ok(false);
        }
        let toc = packet.toc;
        let milliseconds = toc.frame_samples() as usize / 48;
        let first = packet.frames().first().copied().unwrap_or_default();
        let coded = 1 + usize::from(toc.is_stereo());
        let rate = silk_rate(toc);
        let mut dec = RangeDecoder::new(first);
        let before = self.silk.clone();
        let layer = if conceal {
            Layer::Redundant
        } else {
            Layer::RedundantOnly
        };
        let decoded = self.silk.decode(&mut dec, rate, milliseconds, coded, layer);
        let Ok(signals) = decoded else {
            self.silk = before;
            return Ok(false);
        };
        let mut frame = [vec![], vec![]];
        self.resample(rate, signals, &mut frame);
        if conceal && self.mode == Some(Mode::Hybrid) {
            self.conceal_celt(&mut frame)?;
        }
        self.final_range = None;
        self.warmed = false;
        append(output, frame);
        Ok(true)
    }

    /// Appends a plausible continuation in place of `samples` lost samples per
    /// channel, a multiple of 2.5 ms up to 120 ms. Zero samples change nothing.
    pub fn conceal(&mut self, samples: usize, output: &mut [Vec<f32>]) -> Result<(), OpusError> {
        if output.len() != self.channels || !samples.is_multiple_of(FADE) || samples > MAX_SAMPLES {
            return Err(OpusError::CoderParameter);
        }
        if samples == 0 {
            return Ok(());
        }
        self.final_range = None;
        let frame = self.continuation(samples)?;
        append(output, frame);
        Ok(())
    }

    fn continuation(&mut self, samples: usize) -> Result<Frame, OpusError> {
        self.warmed = false;
        let mut frame = [vec![], vec![]];
        if matches!(self.mode, Some(Mode::Silk | Mode::Hybrid)) {
            if let Some((rate, signals)) = self.silk.conceal(samples) {
                self.resample(rate, signals, &mut frame);
            }
        }
        frame.iter_mut().for_each(|c| c.resize(samples, 0.0));
        if matches!(self.mode, Some(Mode::Celt | Mode::Hybrid)) {
            self.conceal_celt(&mut frame)?;
        }
        Ok(frame)
    }

    /// Adds a continuation of the CELT signal to a whole frame.
    fn conceal_celt(&mut self, frame: &mut Frame) -> Result<(), OpusError> {
        let samples = frame[0].len();
        for start in (0..samples).step_by(CELT_FRAME) {
            let n = CELT_FRAME.min(samples - start);
            let mut out = vec![0.0; n * self.channels];
            self.celt.conceal(&mut out)?;
            for (c, y) in frame.iter_mut().enumerate().take(self.channels) {
                let x = out.iter().skip(c).step_by(self.channels);
                for (y, x) in y[start..].iter_mut().zip(x) {
                    *y += x;
                }
            }
        }
        Ok(())
    }

    /// Fits coded channels to outputs and converts them to 48 kHz.
    fn resample(&mut self, rate: Rate, mut signals: Vec<Vec<f32>>, output: &mut Frame) {
        if self.channels == 1 && signals.len() == 2 {
            let right = signals.pop().unwrap_or_default();
            for (a, b) in signals[0].iter_mut().zip(right) {
                *a = 0.5 * (*a + b);
            }
        }
        if self.resamplers.as_ref().is_none_or(|r| r.0 != rate) {
            let new = Resampler::new(rate);
            self.resamplers = Some((rate, [new.clone(), new]));
        }
        if let Some((_, resamplers)) = &mut self.resamplers {
            let outputs = resamplers.iter_mut().zip(output).take(self.channels);
            for (c, (r, out)) in outputs.enumerate() {
                r.process(&signals[c.min(signals.len() - 1)], out);
            }
        }
    }
}

fn append(output: &mut [Vec<f32>], frame: Frame) {
    for (out, frame) in output.iter_mut().zip(frame) {
        out.extend(frame);
    }
}

fn silk_rate(toc: Toc) -> Rate {
    match toc.bandwidth() {
        Bandwidth::Narrow => Rate::Nb,
        Bandwidth::Medium => Rate::Mb,
        _ => Rate::Wb,
    }
}

/// Looks for a redundant CELT frame after the SILK part of a frame of `len`
/// bytes (section 4.5.1). Returns whether it belongs to the beginning and its
/// size, and cuts it off from `dec`.
fn find_redundancy(
    dec: &mut RangeDecoder<'_>,
    mode: Mode,
    len: usize,
) -> Result<Option<(bool, usize)>, OpusError> {
    let hybrid = mode == Mode::Hybrid;
    let needed = if hybrid { 37 } else { 17 };
    if dec.tell() + needed > 8 * len as u32 || (hybrid && !dec.bit_logp(12)?) {
        return Ok(None);
    }
    let beginning = dec.bit_logp(1)?;
    let size = if hybrid {
        2 + dec.uint(256)? as usize
    } else {
        len - dec.tell().div_ceil(8) as usize
    };
    let main = len.checked_sub(size).ok_or(OpusError::Corrupt)?;
    if 8 * (main as u32) < dec.tell() {
        return Err(OpusError::Corrupt);
    }
    dec.truncate(main)?;
    Ok(Some((beginning, size)))
}

/// Decoder for all streams of an `OpusHead`, with channel mapping, output gain
/// and pre-skip applied.
#[derive(Debug, Clone)]
pub struct StreamDecoder {
    head: OpusHead,
    streams: Vec<Decoder>,
    routes: Vec<(usize, usize, f32)>,
    /// Samples per channel still to be dropped.
    skip: usize,
    /// Decoded channels, kept for their memory.
    decoded: Vec<Vec<f32>>,
}

impl StreamDecoder {
    /// Fails if `head` breaks a rule of its mapping family, or if the family is
    /// unknown (RFC 8486 section 5.2).
    pub fn new(head: OpusHead) -> Result<Self, OpusError> {
        let skip = usize::from(head.pre_skip);
        let mut decoder = Self::untrimmed(head)?;
        decoder.skip = skip;
        Ok(decoder)
    }

    /// Like `new`, for a caller that drops the pre-skip itself.
    pub fn untrimmed(head: OpusHead) -> Result<Self, OpusError> {
        head.validate()?;
        let streams = (0..head.streams)
            .map(|i| Decoder::new(1 + usize::from(i < head.coupled_streams)))
            .collect::<Result<_, _>>()?;
        let gain = 10f32.powf(head.output_gain_db() / 20.0);
        let mut routes = routes(&head.mapping, usize::from(head.channels));
        routes.iter_mut().for_each(|route| route.2 *= gain);
        let decoded = usize::from(head.streams) + usize::from(head.coupled_streams);
        Ok(Self {
            streams,
            routes,
            skip: 0,
            decoded: vec![Vec::new(); decoded],
            head,
        })
    }

    pub fn channels(&self) -> usize {
        usize::from(self.head.channels)
    }

    /// Forgets all history for a seek. `skip` samples per channel are dropped
    /// from what follows, so that the decoder can converge (RFC 7845 section
    /// 4.6 recommends 80 ms).
    pub fn seek(&mut self, skip: usize) {
        self.streams.iter_mut().for_each(Decoder::reset);
        self.skip = skip;
    }

    /// See `CeltDecoder::set_phase_inversion`. For all streams.
    pub fn set_phase_inversion(&mut self, on: bool) {
        for decoder in self.streams.iter_mut().filter(|d| d.channels == 2) {
            decoder.set_phase_inversion(on);
        }
    }

    /// Frames of all streams concealed so far because they were damaged.
    pub fn damaged_frames(&self) -> u64 {
        self.streams.iter().map(Decoder::damaged_frames).sum()
    }

    /// Decodes one packet to interleaved samples with a nominal range of -1 to
    /// 1, not clipped. If the packet is malformed nothing changes.
    pub fn decode(&mut self, data: &[u8]) -> Result<Vec<f32>, OpusError> {
        let mut output = Vec::new();
        self.decode_into(&self.split(data)?, &mut output)?;
        Ok(output)
    }

    /// Splits a packet into one for each stream.
    pub fn split<'a>(&self, data: &'a [u8]) -> Result<Vec<Packet<'a>>, OpusError> {
        split_multistream(data, self.head.streams)
    }

    /// Like `decode` for a packet from `split`, but appends to `output`.
    pub fn decode_into(
        &mut self,
        packets: &[Packet<'_>],
        output: &mut Vec<f32>,
    ) -> Result<(), OpusError> {
        self.check(packets)?;
        self.run(output, |i, decoder, decoded| {
            decoder.decode(&packets[i], decoded)
        })
    }

    fn check(&self, packets: &[Packet<'_>]) -> Result<(), OpusError> {
        if packets.len() != self.streams.len() {
            return Err(OpusError::CoderParameter);
        }
        Ok(())
    }

    /// Replaces a lost packet of `samples` samples per channel at 48 kHz.
    pub fn conceal(&mut self, samples: usize) -> Result<Vec<f32>, OpusError> {
        let mut output = Vec::new();
        self.conceal_into(samples, &mut output)?;
        Ok(output)
    }

    /// Like `conceal`, but appends to `output`.
    pub fn conceal_into(&mut self, samples: usize, output: &mut Vec<f32>) -> Result<(), OpusError> {
        self.run(output, |_, decoder, decoded| {
            decoder.conceal(samples, decoded)
        })
    }

    /// Like `conceal_into` for a loss just before the packet `next`, which must
    /// be decoded next. Its low-rate copies fill the end of the loss.
    pub fn recover_into(
        &mut self,
        next: &[Packet<'_>],
        samples: usize,
        output: &mut Vec<f32>,
    ) -> Result<(), OpusError> {
        self.check(next)?;
        self.run(output, |i, decoder, decoded| {
            // Streams may differ in frame size, but not in what was lost.
            match samples.checked_sub(next[i].toc.frame_samples() as usize) {
                Some(before) => {
                    decoder.conceal(before, decoded)?;
                    decoder.recover(&next[i], decoded)
                }
                None => decoder.conceal(samples, decoded),
            }
        })
    }

    /// Like `recover_into`, but nothing is made up. A stream without a low-rate
    /// copy is silent and keeps its state, as if it had not been asked. Returns
    /// how many samples at the end some copy covers.
    pub fn recover_copies_into(
        &mut self,
        next: &[Packet<'_>],
        samples: usize,
        output: &mut Vec<f32>,
    ) -> Result<usize, OpusError> {
        self.check(next)?;
        let mut covered = 0;
        self.run(output, |i, decoder, decoded| {
            let frame = next[i].toc.frame_samples() as usize;
            if let Some(before) = samples.checked_sub(frame) {
                decoded.iter_mut().for_each(|c| c.resize(before, 0.0));
                if decoder.recover_copy(&next[i], false, decoded)? {
                    covered = covered.max(frame);
                }
            }
            decoded.iter_mut().for_each(|c| c.resize(samples, 0.0));
            Ok(())
        })?;
        Ok(covered)
    }

    fn run(
        &mut self,
        output: &mut Vec<f32>,
        mut step: impl FnMut(usize, &mut Decoder, &mut [Vec<f32>]) -> Result<(), OpusError>,
    ) -> Result<(), OpusError> {
        self.decoded.iter_mut().for_each(Vec::clear);
        // Coupled streams come first and take two decoded channels each.
        let mut rest = &mut self.decoded[..];
        for (i, decoder) in self.streams.iter_mut().enumerate() {
            let (own, others) = rest.split_at_mut(decoder.channels);
            step(i, decoder, own)?;
            rest = others;
        }
        let samples = self.decoded.first().map_or(0, Vec::len);
        let drop = self.skip.min(samples);
        self.skip -= drop;
        let channels = usize::from(self.head.channels);
        let start = output.len();
        output.resize(start + (samples - drop) * channels, 0.0);
        for &(c, i, gain) in &self.routes {
            let to = output[start..].iter_mut().skip(c).step_by(channels);
            for (y, x) in to.zip(&self.decoded[i][drop..]) {
                *y += gain * x;
            }
        }
        Ok(())
    }
}

/// Output channel, decoded channel and weight of each nonzero connection.
fn routes(mapping: &ChannelMapping, channels: usize) -> Vec<(usize, usize, f32)> {
    match mapping {
        ChannelMapping::Table(table) => table
            .iter()
            .enumerate()
            .filter(|(_, &i)| i != 255)
            .map(|(c, &i)| (c, usize::from(i), 1.0))
            .collect(),
        ChannelMapping::Demixing(matrix) => matrix
            .iter()
            .enumerate()
            .filter(|(_, &w)| w != 0)
            .map(|(at, &w)| (at % channels, at / channels, f32::from(w) / 32768.0))
            .collect(),
        ChannelMapping::Unknown => Vec::new(),
    }
}

#[cfg(test)]
#[path = "decoder_tests.rs"]
mod stream_tests;

#[cfg(test)]
mod tests {
    use super::super::celt::Random;
    use super::*;

    /// A one-frame packet with arbitrary contents.
    fn packet(config: u8, stereo: bool, seed: u32, len: usize) -> Vec<u8> {
        let mut state = seed;
        let mut data = vec![config << 3 | u8::from(stereo) << 2];
        data.extend((0..len).map(|_| {
            state = state.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
            (state >> 24) as u8
        }));
        data
    }

    fn head(family: u8, channels: u8, extra: &[u8], skip: u16, gain: i16) -> OpusHead {
        let mut h = b"OpusHead\x01".to_vec();
        h.push(channels);
        h.extend(skip.to_le_bytes());
        h.extend(48_000u32.to_le_bytes());
        h.extend(gain.to_le_bytes());
        h.push(family);
        h.extend(extra);
        OpusHead::parse(&h).unwrap()
    }

    #[test]
    fn every_configuration_gives_its_duration() {
        for config in 0..32 {
            for stereo in [false, true] {
                for channels in [1, 2] {
                    let mut d = Decoder::new(channels).unwrap();
                    let data = packet(config, stereo, u32::from(config), 90);
                    let p = Packet::parse(&data).unwrap();
                    let mut out = vec![Vec::new(); channels];
                    d.decode(&p, &mut out).unwrap();
                    d.conceal(480, &mut out).unwrap();
                    d.recover(&p, &mut out).unwrap();
                    for c in out {
                        assert_eq!(c.len(), 2 * p.samples() as usize + 480);
                        assert!(c.iter().all(|x| x.is_finite()));
                    }
                }
            }
        }
    }

    #[test]
    fn malformed_packets_change_nothing() {
        let good = packet(9, false, 3, 60);
        let mut a = StreamDecoder::new(head(0, 1, &[], 100, 0)).unwrap();
        let mut b = a.clone();
        assert!(a.decode(&[]).is_err());
        assert!(a.decode(&[9 << 3 | 1, 1, 2]).is_ok() == b.decode(&[9 << 3 | 1, 1, 2]).is_ok());
        assert!(a.decode(&[9 << 3 | 1, 1, 2, 3]).is_err());
        assert_eq!(a.decode(&good), b.decode(&good));
    }

    #[test]
    fn arbitrary_mode_changes_and_losses_stay_finite() {
        // Independent streams, in parallel because debug builds are slow.
        std::thread::scope(|scope| {
            for stream in 0..8 {
                scope.spawn(move || arbitrary_stream(stream));
            }
        });
    }

    fn arbitrary_stream(stream: u64) {
        let mut random = Random::new(stream);
        let channels = 1 + stream as usize % 2;
        let mut d = Decoder::new(channels).unwrap();
        for i in 0..750 {
            let mut out = vec![Vec::new(); channels];
            let len = [1, 2, 10, 60, 300][random.below(5)];
            let data = packet(random.below(32) as u8, random.below(2) == 0, i, len);
            let p = Packet::parse(&data).unwrap();
            let mut want = p.samples() as usize;
            match random.below(8) {
                0 => d.conceal(want, &mut out).unwrap(),
                1 => {
                    d.recover(&p, &mut out).unwrap();
                    d.decode(&p, &mut out).unwrap();
                    want *= 2;
                }
                _ => d.decode(&p, &mut out).unwrap(),
            }
            for c in out {
                assert_eq!(c.len(), want);
                assert!(c.iter().all(|x| x.is_finite()));
            }
        }
    }

    #[test]
    fn gain_skip_and_mapping() {
        let data = packet(9, false, 5, 60);
        let mut plain = StreamDecoder::new(head(0, 1, &[], 0, 0)).unwrap();
        let want = plain.decode(&data).unwrap();
        assert_eq!(want.len(), 960);

        // 6.0206 dB doubles the signal, and 312 samples are dropped once.
        let mut d = StreamDecoder::new(head(0, 1, &[], 312, 1541)).unwrap();
        let got = d.decode(&data).unwrap();
        assert_eq!(got.len(), 648);
        for (a, b) in got.iter().zip(&want[312..]) {
            assert!((a - 2.0 * b).abs() < 1e-3 * b.abs() + 1e-9);
        }
        assert_eq!(d.decode(&data).unwrap().len(), 960);

        // One mono stream to outputs 0 and 2, silence on output 1.
        let mut d = StreamDecoder::new(head(255, 3, &[1, 0, 0, 255, 0], 0, 0)).unwrap();
        let got = d.decode(&data).unwrap();
        for (frame, x) in got.chunks(3).zip(&want) {
            assert_eq!(frame, [*x, 0.0, *x]);
        }
    }

    #[test]
    fn demixing_matrix_is_column_major() {
        let m = ChannelMapping::Demixing(vec![1, 2, 3, 0, 16384, 6]);
        let got = routes(&m, 3);
        assert_eq!(got.len(), 5);
        assert_eq!(got[2], (2, 0, 3.0 / 32768.0));
        assert_eq!(got[3], (1, 1, 0.5));
    }

    #[test]
    fn empty_frames_are_concealed() {
        let mut d = Decoder::new(1).unwrap();
        let mut out = [Vec::new()];
        let good = packet(9, false, 11, 80);
        d.decode(&Packet::parse(&good).unwrap(), &mut out).unwrap();
        d.decode(&Packet::parse(&[9 << 3]).unwrap(), &mut out)
            .unwrap();
        assert_eq!(out[0].len(), 1920);
        assert_eq!(d.final_range(), Some(0));
    }

    #[test]
    fn long_loss_fades_to_silence() {
        let mut d = Decoder::new(2).unwrap();
        let mut out = [Vec::new(), Vec::new()];
        // Concealment before any audio is silent.
        d.conceal(960, &mut out).unwrap();
        assert!(out[0].iter().all(|&x| x == 0.0));
        for config in [9, 15, 31] {
            for seed in 0..8 {
                let data = packet(config, true, seed, 120);
                d.decode(&Packet::parse(&data).unwrap(), &mut out).unwrap();
            }
            for _ in 0..50 {
                d.conceal(960, &mut out).unwrap();
            }
            for c in &out {
                assert!(c[c.len() - 960..].iter().all(|x| x.abs() < 1e-3));
            }
        }
        assert!(d.conceal(100, &mut out).is_err());
        assert!(d.conceal(6000, &mut out).is_err());
    }
}
