//! Reading the 16-bit floats that models keep their weights in, which Rust has no type for yet.

/// `2^-24` as an IEEE-754 `f32` (`(127 - 24) << 23`), the unit step of an `fp16` subnormal.
const SUBNORMAL_UNIT: f32 = f32::from_bits(0x3380_0000);

pub(crate) fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exp = u32::from((bits >> 10) & 0x1f);
    let mant = u32::from(bits & 0x03ff);
    match exp {
        0 if mant == 0 => f32::from_bits(sign),
        0 => {
            #[expect(clippy::cast_precision_loss, reason = "10-bit mantissa fits in f32 without rounding")]
            let mag = (mant as f32) * SUBNORMAL_UNIT;
            if sign == 0 { mag } else { -mag }
        }
        31 => f32::from_bits(sign | 0x7f80_0000 | (mant << 13)),
        _ => f32::from_bits(sign | ((exp + 112) << 23) | (mant << 13)),
    }
}

#[cfg(test)]
mod tests {
    use super::f16_to_f32;

    #[test]
    fn f16_converts_zeros_normals_subnormals_and_non_finites() {
        assert_eq!(f16_to_f32(0x0000), 0.0);
        assert!(f16_to_f32(0x8000).is_sign_negative() && f16_to_f32(0x8000) == 0.0);
        assert!((f16_to_f32(0x3c00) - 1.0).abs() < 1e-6);
        assert!((f16_to_f32(0xc000) + 2.0).abs() < 1e-6);
        assert!((f16_to_f32(0x41a8) - 2.828_125).abs() < 1e-6);
        assert!((f16_to_f32(0x0001) - 2.0_f32.powi(-24)).abs() < 1e-13);
        assert!(f16_to_f32(0x7c00).is_infinite() && f16_to_f32(0x7c00).is_sign_positive());
        assert!(f16_to_f32(0x7e00).is_nan());
    }
}
