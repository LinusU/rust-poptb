//! Bakes the terrain material textures.
//!
//! Input: one square colour image per material (generated with fal, see
//! `assets/textures/terrain/README.md`). Output, per material, at
//! [`SIZE`] x [`SIZE`]:
//!
//! * `<name>_albedo.jpg`: colour, made seamless and with large scale
//!   brightness variation flattened so that tiling is not obvious.
//! * `<name>_normal.jpg`: tangent space normal map derived from an estimated
//!   height field.
//! * `<name>_orh.jpg`: ambient occlusion (R), roughness (G), height (B).
//!
//! ```text
//! pop-texbake <source-dir> <out-dir>
//! ```

use std::path::Path;

use image::{ImageBuffer, Rgb, RgbImage, imageops::FilterType};

const SIZE: usize = 1024;

struct Material {
    name: &'static str,
    /// Base roughness and how strongly dark crevices raise it.
    roughness: f32,
    /// Strength of the derived normal map.
    bump: f32,
    /// How much of the brightness is read as height (the rest is assumed to
    /// be pigment).
    height_from_luma: f32,
}

const MATERIALS: &[Material] = &[
    Material {
        name: "grass",
        roughness: 0.85,
        bump: 2.2,
        height_from_luma: 1.0,
    },
    Material {
        name: "sand",
        roughness: 0.92,
        bump: 1.4,
        height_from_luma: 1.0,
    },
    Material {
        name: "dirt",
        roughness: 0.93,
        bump: 2.4,
        height_from_luma: 1.0,
    },
    Material {
        name: "rock",
        roughness: 0.82,
        bump: 3.2,
        height_from_luma: 1.0,
    },
    Material {
        name: "snow",
        roughness: 0.6,
        bump: 1.6,
        height_from_luma: 1.0,
    },
    Material {
        name: "gravel",
        roughness: 0.8,
        bump: 3.0,
        height_from_luma: 1.0,
    },
    Material {
        name: "ash",
        roughness: 0.78,
        bump: 3.0,
        height_from_luma: 1.0,
    },
    Material {
        name: "moss",
        roughness: 0.88,
        bump: 2.6,
        height_from_luma: 1.0,
    },
];

type Field = Vec<f32>;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        eprintln!("usage: pop-texbake <source-dir> <out-dir>");
        std::process::exit(2);
    }
    let (src, out) = (Path::new(&args[0]), Path::new(&args[1]));
    std::fs::create_dir_all(out)?;
    for material in MATERIALS {
        let path = src.join(format!("{}.png", material.name));
        let image = image::open(&path)?
            .resize_exact(SIZE as u32, SIZE as u32, FilterType::Lanczos3)
            .to_rgb8();
        bake(material, &image, out)?;
        println!("baked {}", material.name);
    }
    Ok(())
}

fn bake(
    material: &Material,
    image: &RgbImage,
    out: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let n = SIZE;
    // Work in linear light.
    let mut rgb: [Field; 3] = std::array::from_fn(|c| {
        image
            .pixels()
            .map(|p| srgb_to_linear(p.0[c] as f32 / 255.0))
            .collect()
    });

    // 1. Flatten low frequency brightness drift: divide by a heavy blur.
    let luma = luminance(&rgb);
    let low = wrap_blur(&luma, n, 96);
    let mean = low.iter().sum::<f32>() / low.len() as f32;
    for c in &mut rgb {
        for (v, l) in c.iter_mut().zip(&low) {
            *v *= (mean / l.max(1e-3)).clamp(0.6, 1.6);
        }
    }

    // 2. Make it tile: cross-fade with a half-shifted copy near the borders.
    for c in &mut rgb {
        *c = make_seamless(c, n);
    }

    // 3. Height estimate from brightness, band-passed.
    let luma = luminance(&rgb);
    let fine = wrap_blur(&luma, n, 1);
    let coarse = wrap_blur(&luma, n, 24);
    let mut height: Field = fine
        .iter()
        .zip(&coarse)
        .map(|(f, c)| (f - c) * material.height_from_luma)
        .collect();
    normalize(&mut height);

    // 4. Normal map from the height gradient.
    let mut normal = RgbImage::new(n as u32, n as u32);
    for y in 0..n {
        for x in 0..n {
            let at = |dx: i32, dy: i32| height[wrap(y as i32 + dy, n) * n + wrap(x as i32 + dx, n)];
            let gx = (at(1, 0) - at(-1, 0)) * material.bump;
            let gy = (at(0, 1) - at(0, -1)) * material.bump;
            let len = (gx * gx + gy * gy + 1.0).sqrt();
            let enc = |v: f32| ((v / len * 0.5 + 0.5) * 255.0).round() as u8;
            normal.put_pixel(x as u32, y as u32, Rgb([enc(-gx), enc(-gy), enc(1.0)]));
        }
    }

    // 5. Occlusion: how far below its surroundings a point is.
    let surround = wrap_blur(&height, n, 6);
    let mut orh = RgbImage::new(n as u32, n as u32);
    for i in 0..n * n {
        let cavity = (surround[i] - height[i]).max(0.0);
        let ao = (1.0 - cavity * 2.5).clamp(0.35, 1.0);
        let roughness =
            (material.roughness + cavity * 0.3 - (height[i] - 0.5) * 0.1).clamp(0.05, 1.0);
        let to8 = |v: f32| (v * 255.0).round() as u8;
        orh.put_pixel(
            (i % n) as u32,
            (i / n) as u32,
            Rgb([to8(ao), to8(roughness), to8(height[i])]),
        );
    }

    let albedo: RgbImage = ImageBuffer::from_fn(n as u32, n as u32, |x, y| {
        let i = y as usize * n + x as usize;
        Rgb([0, 1, 2].map(|c| (linear_to_srgb(rgb[c][i]) * 255.0).round() as u8))
    });

    save_jpeg(
        &albedo,
        &out.join(format!("{}_albedo.jpg", material.name)),
        92,
    )?;
    save_jpeg(
        &normal,
        &out.join(format!("{}_normal.jpg", material.name)),
        95,
    )?;
    save_jpeg(&orh, &out.join(format!("{}_orh.jpg", material.name)), 92)?;
    Ok(())
}

