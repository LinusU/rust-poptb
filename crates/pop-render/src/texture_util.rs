//! Small helpers for building textures on the CPU.

/// Halves an RGBA8 image with a 2x2 box filter. Colour is averaged in
/// (approximately) linear light when `srgb` is set.
pub fn downsample(src: &[u8], width: usize, height: usize, srgb: bool) -> Vec<u8> {
    let (w, h) = (width / 2, height / 2);
    let mut out = vec![0u8; w * h * 4];
    let decode = |v: u8, c: usize| -> f32 {
        let v = v as f32 / 255.0;
        if srgb && c < 3 { v * v } else { v }
    };
    let encode = |v: f32, c: usize| -> u8 {
        let v = if srgb && c < 3 { v.sqrt() } else { v };
        (v * 255.0).round() as u8
    };
    for y in 0..h {
        for x in 0..w {
            for c in 0..4 {
                let at = |dx: usize, dy: usize| {
                    decode(src[((y * 2 + dy) * width + x * 2 + dx) * 4 + c], c)
                };
                out[(y * w + x) * 4 + c] =
                    encode((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4.0, c);
            }
        }
    }
    out
}

/// The image followed by `levels - 1` successively halved copies, as GPU
/// texture data expects.
pub fn mip_chain(base: Vec<u8>, width: usize, height: usize, levels: u32, srgb: bool) -> Vec<u8> {
    let mut data = base.clone();
    let mut level = base;
    let (mut w, mut h) = (width, height);
    for _ in 1..levels {
        level = downsample(&level, w, h, srgb);
        w /= 2;
        h /= 2;
        data.extend_from_slice(&level);
    }
    data
}
