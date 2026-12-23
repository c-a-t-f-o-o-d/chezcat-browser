//! One CELT frame, from entropy decoding to samples.

use super::super::{OpusError, RangeDecoder};
use super::alloc::{allocate, caps, decode_boosts, decode_trim};
use super::bands::{decode_shapes, fill_collapsed, Plan, Shapes, Spread};
use super::energy::{
    decode_coarse_energy, decode_final_energy, decode_fine_energy, denormalize, Energy,
};
use super::tf::decode_tf;
use super::{FrameConfig, FramePrefix, FrameSize, Synthesis, BANDS};

/// Energy history of a band that was not coded or was silent.
const SILENT: f32 = -28.0;
const SHAPES: Shapes = [[0.0; 960]; 2];

/// Decoder state that continues from frame to frame.
#[derive(Debug, Clone)]
struct History {
    /// Reference for coarse energy prediction.
    energy: Energy,
    /// Energies of the last two frames, newest first, for collapse repair.
    recent: [Energy; 2],
    seed: u32,
}

impl Default for History {
    fn default() -> Self {
        Self {
            energy: [[0.0; BANDS]; 2],
            recent: [[[SILENT; BANDS]; 2]; 2],
            seed: 0,
        }
    }
}

impl History {
    /// Records the energies of a finished frame.
    fn finish(&mut self, config: &FrameConfig, transient: bool) {
        if config.channels == 1 {
            self.energy[1] = self.energy[0];
        }
        if transient {
            for (old, new) in self.recent[0].iter_mut().zip(&self.energy) {
                for (old, &new) in old.iter_mut().zip(new) {
                    *old = old.min(new);
                }
            }
        } else {
            self.recent[1] = self.recent[0];
            self.recent[0] = self.energy;
        }
        for c in 0..2 {
            for band in (0..BANDS).filter(|b| !config.coded_bands().contains(b)) {
                self.energy[c][band] = 0.0;
                self.recent[0][c][band] = SILENT;
                self.recent[1][c][band] = SILENT;
            }
        }
    }
}

/// CELT decoder with a fixed number of output channels, 1 or 2.
#[derive(Debug, Clone)]
pub struct CeltDecoder {
    channels: usize,
    history: History,
    synthesis: Synthesis,
    inversion: bool,
}

impl CeltDecoder {
    pub fn new(channels: usize) -> Result<Self, OpusError> {
        Ok(Self {
            channels,
            history: History::default(),
            synthesis: Synthesis::new(channels)?,
            inversion: channels == 2,
        })
    }

    /// See `Synthesis::reset` for when this applies.
    pub fn reset(&mut self) {
        self.history = History::default();
        self.synthesis.reset();
    }

    /// Whether intensity stereo may invert the phase of the right channel. Off
    /// is better if the output will be mixed down to mono (RFC 8251 section
    /// 10).
    pub fn set_phase_inversion(&mut self, on: bool) {
        self.inversion = on;
    }

