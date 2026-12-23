//! Pulse vectors: counting, cost and enumeration (section 4.3.4.2 and sections
//! 4, 5 and 7 of the CELT specification).

use super::super::{OpusError, RangeDecoder};
use std::sync::OnceLock;

pub const MAX_DIMENSIONS: usize = 176;
/// The largest count that `pulses` gives.
const MAX_PULSES: usize = 128;
const COLUMNS: usize = MAX_PULSES + 2;
/// Entries of the pulse count scale.
const SCALE: usize = 41;

/// Number of pulses at a step of the scale: exact below 8, then 8 steps per
/// octave.
pub fn pulses(index: usize) -> usize {
    if index < 8 {
        index
    } else {
        (8 + index % 8) << (index / 8 - 1)
    }
}

/// Conservative base 2 logarithm in units of 1/8, for `v > 0`.
pub fn log2_frac(v: u32) -> i32 {
    let log = v.ilog2();
    let mut y = (u64::from(v) << 15).div_ceil(1 << log);
    let mut out = 8 * log as i32;
    for weight in [8, 4, 2, 1] {
        if y >= 1 << 16 {
            out += weight;
            y = y.div_ceil(2);
        }
        y = (y * y).div_ceil(1 << 15);
    }
    out + i32::from(y > 1 << 15)
}

/// Costs in 1/8 bit of the usable steps of the scale for one dimension.
pub struct Costs {
    last: usize,
    cost: [u16; SCALE],
}

impl Costs {
    pub fn of(&self, index: usize) -> i32 {
        i32::from(self.cost[index])
    }

    pub fn max(&self) -> i32 {
        self.of(self.last)
    }

    /// The step whose cost is nearest to `budget`.
    pub fn nearest(&self, budget: i32) -> usize {
        let (mut low, mut high) = (0, self.last);
        for _ in 0..6 {
            let middle = (low + high).div_ceil(2);
            if self.of(middle) >= budget {
                high = middle;
            } else {
                low = middle;
            }
        }
        if budget - self.of(low) <= self.of(high) - budget {
            low
        } else {
            high
        }
    }
}

struct Tables {
    /// `count[n * COLUMNS + k]` vectors of `n` coordinates and at most `k - 1`
    /// pulses with a fixed first sign. Saturates at `u32::MAX`.
    count: Vec<u32>,
    costs: Vec<Costs>,
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut count = vec![0u32; (MAX_DIMENSIONS + 1) * COLUMNS];
        count[0] = 1;
        for at in COLUMNS + 1..count.len() {
            if at % COLUMNS > 0 {
                count[at] = count[at - 1]
                    .saturating_add(count[at - COLUMNS])
                    .saturating_add(count[at - COLUMNS - 1]);
            }
        }
        let costs = (0..=MAX_DIMENSIONS)
            .map(|n| {
                let row = &count[n * COLUMNS..];
                let mut costs = Costs {
                    last: 0,
                    cost: [0; SCALE],
                };
                for index in 1..SCALE {
                    let k = pulses(index);
                    match row[k].checked_add(row[k + 1]) {
                        Some(size) if n > 0 => costs.cost[index] = log2_frac(size) as u16,
                        _ => break,
                    }
                    costs.last = index;
                }
                costs
            })
            .collect();
        Tables { count, costs }
    })
}

/// `n` is at most `MAX_DIMENSIONS`.
pub fn costs(n: usize) -> &'static Costs {
    &tables().costs[n]
}

/// All vectors of `n` integers whose magnitudes add up to `k`.
#[derive(Debug, Clone, Copy)]
pub struct Codebook {
    n: usize,
    k: usize,
    size: u32,
}

impl Codebook {
    /// Fails if the shape is out of bounds or the codebook does not fit the
    /// 32-bit integer coder.
    pub fn new(n: usize, k: usize) -> Result<Self, OpusError> {
        if n == 0 || n > MAX_DIMENSIONS || k > MAX_PULSES {
            return Err(OpusError::CoderParameter);
        }
        let row = &tables().count[n * COLUMNS..];
        let size = row[k].checked_add(row[k + 1]);
        Ok(Self {
            n,
            k,
            size: size.ok_or(OpusError::CoderParameter)?,
        })
    }

    pub fn size(&self) -> u32 {
        self.size
    }

    /// The pulse vector with index `i`; `None` if `i >= size()`.
    pub fn vector(&self, i: u32) -> Option<Vec<i16>> {
        let mut x = vec![0; self.n];
        (i < self.size).then(|| self.fill(i, &mut x))?;
        Some(x)
    }

