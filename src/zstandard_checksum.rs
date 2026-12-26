#![allow(dead_code)] // Not connected to the HTTP connection yet.

use super::little;
use std::num::Wrapping as W;

// The frame checksum is the low word of XXH64 with a zero seed.
const A: W<u64> = W(0x9e3779b185ebca87);
const B: W<u64> = W(0xc2b2ae3d27d4eb4f);
const C: W<u64> = W(0x165667b19e3779f9);
const D: W<u64> = W(0x85ebca77c2b2ae63);
const E: W<u64> = W(0x27d4eb2f165667c5);

fn mix(acc: W<u64>, word: W<u64>) -> W<u64> {
    W((acc + word * B).0.rotate_left(31)) * A
}

pub(super) struct Checksum {
    lanes: [W<u64>; 4],
    pending: [u8; 32],
    len: u64,
}

impl Default for Checksum {
    fn default() -> Self {
        Self { lanes: [A + B, B, W(0), -A], pending: [0; 32], len: 0 }
    }
}

impl Checksum {
    pub(super) fn update(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let pos = (self.len % 32) as usize;
            let count = (32 - pos).min(bytes.len());
            self.pending[pos..pos + count].copy_from_slice(&bytes[..count]);
            bytes = &bytes[count..];
            self.len = self.len.wrapping_add(count as u64);
            if pos + count == 32 {
                for (lane, group) in self.lanes.iter_mut().zip(self.pending.chunks_exact(8)) {
                    *lane = mix(*lane, W(little(group)));
                }
            }
        }
    }

    pub(super) fn low(&self) -> u32 {
        let mut value = E;
        if self.len >= 32 {
            value = W(0);
            for (lane, shift) in self.lanes.iter().zip([1, 7, 12, 18]) {
                value += W(lane.0.rotate_left(shift));
            }
            for lane in self.lanes {
                value = (value ^ mix(W(0), lane)) * A + D;
            }
        }
        value += W(self.len);
        let mut tail = &self.pending[..(self.len % 32) as usize];
        while tail.len() >= 8 {
            value ^= mix(W(0), W(little(&tail[..8])));
            value = W(value.0.rotate_left(27)) * A + D;
            tail = &tail[8..];
        }
        if tail.len() >= 4 {
            value ^= W(little(&tail[..4])) * A;
            value = W(value.0.rotate_left(23)) * B + C;
            tail = &tail[4..];
        }
        for &byte in tail {
            value ^= W(u64::from(byte)) * E;
            value = W(value.0.rotate_left(11)) * A;
        }
        value = (value ^ (value >> 33)) * B;
        value = (value ^ (value >> 29)) * C;
        (value ^ (value >> 32)).0 as u32
    }
}