    /// Decodes one frame to interleaved samples with a nominal range of -1 to
    /// one. `bytes` is the size of the frame that `dec` reads, including any
    /// SILK part before. On error the history is unchanged.
    pub fn decode(
        &mut self,
        dec: &mut RangeDecoder<'_>,
        config: &FrameConfig,
        bytes: usize,
        output: &mut [f32],
    ) -> Result<(), OpusError> {
        let total = 8 * bytes as u32;
        let prefix = FramePrefix::decode(dec, config, bytes)?;
        if prefix.silence {
            return self.silence(config, dec.final_range(), output);
        }
        let mut history = self.history.clone();
        let energy = &mut history.energy;
        if config.channels == 1 {
            let [first, second] = energy;
            for (a, b) in first.iter_mut().zip(second) {
                *a = a.max(*b);
            }
        }
        decode_coarse_energy(dec, config, prefix.intra, total, energy)?;
        let (_, tf) = decode_tf(dec, config, prefix.transient, total)?;
        let spread = Spread::decode(dec, total);
        let (boosts, boosted) = decode_boosts(dec, config, 8 * total, &caps(config))?;
        let trim = decode_trim(dec, 8 * total, boosted);

        let left = 8 * total as i32 - dec.tell_frac() as i32 - 1;
        let lm = config.size.lm() as i32;
        let repair = prefix.transient && lm >= 2 && left >= 8 * (lm + 2);
        let reserve = 8 * i32::from(repair);
        let allocation = allocate(dec, config, &boosts, trim, (left - reserve).max(0))?;
        let offsets = decode_fine_energy(dec, config, &allocation.fine)?;
        add(energy, &offsets);

        let mut shapes = SHAPES;
        let plan = Plan {
            config,
            transient: prefix.transient,
            spread,
            tf: &tf,
            allocation: &allocation,
            total: 8 * total as i32 - reserve,
            inversion: self.inversion,
        };
        let masks = decode_shapes(dec, &plan, &mut history.seed, &mut shapes)?;
        let repair = repair && dec.raw_bits(1)? == 1;
        let mut offsets = [[0.0; BANDS]; 2];
        decode_final_energy(
            dec,
            config,
            &allocation.fine,
            &allocation.priority,
            total.saturating_sub(dec.tell()),
            &mut offsets,
        )?;
        add(energy, &offsets);
        if dec.is_corrupt() || dec.tell() > total {
            return Err(OpusError::Corrupt);
        }
        if repair {
            let [new, old] = &history.recent;
            fill_collapsed(
                config,
                &allocation,
                &masks,
                energy,
                [new, old],
                history.seed,
                &mut shapes,
            );
        }

        let n = config.size.samples();
        let mut spectra = SHAPES;
        for c in 0..config.channels {
            denormalize(config, &shapes[c], &energy[c], &mut spectra[c][..n]);
        }
        let [a, b] = &mut spectra;
        if self.channels < config.channels {
            for (a, b) in a.iter_mut().zip(&*b) {
                *a = 0.5 * (*a + b);
            }
        }
        let spectra = [&a[..n], &b[..n]];
        self.synthesis.process(
            config.size,
            prefix.transient,
            &spectra[..self.channels.min(config.channels)],
            prefix.post_filter,
            output,
        )?;
        history.finish(config, prefix.transient);
        history.seed = dec.final_range();
        self.history = history;
        Ok(())
    }

    /// A frame without energy, which lets the previous one ring out.
    fn silence(
        &mut self,
        config: &FrameConfig,
        seed: u32,
        output: &mut [f32],
    ) -> Result<(), OpusError> {
        let n = config.size.samples();
        self.synthesis
            .process(config.size, false, &[&SHAPES[0][..n]], None, output)?;
        for energy in &mut self.history.energy {
            energy[config.coded_bands()].fill(SILENT);
        }
        self.history.finish(config, false);
        self.history.seed = seed;
        Ok(())
    }

    /// Writes a plausible continuation in place of `output.len()` lost samples,
    /// a multiple of 2.5 ms up to 20 ms.
    pub fn conceal(&mut self, output: &mut [f32]) -> Result<(), OpusError> {
        self.synthesis.conceal(output)
    }

    /// Ends the CELT signal with 2.5 ms that contain only its overlap.
    pub fn release(&mut self, output: &mut [f32]) -> Result<(), OpusError> {
        let config = FrameConfig {
            size: FrameSize::Ms2_5,
            channels: self.channels,
            start: 0,
            end: BANDS,
        };
        self.silence(&config, self.history.seed, output)
    }
}

