//! Fills the buffers of a sound device from an `AudioPipeline` and tells what
//! is heard. The device itself, threads and real time belong to the caller.

use super::clock::{AudioClock, ClockReading};
use super::pcm::{fade_in, fade_out, FADE};
use super::pipeline::{
    AudioPipeline, EncodedPacket, Epoch, PipelineError, PipelineTrackError, SeekPlan,
};
use super::timeline::Arrival;
use super::track::OpusTrack;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerState {
    /// Waits for enough audio to start or to go on after an underrun.
    Buffering,
    Playing,
    Paused,
    /// Everything has been heard.
    Ended,
}

/// Contents of a filled buffer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rendered {
    /// Frames of the track.
    pub frames: usize,
    /// Silent frames that belong to no position.
    pub filler: usize,
}

#[derive(Debug, Clone)]
pub struct Player {
    pipeline: AudioPipeline,
    clock: AudioClock,
    /// Frames to collect before playback starts or goes on.
    level: u64,
    buffering: bool,
    /// The pipeline has refused a packet, so waiting for more is pointless.
    full: bool,
    paused: bool,
    /// The last frames were audio, so a stop needs a fade.
    sounding: bool,
    /// The next frames follow an interruption.
    interrupted: bool,
    underruns: u64,
}

impl Player {
    /// Playback starts, and goes on after an underrun, once `level` frames are
    /// queued, the stream is complete or the pipeline is full.
    pub fn new(pipeline: AudioPipeline, level: u64) -> Self {
        Self {
            pipeline,
            clock: AudioClock::new(0),
            level: level.max(1),
            buffering: true,
            full: false,
            paused: false,
            sounding: false,
            interrupted: false,
            underruns: 0,
        }
    }

    pub fn pipeline(&self) -> &AudioPipeline {
        &self.pipeline
    }

    /// How often audio ran out before the end.
    pub fn underruns(&self) -> u64 {
        self.underruns
    }

    /// See `AudioPipeline::push`.
    pub fn push(
        &mut self,
        epoch: Epoch,
        packet: &EncodedPacket<'_>,
    ) -> Result<Arrival, PipelineError> {
        let result = self.pipeline.push(epoch, packet);
        self.full |= result == Err(PipelineError::Full);
        result
    }

    /// See `AudioPipeline::finish`.
    pub fn finish(&mut self, epoch: Epoch) -> Result<(), PipelineError> {
        let result = self.pipeline.finish(epoch);
        self.full |= result == Err(PipelineError::Full);
        result
    }

    /// See `AudioPipeline::discontinuity`.
    pub fn discontinuity(&mut self) -> Result<Epoch, PipelineError> {
        // Going on after the end is a new start and no underrun.
        self.buffering |= self.pipeline.is_drained();
        self.pipeline.discontinuity()
    }

    /// See `AudioPipeline::append_track`.
    pub fn append_track(&mut self, track: OpusTrack) -> Result<Epoch, PipelineTrackError> {
        self.buffering |= self.pipeline.is_drained();
        self.pipeline.append_track(track)
    }

    /// See `AudioPipeline::replace_track`. The device is treated as for `seek`.
    pub fn replace_track(
        &mut self,
        track: OpusTrack,
        stale: u64,
    ) -> Result<Epoch, PipelineTrackError> {
        let epoch = self.pipeline.replace_track(track)?;
        self.restart(0, stale);
        Ok(epoch)
    }

    /// See `AudioPipeline::seek`. The caller empties the device, whose count of
    /// consumed frames starts again from zero. `stale` is the number of old
    /// frames that it will still play.
    pub fn seek(&mut self, target_ns: i64, stale: u64) -> Result<SeekPlan, PipelineError> {
        let plan = self.pipeline.seek(target_ns)?;
        self.restart(plan.target, stale);
        Ok(plan)
    }

    fn restart(&mut self, position: i64, stale: u64) {
        self.clock.flush(position);
        self.clock.write(None, stale);
        self.buffering = true;
        self.full = false;
        self.sounding = false;
        self.interrupted = false;
    }

    /// See `AudioPipeline::set_volume`.
    pub fn set_volume(&mut self, volume: f32) {
        self.pipeline.set_volume(volume);
    }

    /// See `AudioPipeline::cancel`.
    pub fn cancel(&mut self) {
        self.pipeline.cancel();
    }

    /// Lets `render` give silence while the device keeps running. The position
    /// stops when the frames before the pause have been heard.
    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    /// The device itself stops, with frames in it that will be heard later.
    /// Can be combined with `pause`.
    pub fn suspend_device(&mut self, now_ns: i64) {
        self.clock.pause(now_ns);
    }

    pub fn resume_device(&mut self, now_ns: i64) {
        self.clock.resume(now_ns);
    }

    /// See `AudioClock::set_latency`.
    pub fn set_latency(&mut self, frames: u64) {
        self.clock.set_latency(frames);
    }

    /// See `AudioClock::report`.
    pub fn report(&mut self, consumed: u64, now_ns: i64) {
        self.clock.report(consumed, now_ns);
    }

    /// What is heard at `now_ns`. If the device may have run empty, a call right
    /// after `render` tells the clock when it goes on (see `AudioClock`).
    pub fn clock(&mut self, now_ns: i64) -> ClockReading {
        self.clock.read(now_ns)
    }

    pub fn state(&mut self, now_ns: i64) -> PlayerState {
        if self.pipeline.is_drained() && !self.clock.has_audio(now_ns) {
            PlayerState::Ended
        } else if self.paused || self.clock.is_paused() {
            PlayerState::Paused
        } else if self.buffering && !self.is_ready() {
            PlayerState::Buffering
        } else {
            PlayerState::Playing
        }
    }

    fn is_ready(&self) -> bool {
        self.full || self.pipeline.is_finished() || self.pipeline.available() >= self.level
    }

    /// Fills `output`, whole frames that the device will play next. What is
    /// missing becomes silence.
    pub fn render(&mut self, output: &mut [f32]) -> Rendered {
        let channels = self.pipeline.channels();
        let total = output.len() / channels;
        if total == 0 {
            return Rendered::default();
        }
        self.buffering &= self.paused || !self.is_ready();
        let active = !self.paused && !self.buffering;
        let wanted = if active {
            total
        } else if self.sounding {
            // The last frames before a pause.
            total.min(FADE)
        } else {
            0
        };
        let mut done = 0;
        while done < wanted {
            let part = &mut output[done * channels..wanted * channels];
            let Some(chunk) = self.pipeline.read(part) else {
                break;
            };
            if std::mem::take(&mut self.interrupted) {
                fade_in(&mut part[..chunk.frames * channels], channels);
            }
            self.clock.write(Some(chunk.position), chunk.frames as u64);
            self.full = false;
            done += chunk.frames;
        }
        let (audio, silence) = output.split_at_mut(done * channels);
        silence.fill(0.0);
        self.clock.write(None, (total - done) as u64);

        let ran_out = active && done < total && !self.pipeline.is_drained();
        if ran_out {
            self.buffering = true;
            self.underruns += 1;
        }
        if ran_out || !active {
            fade_out(audio, channels);
            self.interrupted |= self.sounding || done > 0;
            self.sounding = false;
        } else {
            self.sounding = done > 0;
        }
        Rendered {
            frames: done,
            filler: total - done,
        }
    }
}

#[cfg(test)]
#[path = "player_tests.rs"]
mod tests;
