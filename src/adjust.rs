//! Brightness, contrast, gamma (one lookup table) and saturation.

/// Lookup table applying contrast around mid gray, then brightness, then gamma.
pub fn build_lut(brightness: f32, contrast: f32, gamma: f32) -> [u8; 256] {
    let mut lut = [0u8; 256];
    let inv_gamma = 1.0 / gamma;
    for (i, v) in lut.iter_mut().enumerate() {
        let x = i as f32 / 255.0;
        let x = ((x - 0.5) * contrast + 0.5 + brightness).clamp(0.0, 1.0);
        *v = (x.powf(inv_gamma) * 255.0).round() as u8;
    }
    lut
}

/// Scale each channel's distance from the pixel's gray value by `sat`.
pub fn saturate(rgb: [u8; 3], sat: f32) -> [u8; 3] {
    if sat == 1.0 {
        return rgb;
    }
    let gray = (77 * rgb[0] as u32 + 150 * rgb[1] as u32 + 29 * rgb[2] as u32) as f32 / 256.0;
    rgb.map(|c| (gray + (c as f32 - gray) * sat).round().clamp(0.0, 255.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_identity() {
        let lut = build_lut(0.0, 1.0, 1.0);
        assert!(lut.iter().enumerate().all(|(i, v)| *v as usize == i));
    }

    #[test]
    fn gamma_above_one_brightens_midtones_and_stays_monotonic() {
        let lut = build_lut(0.0, 1.0, 2.0);
        assert!(lut[128] > 170);
        assert_eq!((lut[0], lut[255]), (0, 255));
        assert!(lut.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn zero_contrast_is_flat_gray_and_brightness_shifts() {
        assert!(build_lut(0.0, 0.0, 1.0)
            .iter()
            .all(|v| (127..=128).contains(v)));
        let lut = build_lut(0.2, 1.0, 1.0);
        assert_eq!(lut[0], 51);
        assert_eq!(lut[255], 255);
    }

    #[test]
    fn saturation_zero_is_gray_one_is_identity() {
        let g = saturate([200, 100, 50], 0.0);
        assert!(g[0] == g[1] && g[1] == g[2]);
        assert_eq!(saturate([200, 100, 50], 1.0), [200, 100, 50]);
    }
}