fn add(energy: &mut Energy, offsets: &Energy) {
    for (energy, offsets) in energy.iter_mut().zip(offsets) {
        for (e, o) in energy.iter_mut().zip(offsets) {
            *e += o;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Prefix {
        seed: usize,
        bytes: usize,
        size: FrameSize,
        channels: usize,
        end: usize,
        /// Post-filter, transient, intra.
        flags: [bool; 3],
        /// Residuals by band, then channel.
        residuals: &'static [i8],
        select: bool,
        tf: &'static [i8],
        spread: Spread,
        /// Whole tell, fractional tell and range after the header, the coarse
        /// energy, the time-frequency changes and the spread.
        states: [(u32, u32, u32); 4],
    }

    const PREFIXES: [Prefix; 4] = [
        Prefix {
            seed: 23,
            bytes: 6,
            size: FrameSize::Ms2_5,
            channels: 1,
            end: 13,
            flags: [false; 3],
            residuals: &[0, 2, -1, 0, -1, -1, 0, 0, 0, 0, 1, 1, 0],
            select: false,
            tf: &[0, 0, 0, 0, 0, 0, 0, 0, 0, -1, -1, -1, -1],
            spread: Spread::Normal,
            states: [
                (3, 18, 939_495_424),
                (30, 233, 125_464_080),
                (35, 278, 663_604_766),
                (36, 283, 435_490_608),
            ],
        },
        Prefix {
            seed: 112,
            bytes: 70,
            size: FrameSize::Ms20,
            channels: 2,
            end: 21,
            flags: [false, true, false],
            residuals: &[
                0, -1, 1, 0, -2, 0, 0, 0, 0, 0, 1, 1, 0, -1, -1, 0, 0, 0, 2, 0, 0, 0, 0, 1, 0, -1,
                0, 0, 0, 0, 1, 0, 0, -2, 0, 1, 0, 0, -1, 0, 1, 1,
            ],
            select: true,
            tf: &[
                -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
            ],
            spread: Spread::Normal,
            states: [
                (6, 42, 117_436_928),
                (77, 611, 213_427_830),
                (86, 681, 125_237_766),
                (86, 686, 82_187_280),
            ],
        },
        Prefix {
            seed: 106,
            bytes: 3,
            size: FrameSize::Ms10,
            channels: 1,
            end: 21,
            flags: [false, false, true],
            residuals: &[
                -3, 1, 1, -1, -1, 0, 1, 0, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1,
            ],
            select: false,
            tf: &[0; 21],
            spread: Spread::Normal,
            states: [
                (6, 42, 117_436_928),
                (24, 185, 31_716_716),
                (24, 185, 31_716_716),
                (24, 185, 31_716_716),
            ],
        },
        Prefix {
            seed: 180,
            bytes: 14,
            size: FrameSize::Ms5,
            channels: 1,
            end: 17,
            flags: [true, true, false],
            residuals: &[-2, -2, -1, 1, -2, 0, -2, 1, 1, -1, 0, 0, 0, 2, 0, 0, 0],
            select: false,
            tf: &[1; 17],
            spread: Spread::None,
            states: [
                (18, 143, 9_786_411),
                (57, 453, 23_091_712),
                (59, 468, 1_578_694_549),
                (61, 486, 345_339_449),
            ],
        },
    ];

    #[test]
    fn specified_prefixes() {
        for p in PREFIXES {
            let data: Vec<u8> = (0..p.bytes).map(|j| (p.seed + 73 * j) as u8).collect();
            let total = 8 * p.bytes as u32;
            let config = FrameConfig {
                size: p.size,
                channels: p.channels,
                start: 0,
                end: p.end,
            };
            let state = |d: &RangeDecoder<'_>| (d.tell(), d.tell_frac(), d.final_range());
            let mut dec = RangeDecoder::new(&data);
            let prefix = FramePrefix::decode(&mut dec, &config, p.bytes).unwrap();
            let flags = [prefix.post_filter.is_some(), prefix.transient, prefix.intra];
            assert_eq!(flags, p.flags);
            assert_eq!(state(&dec), p.states[0], "header of {}", p.seed);

            let mut energy = [[0.0; BANDS]; 2];
            decode_coarse_energy(&mut dec, &config, prefix.intra, total, &mut energy).unwrap();
            assert_eq!(state(&dec), p.states[1], "energy of {}", p.seed);
            // Undo the prediction across bands to see the residuals.
            let beta = if prefix.intra {
                4915.0
            } else {
                [30147.0, 22282.0, 12124.0, 6554.0][p.size.lm() as usize]
            } / 32768.0;
            for (c, energy) in energy.iter().enumerate().take(p.channels) {
                let mut across = 0.0;
                for (band, energy) in energy.iter().enumerate().take(p.end) {
                    let r = f32::from(p.residuals[band * p.channels + c]);
                    assert!((energy - across - r).abs() < 1e-4);
                    across += (1.0 - beta) * r;
                }
            }

            let (select, tf) = decode_tf(&mut dec, &config, prefix.transient, total).unwrap();
            assert_eq!((select, &tf[..p.end]), (p.select, p.tf));
            assert_eq!(state(&dec), p.states[2], "changes of {}", p.seed);
            assert_eq!(Spread::decode(&mut dec, total), p.spread);
            assert_eq!(state(&dec), p.states[3], "spread of {}", p.seed);
        }
    }
}
