//! Original direct binary64-to-binary16 rounding, returned as binary64.
//! https://262.ecma-international.org/17.0/index.html#sec-math.f16round
pub(super) fn round_to_f16(number:f64)->f64{
    if !number.is_finite()||number==0.0{return number;}
    let magnitude=number.abs();
    // Halfway above the largest finite binary16 value rounds to infinity.
    if magnitude>=65520.0{return f64::INFINITY.copysign(number);}
    let quantum=if magnitude<0.00006103515625{
        // Subnormal binary16 values have a fixed spacing of 2^-24.
        0.000000059604644775390625
    }else{
        let exponent=((magnitude.to_bits()>>52)&0x7ff) as i32-1023;
        // A normal binary16 significand carries ten fractional bits.
        // These power-of-two scalings are exact in binary64, so the only
        // rounding is the required ties-to-even integer narrowing below.
        f64::from_bits(((exponent-10+1023) as u64)<<52)
    };
    ((magnitude/quantum).round_ties_even()*quantum).copysign(number)
}
