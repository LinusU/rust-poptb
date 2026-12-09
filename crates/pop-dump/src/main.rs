//! Developer tool for looking at the original data while reverse engineering.
//!
//! ```text
//! pop-dump <game-dir> <out-dir> [what...]
//! ```
//! where `what` is any of `styles`, `textures`, `sprites`, `levels`,
//! `models`, `anims` (default: all).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use pop_assets::GameDir;
use pop_assets::anim::Animations;
use pop_assets::land_style::{ALTITUDE_ROWS, LandStyle, STYLE_COUNT};
use pop_assets::level::Level;
use pop_assets::object3d::ModelBank;
use pop_assets::palette::Palette;
use pop_assets::sprite::SpriteBank;

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

fn main() -> AnyResult<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!(
            "usage: pop-dump <game-dir> <out-dir> [styles|textures|sprites|levels|models|anims]..."
        );
        std::process::exit(2);
    }
    let game = GameDir::open(&args[0])?;
    let out = Path::new(&args[1]);
    std::fs::create_dir_all(out)?;
    let want = |what: &str| args.len() == 2 || args[2..].iter().any(|a| a == what);

    if want("styles") {
        dump_styles(&game, out)?;
    }
    if want("textures") {
        dump_textures(&game, out)?;
    }
    if want("sprites") {
        dump_sprites(&game, out)?;
    }
    if want("levels") {
        dump_levels(&game, out)?;
    }
    if want("models") {
        dump_models(&game, out)?;
    }
    if want("anims") {
        dump_anims(&game, out)?;
        dump_anim_sheet(&game, out)?;
    }
    Ok(())
}

fn save_rgb(path: &Path, w: u32, h: u32, rgb: Vec<u8>) -> AnyResult<()> {
    image::RgbImage::from_raw(w, h, rgb)
        .ok_or("bad image size")?
        .save(path)?;
    Ok(())
}

fn save_rgba(path: &Path, w: u32, h: u32, rgba: Vec<u8>) -> AnyResult<()> {
    image::RgbaImage::from_raw(w, h, rgba)
        .ok_or("bad image size")?
        .save(path)?;
    Ok(())
}

/// One image per style: x = brightness, y = altitude (high at the top).
fn dump_styles(game: &GameDir, out: &Path) -> AnyResult<()> {
    // All styles side by side, each 64 px wide.
    let strip_w = 64usize;
    let h = ALTITUDE_ROWS;
    let mut all = vec![0u8; strip_w * STYLE_COUNT as usize * h * 3];
    for index in 0..STYLE_COUNT {
        let style = LandStyle::load(game, index)?;
        let mut rgb = vec![0u8; 256 * h * 3];
        for row in 0..h {
            for b in 0..256 {
                let c = style.color(row, b as u8);
                let o = ((h - 1 - row) * 256 + b) * 3;
                rgb[o..o + 3].copy_from_slice(&c);
                let ax = index as usize * strip_w + b / 4;
                let o = ((h - 1 - row) * strip_w * STYLE_COUNT as usize + ax) * 3;
                all[o..o + 3].copy_from_slice(&c);
            }
        }
        let c = char::from_digit(index as u32, 36).unwrap();
        save_rgb(&out.join(format!("style_{c}.png")), 256, h as u32, rgb)?;
        let cliff = style.cliff_table();
        let rgba = style
            .palette
            .to_rgba(&cliff[..(cliff.len() / 128) * 128], None);
        save_rgba(
            &out.join(format!("cliff_{c}.png")),
            128,
            (cliff.len() / 128) as u32,
            rgba,
        )?;
        if let Some(sky) = &style.sky {
            let rgba = style.palette.to_rgba(&sky[..512 * 512], None);
            save_rgba(&out.join(format!("sky_{c}.png")), 512, 512, rgba)?;
        }
    }
    save_rgb(
        &out.join("styles_all.png"),
        (strip_w * STYLE_COUNT as usize) as u32,
        h as u32,
        all,
    )?;
    Ok(())
}

/// The per-style object texture banks, `BL320-?.DAT`.
fn dump_textures(game: &GameDir, out: &Path) -> AnyResult<()> {
    for c in ['0', '1', '5', 'a'] {
        let pal = Palette::parse(&game.read(&format!("data/pal0-{c}.dat"))?)?;
        let data = game.read(&format!("data/bl320-{c}.dat"))?;
        // As four 256x256 pages stacked vertically.
        let rgba = pal.to_rgba(&data, None);
        save_rgba(
            &out.join(format!("bl320_{c}.png")),
            256,
            (data.len() / 256) as u32,
            rgba,
        )?;
        if let Ok(data) = game.read(&format!("data/bl160-{c}.dat")) {
            let rows = data.len() / 256;
            let rgba = pal.to_rgba(&data[..rows * 256], None);
            save_rgba(&out.join(format!("bl160_{c}.png")), 256, rows as u32, rgba)?;
        }
    }
    let pal = Palette::parse(&game.read("data/pal0-0.dat")?)?;
    for name in ["plstx_000", "plstx_001", "plstx_010"] {
        if let Ok(data) = game.read(&format!("data/{name}.dat")) {
            let rgba = pal.to_rgba(&data, None);
            save_rgba(&out.join(format!("{name}.png")), 512, 512, rgba)?;
        }
    }
    Ok(())
}