fn save_jpeg(image: &RgbImage, path: &Path, quality: u8) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, quality);
    encoder.encode_image(image)?;
    Ok(())
}

fn wrap(v: i32, n: usize) -> usize {
    v.rem_euclid(n as i32) as usize
}

fn luminance(rgb: &[Field; 3]) -> Field {
    (0..rgb[0].len())
        .map(|i| 0.2126 * rgb[0][i] + 0.7152 * rgb[1][i] + 0.0722 * rgb[2][i])
        .collect()
}

fn normalize(f: &mut Field) {
    // Robust range: ignore the extreme percentiles.
    let mut sorted = f.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let lo = sorted[sorted.len() / 100];
    let hi = sorted[sorted.len() - 1 - sorted.len() / 100];
    for v in f.iter_mut() {
        *v = ((*v - lo) / (hi - lo).max(1e-6)).clamp(0.0, 1.0);
    }
}

/// Wrapping box blur, three passes (close to a Gaussian).
fn wrap_blur(src: &Field, n: usize, radius: usize) -> Field {
    let mut a = src.clone();
    let mut b = vec![0.0; n * n];
    let w = (2 * radius + 1) as f32;
    for _ in 0..3 {
        for y in 0..n {
            let row = &a[y * n..(y + 1) * n];
            let mut sum: f32 = (0..=2 * radius)
                .map(|i| row[wrap(i as i32 - radius as i32, n)])
                .sum();
            for x in 0..n {
                b[y * n + x] = sum / w;
                sum += row[wrap(x as i32 + radius as i32 + 1, n)]
                    - row[wrap(x as i32 - radius as i32, n)];
            }
        }
        for x in 0..n {
            let mut sum: f32 = (0..=2 * radius)
                .map(|i| b[wrap(i as i32 - radius as i32, n) * n + x])
                .sum();
            for y in 0..n {
                a[y * n + x] = sum / w;
                sum += b[wrap(y as i32 + radius as i32 + 1, n) * n + x]
                    - b[wrap(y as i32 - radius as i32, n) * n + x];
            }
        }
    }
    a
}

/// Hides the seams of a non-tiling image.
///
/// The image shifted by half its size has its seams in the middle and is
/// continuous across the borders. We use the original in the middle and the
/// shifted copy towards the borders, with a variance preserving cross-fade
/// so the blend zone does not look washed out.
fn make_seamless(src: &Field, n: usize) -> Field {
    let mean = src.iter().sum::<f32>() / src.len() as f32;
    let mut out = vec![0.0; n * n];
    for y in 0..n {
        for x in 0..n {
            let fx = ((x as f32 + 0.5) / n as f32 - 0.5).abs() * 2.0;
            let fy = ((y as f32 + 0.5) / n as f32 - 0.5).abs() * 2.0;
            // 0 in the middle, 1 at the border.
            let edge = fx.max(fy);
            let t = ((edge - 0.55) / 0.35).clamp(0.0, 1.0);
            let wb = t * t * (3.0 - 2.0 * t);
            let wa = 1.0 - wb;
            let a = src[y * n + x];
            let b = src[wrap(y as i32 + n as i32 / 2, n) * n + wrap(x as i32 + n as i32 / 2, n)];
            let norm = (wa * wa + wb * wb).sqrt();
            out[y * n + x] = (mean + ((a - mean) * wa + (b - mean) * wb) / norm).max(0.0);
        }
    }
    out
}

fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}