    /// Writes vector `rank`, which must be below `size()`, to `x`.
    fn fill(&self, mut rank: u32, x: &mut [i16]) {
        let count = &tables().count;
        let mut k = self.k;
        for (i, x) in x.iter_mut().enumerate() {
            if k == 0 {
                *x = 0;
                continue;
            }
            let row = &count[(self.n - i) * COLUMNS..][..COLUMNS];
            let negative = rank >= row[k + 1];
            if negative {
                rank -= row[k + 1];
            }
            let mut left = k;
            while row[left] > rank {
                left -= 1;
            }
            rank -= row[left];
            let magnitude = (k - left) as i16;
            *x = if negative { -magnitude } else { magnitude };
            k = left;
        }
    }

    /// Reads a vector of length `n`. No bits are used when `k` is zero.
    pub fn decode(&self, dec: &mut RangeDecoder<'_>, x: &mut [i16]) -> Result<(), OpusError> {
        if x.len() != self.n {
            return Err(OpusError::CoderParameter);
        }
        let rank = if self.k == 0 { 0 } else { dec.uint(self.size)? };
        self.fill(rank, x);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn index_is_a_bijection_onto_the_pyramid() {
        for n in 1..=7 {
            for k in 0..=7 {
                let book = Codebook::new(n, k).unwrap();
                let mut seen = HashSet::new();
                for i in 0..book.size() {
                    let x = book.vector(i).unwrap();
                    let l1: usize = x.iter().map(|v| usize::from(v.unsigned_abs())).sum();
                    assert_eq!((x.len(), l1), (n, k));
                    assert!(seen.insert(x));
                }
                assert_eq!(book.vector(book.size()), None);
            }
        }
    }

    #[test]
    fn closed_forms_and_limits() {
        for k in 1..=40u32 {
            assert_eq!(Codebook::new(2, k as usize).unwrap().size(), 4 * k);
            assert_eq!(Codebook::new(3, k as usize).unwrap().size(), 4 * k * k + 2);
        }
        assert_eq!(Codebook::new(176, 1).unwrap().size(), 352);
        assert!(Codebook::new(176, 40).is_err());
        assert!(Codebook::new(0, 1).is_err());
    }

    #[test]
    fn large_codebook_extremes() {
        let book = Codebook::new(16, 12).unwrap();
        for i in [0, book.size() / 2, book.size() - 1] {
            let x = book.vector(i).unwrap();
            assert_eq!(x.iter().map(|v| v.unsigned_abs()).sum::<u16>(), 12);
        }
    }

    #[test]
    fn codeword_order_matches_independent_enumeration() {
        // Enumerate coordinate blocks directly, without V(n,k) or an index
        // inversion. Positive magnitudes descend, then zero, then negative
        // magnitudes descend. Recursion orders the suffix within each block.
        fn visit(book: &Codebook, prefix: &mut Vec<i16>, left: i16, index: &mut u32) {
            if prefix.len() == book.n {
                if left == 0 {
                    assert_eq!(book.vector(*index).as_deref(), Some(prefix.as_slice()));
                    *index += 1;
                }
                return;
            }
            for x in (0..=left).rev().chain(-left..0) {
                prefix.push(x);
                visit(book, prefix, left - x.abs(), index);
                prefix.pop();
            }
        }

        for n in 1..=6 {
            for k in 0..=6 {
                let book = Codebook::new(n, k).unwrap();
                let mut index = 0;
                visit(&book, &mut Vec::with_capacity(n), k as i16, &mut index);
                assert_eq!(index, book.size());
            }
        }
    }

    #[test]
    fn specified_counts_and_costs() {
        assert_eq!(Codebook::new(11, 9).unwrap().size(), 4_573_910);
        assert_eq!(log2_frac(4_573_910), 178);
        assert_eq!(costs(11).of(9), 178);
        assert_eq!(
            (pulses(8), pulses(15), pulses(16), pulses(40)),
            (8, 15, 16, 128)
        );
        let want: [[i16; 2]; 8] = [
            [2, 0],
            [1, 1],
            [1, -1],
            [0, 2],
            [0, -2],
            [-2, 0],
            [-1, 1],
            [-1, -1],
        ];
        let book = Codebook::new(2, 2).unwrap();
        for (i, x) in want.iter().enumerate() {
            assert_eq!(book.vector(i as u32).unwrap(), x);
        }
    }

    #[test]
    fn cost_is_a_tight_upper_bound() {
        for v in (1..5000).chain([1 << 20, (1 << 31) - 1, 1 << 31, u32::MAX]) {
            let exact = 8.0 * f64::from(v).log2();
            let got = f64::from(log2_frac(v));
            assert!(got >= exact && got < exact + 1.2, "{v}: {got} {exact}");
        }
    }
}