/// Contact sheets of the main sprite bank.
fn dump_sprites(game: &GameDir, out: &Path) -> AnyResult<()> {
    let pal = Palette::parse(&game.read("data/pal0-0.dat")?)?;
    for bank_name in ["hspr0-0", "hfx20-0", "hfx0-0"] {
        let bank = if bank_name == "hfx20-0" {
            SpriteBank::load_with_table(
                game,
                &format!("data/{bank_name}.dat"),
                &format!("data/{bank_name}.tab"),
            )
        } else {
            SpriteBank::load(game, &format!("data/{bank_name}.dat"))
        };
        let Ok(bank) = bank else {
            continue;
        };
        println!("{bank_name}: {} sprites", bank.len());
        let cell = 64usize;
        let cols = 32usize;
        let per_sheet = cols * 32;
        for sheet in 0..bank.len().div_ceil(per_sheet) {
            let rows = 32usize;
            let (w, h) = (cols * cell, rows * cell);
            let mut rgba = vec![40u8; w * h * 4];
            for i in 0..per_sheet {
                let Some(img) = bank.decode(sheet * per_sheet + i) else {
                    break;
                };
                let (cx, cy) = (i % cols * cell, i / cols * cell);
                for y in 0..img.height.min(cell) {
                    for x in 0..img.width.min(cell) {
                        if img.mask[y * img.width + x] {
                            let c = pal.rgb(img.pixels[y * img.width + x]);
                            let o = ((cy + y) * w + cx + x) * 4;
                            rgba[o..o + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                        }
                    }
                }
            }
            save_rgba(
                &out.join(format!("{bank_name}_{sheet}.png")),
                w as u32,
                h as u32,
                rgba,
            )?;
        }
    }
    Ok(())
}

fn dump_levels(game: &GameDir, out: &Path) -> AnyResult<()> {
    let mut text = String::new();
    let mut histogram: BTreeMap<(String, u8), usize> = BTreeMap::new();
    for number in Level::available(game) {
        let level = Level::load(game, number)?;
        let max_h = level.heights.iter().max().copied().unwrap_or(0);
        writeln!(
            text,
            "level {number:3} style {} bank {} players {} things {:4} max height {max_h:4} sun {:?} name {:?}",
            level.header.land_style_char(),
            level.header.object_bank,
            level.header.num_players,
            level.things.len(),
            level.sunlight,
            level.header.name,
        )?;
        for t in &level.things {
            *histogram
                .entry((format!("{:?}", t.kind), t.model))
                .or_default() += 1;
        }
    }
    writeln!(text, "\nthing histogram (kind, model): count")?;
    for ((kind, model), count) in histogram {
        writeln!(text, "{kind:10} {model:3}: {count}")?;
    }
    std::fs::write(out.join("levels.txt"), &text)?;
    print!("{text}");
    Ok(())
}

fn dump_models(game: &GameDir, out: &Path) -> AnyResult<()> {
    let mut text = String::new();
    for bank_index in 0..9u8 {
        let Ok(bank) = ModelBank::load(game, bank_index) else {
            continue;
        };
        writeln!(text, "bank {bank_index}: {} slots", bank.models.len())?;
        for model in bank.models.iter().flatten() {
            let mut min = [i16::MAX; 3];
            let mut max = [i16::MIN; 3];
            for p in &model.points {
                for a in 0..3 {
                    min[a] = min[a].min(p[a]);
                    max[a] = max[a].max(p[a]);
                }
            }
            let mut tex: BTreeMap<i16, usize> = BTreeMap::new();
            let mut max_uv = 0.0f32;
            for f in &model.faces {
                *tex.entry(f.texture).or_default() += 1;
                for c in &f.corners {
                    max_uv = max_uv.max(c.u).max(c.v);
                }
            }
            writeln!(
                text,
                "  {:3}: flags {:04x} scale {:5} pts {:4} faces {:4} min {:?} max {:?} maxuv {max_uv:.1} tex {:?}",
                model.index,
                model.flags,
                model.scale,
                model.points.len(),
                model.faces.len(),
                min,
                max,
                tex.keys().collect::<Vec<_>>(),
            )?;
        }
    }
    std::fs::write(out.join("models.txt"), &text)?;
    Ok(())
}

fn dump_anims(game: &GameDir, out: &Path) -> AnyResult<()> {
    let anims = Animations::load(game)?;
    let mut text = String::new();
    for (i, seq) in anims.sequences.iter().enumerate() {
        let sprites: Vec<usize> = seq
            .first()
            .map(|f| f.elements.iter().map(|e| e.sprite).collect())
            .unwrap_or_default();
        writeln!(
            text,
            "{i:4}: frames {:3} first-frame sprites {:?}",
            seq.len(),
            sprites
        )?;
    }
    std::fs::write(out.join("anims.txt"), &text)?;
    Ok(())
}

/// 3x5 pixel digits for labelling contact sheets.
const DIGITS: [u16; 10] = [
    0b111_101_101_101_111,
    0b010_110_010_010_111,
    0b111_001_111_100_111,
    0b111_001_111_001_111,
    0b101_101_111_001_001,
    0b111_100_111_001_111,
    0b111_100_111_101_111,
    0b111_001_001_001_001,
    0b111_101_111_101_111,
    0b111_101_111_001_111,
];

fn draw_number(rgba: &mut [u8], stride: usize, x: usize, y: usize, n: usize) {
    for (i, ch) in n.to_string().bytes().enumerate() {
        let glyph = DIGITS[(ch - b'0') as usize];
        for gy in 0..5 {
            for gx in 0..3 {
                if glyph >> (14 - (gy * 3 + gx)) & 1 == 1 {
                    let o = ((y + gy) * stride + x + i * 4 + gx) * 4;
                    rgba[o..o + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
    }
}

/// One row per group of eight directions: the first frame of two of the
/// directions, drawn bare, with each unit-type overlay, and as the red tribe.
fn dump_anim_sheet(game: &GameDir, out: &Path) -> AnyResult<()> {
    let pal = Palette::parse(&game.read("data/pal0-0.dat")?)?;
    let bank = SpriteBank::load(game, "data/hspr0-0.dat")?;
    let anims = Animations::load(game)?;
    let tile = 48usize;
    // (variant, tribe) of the extra element drawn on top of the common ones.
    let options: [Option<(u8, u8)>; 6] = [
        None,
        Some((2, 1)),
        Some((2, 2)),
        Some((2, 3)),
        Some((3, 1)),
        Some((1, 1)),
    ];
    let directions = [0usize, 2];
    let cols = options.len() * directions.len();
    let groups = anims.sequences.len() / 8;
    let per_sheet = 33;
    for sheet in 0..groups.div_ceil(per_sheet) {
        let rows = per_sheet.min(groups - sheet * per_sheet);
        let (w, h) = (cols * tile + 24, rows * tile);
        let mut rgba = vec![60u8; w * h * 4];
        for row in 0..rows {
            let group = sheet * per_sheet + row;
            draw_number(&mut rgba, w, 2, row * tile + 4, group * 8);
            for (d, &direction) in directions.iter().enumerate() {
                let Some(frame) = anims.sequences[group * 8 + direction].first() else {
                    continue;
                };
                for (o, option) in options.iter().enumerate() {
                    let (ox, oy) = (
                        24 + (d * options.len() + o) * tile + tile / 2,
                        row * tile + tile - 8,
                    );
                    for element in &frame.elements {
                        let extra = (element.variant, element.tribe);
                        let common = element.variant == 0 && !element.hidden;
                        if !(common || Some(extra) == *option) {
                            continue;
                        }
                        let Some(img) = bank.decode(element.sprite) else {
                            continue;
                        };
                        for y in 0..img.height {
                            for x in 0..img.width {
                                if !img.mask[y * img.width + x] {
                                    continue;
                                }
                                let sx = if element.flip_x { img.width - 1 - x } else { x };
                                let px = ox as i32 + element.x as i32 + sx as i32;
                                let py = oy as i32 + element.y as i32 + y as i32;
                                if px < 0 || py < 0 || px >= w as i32 || py >= h as i32 {
                                    continue;
                                }
                                let c = pal.rgb(img.pixels[y * img.width + x]);
                                let at = (py as usize * w + px as usize) * 4;
                                rgba[at..at + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                            }
                        }
                    }
                }
            }
        }
        // Enlarge for legibility.
        let scale = 2;
        let mut big = vec![0u8; w * scale * h * scale * 4];
        for y in 0..h * scale {
            for x in 0..w * scale {
                let from = ((y / scale) * w + x / scale) * 4;
                let to = (y * w * scale + x) * 4;
                big[to..to + 4].copy_from_slice(&rgba[from..from + 4]);
            }
        }
        save_rgba(
            &out.join(format!("animsheet_{sheet}.png")),
            (w * scale) as u32,
            (h * scale) as u32,
            big,
        )?;
    }
    Ok(())
}
