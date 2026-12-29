use super::*;

fn trunc(v: f64, wide: bool, unsigned: bool, sat: bool) -> Run<Value> {
    let x = v.trunc();
    if !sat {
        if x.is_nan() {
            return Err(InvalidConversion);
        }
        let (low, high) = match (wide, unsigned) {
            (false, false) => (-2147483648., 2147483648.),
            (false, true) => (0., 4294967296.),
            (true, false) => (-9223372036854775808., 9223372036854775808.),
            (true, true) => (0., 18446744073709551616.),
        };
        if !(low..high).contains(&x) {
            return Err(IntegerOverflow);
        }
    }
    Ok(match (wide, unsigned) {
        (false, false) => I32(x as i32 as u32),
        (false, true) => I32(x as u32),
        (true, false) => I64(x as i64 as u64),
        (true, true) => I64(x as u64),
    })
}
macro_rules! integer {
    ($name:ident,$u:ty,$s:ty,$variant:ident) => {
        fn $name(op: u16, x: $u, y: $u) -> Run<Value> {
            let a = x as $s;
            let b = y as $s;
            if matches!(op, 6..=9) && y == 0 {
                return Err(DivideByZero);
            }
            Ok($variant(match op {
                0 => y.leading_zeros() as $u,
                1 => y.trailing_zeros() as $u,
                2 => y.count_ones() as $u,
                3 => x.wrapping_add(y),
                4 => x.wrapping_sub(y),
                5 => x.wrapping_mul(y),
                6 => a.checked_div(b).ok_or(IntegerOverflow)? as $u,
                7 => x / y,
                8 => a.wrapping_rem(b) as $u,
                9 => x % y,
                10 => x & y,
                11 => x | y,
                12 => x ^ y,
                13 => x.wrapping_shl(y as u32),
                14 => a.wrapping_shr(y as u32) as $u,
                15 => x.wrapping_shr(y as u32),
                16 => x.rotate_left(y as u32),
                17 => x.rotate_right(y as u32),
                _ => return Err(Type),
            }))
        }
    };
}
integer!(int32, u32, i32, I32);
integer!(int64, u64, i64, I64);

macro_rules! float {
    ($name:ident,$f:ty,$u:ty,$variant:ident,$sign:expr) => {
        fn $name(op: u16, l: $u, r: $u) -> Run<Value> {
            let x = <$f>::from_bits(l);
            let y = <$f>::from_bits(r);
            // Sign operations are bitwise even for signaling NaNs. Arithmetic chooses canonical NaN.
            let bits = match op {
                0 => r & !$sign,
                1 => r ^ $sign,
                13 => (l & !$sign) | (r & $sign),
                _ => {
                    let v = match op {
                        2 => y.ceil(),
                        3 => y.floor(),
                        4 => y.trunc(),
                        5 => y.round_ties_even(),
                        6 => y.sqrt(),
                        7 => x + y,
                        8 => x - y,
                        9 => x * y,
                        10 => x / y,
                        11 | 12 if x.is_nan() || y.is_nan() => <$f>::NAN,
                        11 | 12 if x == y => {
                            return Ok($variant(if op == 11 { l | r } else { l & r }))
                        }
                        11 => x.min(y),
                        12 => x.max(y),
                        _ => return Err(Type),
                    };
                    if v.is_nan() {
                        <$f>::NAN.to_bits()
                    } else {
                        v.to_bits()
                    }
                }
            };
            Ok($variant(bits))
        }
    };
}
float!(float32, f32, u32, F32, 0x80000000u32);
float!(float64, f64, u64, F64, 0x8000000000000000u64);

fn compare<T: PartialOrd>(op: u16, x: T, y: T) -> Run<Value> {
    Ok(I32(match op {
        0 => x == y,
        1 => x != y,
        2 => x < y,
        3 => x > y,
        4 => x <= y,
        5 => x >= y,
        _ => return Err(Type),
    } as u32))
}
fn eval_int_cmp(op: u16, x: u64, y: u64, wide: bool) -> Run<Value> {
    if op == 0 {
        return Ok(I32((y == 0) as u32));
    }
    if op <= 2 {
        return compare(op - 1, x, y);
    }
    let pred = 2 + (op - 3) / 2;
    if op % 2 == 0 {
        compare(pred, x, y)
    } else if wide {
        compare(pred, x as i64, y as i64)
    } else {
        compare(pred, x as i32, y as i32)
    }
}
pub(super) fn eval(op: u16, stack: &mut Vec<Value>) -> Run<Value> {
    let y = stack.pop().ok_or(Type)?.bits()?;
    let binary =
        matches!(op,0x46..=0x4f|0x51..=0x66|0x6a..=0x78|0x7c..=0x8a|0x92..=0x98|0xa0..=0xa6);
    let x = if binary {
        stack.pop().ok_or(Type)?.bits()?
    } else {
        0
    };
    let r = y as u32;
    let l = x as u32;
    let f = f32::from_bits(r);
    let d = f64::from_bits(y);
    Ok(match op {
        0x45..=0x4f => eval_int_cmp(op - 0x45, x, y, false)?,
        0x50..=0x5a => eval_int_cmp(op - 0x50, x, y, true)?,
        0x5b..=0x60 => compare(op - 0x5b, f32::from_bits(l), f)?,
        0x61..=0x66 => compare(op - 0x61, f64::from_bits(x), d)?,
        0x67..=0x78 => int32(op - 0x67, l, r)?,
        0x79..=0x8a => int64(op - 0x79, x, y)?,
        0x8b..=0x98 => float32(op - 0x8b, l, r)?,
        0x99..=0xa6 => float64(op - 0x99, x, y)?,
        0xa7 | 0xbc => I32(r),
        0xa8..=0xab | 0xae..=0xb1 | 0x100..=0x107 => {
            let n = if op >= 256 {
                op - 256
            } else if op >= 174 {
                op - 174 + 4
            } else {
                op - 168
            };
            trunc(
                if n & 2 != 0 { d } else { f as f64 },
                n >= 4,
                n & 1 != 0,
                op >= 256,
            )?
        }
        0xac => I64(r as i32 as u64),
        0xad => I64(r.into()),
        0xb2 => F32((r as i32 as f32).to_bits()),
        0xb3 => F32((r as f32).to_bits()),
        0xb4 => F32((y as i64 as f32).to_bits()),
        0xb5 => F32((y as f32).to_bits()),
        0xb6 => F32(if d.is_nan() { f32::NAN } else { d as f32 }.to_bits()),
        0xb7 => F64((r as i32 as f64).to_bits()),
        0xb8 => F64((r as f64).to_bits()),
        0xb9 => F64((y as i64 as f64).to_bits()),
        0xba => F64((y as f64).to_bits()),
        0xbb => F64(if f.is_nan() { f64::NAN } else { f as f64 }.to_bits()),
        0xbd => I64(y),
        0xbe => F32(r),
        0xbf => F64(y),
        0xc0 => I32(r as i8 as u32),
        0xc1 => I32(r as i16 as u32),
        0xc2 => I64(y as i8 as u64),
        0xc3 => I64(y as i16 as u64),
        0xc4 => I64(y as i32 as u64),
        _ => return Err(Type),
    })
}
