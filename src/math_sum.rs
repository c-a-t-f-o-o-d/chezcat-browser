//! Original exact Number summation over the shared synchronous iterator protocol.
//! https://262.ecma-international.org/17.0/index.html#sec-math.sumprecise
use super::{Fault, Host, Runtime, Value};
#[cfg(test)]
#[path = "math_sum_tests.rs"]
mod tests;

const MAX_COUNT: u64 = (1u64 << 53) - 1;
// In units of 2^-1074, a finite binary64 occupies at most 2098 bits.
// Fewer than 2^53 terms need at most 2151 bits. 34 limbs provide 2176.
const LIMBS: usize = 34;

#[derive(Clone, Copy)]
enum State { MinusZero, Finite, PositiveInfinity, NegativeInfinity, Nan }

struct ExactSum {
    positive: [u64; LIMBS],
    negative: [u64; LIMBS],
    state: State,
}

impl ExactSum {
    fn new() -> Self {
        Self { positive: [0; LIMBS], negative: [0; LIMBS], state: State::MinusZero }
    }

    fn add(&mut self, n: f64) {
        if matches!(self.state, State::Nan) { return; }
        if n.is_nan() { self.state = State::Nan; return; }
        if n == f64::INFINITY {
            self.state = if matches!(self.state, State::NegativeInfinity) { State::Nan } else { State::PositiveInfinity };
            return;
        }
        if n == f64::NEG_INFINITY {
            self.state = if matches!(self.state, State::PositiveInfinity) { State::Nan } else { State::NegativeInfinity };
            return;
        }
        if n.to_bits() == (-0.0f64).to_bits() || !matches!(self.state, State::MinusZero | State::Finite) { return; }
        self.state = State::Finite;
        let bits = n.to_bits();
        let exponent = ((bits >> 52) & 0x7ff) as usize;
        let mantissa = (bits & ((1u64 << 52) - 1)) | if exponent == 0 { 0 } else { 1u64 << 52 };
        let shift = exponent.saturating_sub(1);
        let limbs = if n.is_sign_negative() { &mut self.negative } else { &mut self.positive };
        let mut at = shift / 64;
        let mut carry = (mantissa as u128) << (shift % 64);
        while carry != 0 {
            let total = u128::from(limbs[at]) + (carry & u128::from(u64::MAX));
            limbs[at] = total as u64;
            carry = (carry >> 64) + (total >> 64);
            at += 1;
        }
    }

    fn finish(mut self) -> f64 {
        match self.state {
            State::Nan => return f64::NAN,
            State::PositiveInfinity => return f64::INFINITY,
            State::NegativeInfinity => return f64::NEG_INFINITY,
            State::MinusZero => return -0.0,
            State::Finite => {}
        }
        let negative = self.positive.iter().rev().cmp(self.negative.iter().rev()).is_lt();
        let (large, small) = if negative { (&mut self.negative, &self.positive) } else { (&mut self.positive, &self.negative) };
        let mut borrow = false;
        for (a, b) in large.iter_mut().zip(small) {
            let (value, first) = a.overflowing_sub(*b);
            let (value, second) = value.overflowing_sub(u64::from(borrow));
            *a = value;
            borrow = first || second;
        }
        let Some(top) = large.iter().rposition(|n| *n != 0) else { return 0.0; };
        let highest = top * 64 + 63 - large[top].leading_zeros() as usize;
        let sign = u64::from(negative) << 63;
        if highest < 52 { return f64::from_bits(sign | large[0]); }
        let shift = highest - 52;
        let word = shift / 64;
        let offset = shift % 64;
        let mut significant = large[word] >> offset;
        if offset != 0 && word + 1 < LIMBS { significant |= large[word + 1] << (64 - offset); }
        significant &= (1u64 << 53) - 1;
        if shift != 0 {
            let guard_at = shift - 1;
            let guard = (large[guard_at / 64] >> (guard_at % 64)) & 1 != 0;
            let full = guard_at / 64;
            let partial = guard_at % 64;
            let sticky = large[..full].iter().any(|n| *n != 0)
                || (partial != 0 && large[full] & ((1u64 << partial) - 1) != 0);
            if guard && (sticky || significant & 1 != 0) { significant += 1; }
        }
        let mut exponent = highest as i32 - 1074;
        if significant == 1u64 << 53 { significant >>= 1; exponent += 1; }
        if exponent > 1023 { return f64::from_bits(sign | (0x7ffu64 << 52)); }
        f64::from_bits(sign | (((exponent + 1023) as u64) << 52) | (significant & ((1u64 << 52) - 1)))
    }
}

impl Runtime {
    pub(super) fn math_sum_precise(&mut self, items: &Value, host: &mut dyn Host) -> Result<Value, Fault> {
        Self::require_property_receiver(items)?;
        let method = self.iterator_method(items, host)?.ok_or_else(|| Fault::exception("TypeError", "Math.sumPrecise input is not iterable."))?;
        let items = self.copy_value(items)?;
        let iterator = self.iterator_from_method(items, method, host)?;
        self.math_sum_iterator(iterator, host)
    }

    fn math_sum_iterator(&mut self, mut iterator: super::iterator_protocol::Record, host: &mut dyn Host) -> Result<Value, Fault> {
        let bytes = std::mem::size_of::<ExactSum>();
        self.value_bytes = self.value_bytes.checked_add(bytes)
            .filter(|n| *n <= self.limits.heap.retained_values)
            .ok_or_else(|| Fault::new("Math.sumPrecise workspace limit reached."))?;
        let result = (|| {
            let mut sum = ExactSum::new();
            let mut count = 0;
            while let Some(value) = self.iterator_next(&mut iterator, host)? {
                let invalid = if count >= MAX_COUNT {
                    Some(Fault::exception("RangeError", "Math.sumPrecise item count exceeds the Number range."))
                } else if !matches!(value, Value::Number(_)) {
                    Some(Fault::exception("TypeError", "Math.sumPrecise elements must be Numbers."))
                } else { None };
                if let Some(error) = invalid { return self.iterator_close(&mut iterator, Err(error), host); }
                // Bound the fixed-limb work as well as iterator callbacks. Fatal
                // resource faults retain the shared protocol's no-cleanup rule.
                self.work(LIMBS * 2 * std::mem::size_of::<u64>())?;
                if let Value::Number(n) = value { sum.add(n); }
                count += 1;
            }
            self.work(LIMBS * 2 * std::mem::size_of::<u64>())?;
            Ok(Value::Number(sum.finish()))
        })();
        // Refund only this scratch; author mutations during iteration survive.
        self.value_bytes = self.value_bytes.checked_sub(bytes).ok_or_else(|| Fault::new("Math.sumPrecise workspace refund accounting failed."))?;
        result
    }
}
