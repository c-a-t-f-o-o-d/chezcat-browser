// Required uncompressed SEC 1 ECPoint transfer (RFC 5480 section 2.2).
// Finite/on-curve/subgroup admission remains the selected key producer's job.

/// Coordinate width in octets for the selected NIST prime curve.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CoordinateWidth { P256, P384, P521 }

impl CoordinateWidth {
    pub const fn octets(self) -> usize {
        match self { Self::P256 => 32, Self::P384 => 48, Self::P521 => 66 }
    }
}

/// Exact uncompressed coordinate bytes. Leading zero octets are significant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UncompressedPoint<'a> {
    pub x: &'a [u8],
    pub y: &'a [u8],
}

/// Decode one complete selected uncompressed ECPoint octet value. The caller
/// supplies the named curve; this byte codec does not accept compressed,
/// hybrid, infinity, or arbitrary-width encodings.
pub fn decode_uncompressed(input: &[u8], width: CoordinateWidth)
    -> Result<UncompressedPoint<'_>, String>
{
    let n = width.octets();
    if input.len() != 1 + 2 * n || input.first() != Some(&0x04) {
        return Err("Expected exact selected uncompressed EC point.".into());
    }
    Ok(UncompressedPoint { x: &input[1..1 + n], y: &input[1 + n..] })
}

/// Encode only exact-width coordinates as a required uncompressed point.
/// Coordinate field bounds and curve membership are checked by the consumer.
pub fn encode_uncompressed(value: UncompressedPoint<'_>, width: CoordinateWidth)
    -> Result<Vec<u8>, String>
{
    let n = width.octets();
    if value.x.len() != n || value.y.len() != n {
        return Err("EC point coordinates have wrong selected width.".into());
    }
    let mut output = Vec::new();
    output.try_reserve_exact(1 + 2 * n).map_err(|_| "EC point allocation failed.")?;
    output.push(0x04);
    output.extend_from_slice(value.x);
    output.extend_from_slice(value.y);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::{decode_uncompressed, encode_uncompressed, CoordinateWidth, UncompressedPoint};

    #[test]
    fn selected_widths_and_leading_zero_octets_round_trip() {
        for width in [CoordinateWidth::P256, CoordinateWidth::P384, CoordinateWidth::P521] {
            let n = width.octets();
            let mut x = vec![0; n];
            let mut y = vec![0; n];
            x[n - 1] = 1;
            y[n - 1] = 2;
            let value = UncompressedPoint { x: &x, y: &y };
            let encoded = encode_uncompressed(value, width).unwrap();
            assert_eq!(encoded.len(), 1 + 2 * n);
            assert_eq!(encoded[0], 4);
            assert_eq!(decode_uncompressed(&encoded, width).unwrap(), value);
            assert_eq!(decode_uncompressed(&encoded, width).unwrap().x.as_ptr(), encoded[1..].as_ptr());
        }
    }

    #[test]
    fn compressed_hybrid_infinity_and_unknown_prefixes_are_refused() {
        let bytes = vec![4; 65];
        for tag in [0, 2, 3, 6, 7, 8, 0xff] {
            let mut wrong = bytes.clone();
            wrong[0] = tag;
            assert!(decode_uncompressed(&wrong, CoordinateWidth::P256).is_err());
        }
    }

    #[test]
    fn truncated_extra_and_other_curve_widths_are_refused() {
        let bytes = vec![4; 65];
        assert!(decode_uncompressed(&bytes, CoordinateWidth::P384).is_err());
        assert!(decode_uncompressed(&bytes[..64], CoordinateWidth::P256).is_err());
        let mut extra = bytes;
        extra.push(0);
        assert!(decode_uncompressed(&extra, CoordinateWidth::P256).is_err());
        assert!(decode_uncompressed(&[], CoordinateWidth::P256).is_err());
    }

    #[test]
    fn encoder_never_pads_or_truncates_material() {
        let x = [0; 32];
        let y = [0; 32];
        assert!(encode_uncompressed(UncompressedPoint { x: &x[..31], y: &y }, CoordinateWidth::P256).is_err());
        assert!(encode_uncompressed(UncompressedPoint { x: &x, y: &y[..31] }, CoordinateWidth::P256).is_err());
        assert!(encode_uncompressed(UncompressedPoint { x: &x, y: &y }, CoordinateWidth::P384).is_err());
    }
}
