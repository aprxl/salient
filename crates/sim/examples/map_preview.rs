//! Writes a picture of a generated map.
//!
//! `cargo run --release -p salient-sim --example map_preview -- [seed]
//! [taiga|desert|tundra] [small|medium|large|WxH] [nations] [output.png]`

use std::io::Write as _;
use std::time::Instant;

use salient_sim::map::{Map, MapConfig, Setting, Terrain};

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize, default: &str| args.get(i).map_or(default, String::as_str).to_owned();
    let seed: u64 = arg(0, "1").parse().expect("seed must be a number");
    let name = arg(1, "taiga");
    let setting = match name.as_str() {
        "taiga" => Setting::Taiga,
        "desert" => Setting::Desert,
        "tundra" => Setting::Tundra,
        other => panic!("unknown setting {other}"),
    };
    let (width, height) = match arg(2, "large").as_str() {
        "small" => (640, 400),
        "medium" => (960, 600),
        "large" => (1280, 800),
        other => {
            let (w, h) = other.split_once('x').expect("size is WxH");
            (w.parse().expect("width"), h.parse().expect("height"))
        }
    };
    let nations: usize = arg(3, "32").parse().expect("nations must be a number");
    let output = arg(4, &format!("target/maps/{name}-{seed}.png"));

    let start = Instant::now();
    let map = Map::generate(&MapConfig {
        width,
        height,
        seed,
        setting,
        nations,
    });
    let took = start.elapsed();

    if let Some(parent) = std::path::Path::new(&output).parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::File::create(&output)?.write_all(&png(width, height, &paint(&map)))?;
    let cells = f64::from(width) * f64::from(height);
    let share = |t: Terrain| {
        let n = map.terrain.iter().filter(|&&c| c == t).count();
        100. * n as f64 / f64::from(map.land_cells)
    };
    println!(
        "{output}: {took:?}, land {:.1}%; of land: forest {:.1} hills {:.1} mountain {:.1} ice {:.1} snow {:.1}",
        100. * f64::from(map.land_cells) / cells,
        share(Terrain::Forest),
        share(Terrain::Hills),
        share(Terrain::Mountain),
        share(Terrain::Ice),
        share(Terrain::Snow),
    );
    Ok(())
}

/// RGB pixels: terrain colours, hill shading and spawn dots.
fn paint(map: &Map) -> Vec<u8> {
    let (w, h) = (map.width as usize, map.height as usize);
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let terrain = map.terrain[i];
            let colour: [f32; 3] = match terrain {
                Terrain::DeepWater => [46., 76., 110.],
                Terrain::ShallowWater => [82., 128., 156.],
                Terrain::River => [70., 130., 176.],
                Terrain::Plains => match map.setting {
                    Setting::Taiga => [140., 160., 98.],
                    Setting::Desert => [142., 146., 84.],
                    Setting::Tundra => [134., 150., 112.],
                },
                Terrain::RedGrass => [164., 120., 96.],
                Terrain::Sand => [218., 188., 126.],
                Terrain::Sandstone => [186., 130., 88.],
                Terrain::Forest => [62., 96., 62.],
                Terrain::Hills => match map.setting {
                    Setting::Taiga => [142., 134., 94.],
                    Setting::Desert => [164., 118., 82.],
                    Setting::Tundra => [146., 142., 118.],
                },
                Terrain::Mountain => [132., 118., 108.],
                Terrain::Snow => [228., 232., 236.],
                Terrain::Ice => [176., 212., 226.],
            };
            let mut shade = 1.;
            if !terrain.is_water() {
                let at = |x: usize, y: usize| map.elevation[y * w + x].max(0.);
                let dx = at((x + 1).min(w - 1), y) - at(x.saturating_sub(1), y);
                let dy = at(x, (y + 1).min(h - 1)) - at(x, y.saturating_sub(1));
                // Lit from the top left.
                shade = (1. + (dx + dy) * 6.).clamp(0.6, 1.35);
            }
            // Snowy caps on the highest ground, for reading relief only.
            let cap = ((map.elevation[i] - 0.62) * 3.).clamp(0., 1.);
            for c in colour {
                let c = c + (235. - c) * cap;
                rgb.push((c * shade).clamp(0., 255.) as u8);
            }
        }
    }
    for &[sx, sy] in &map.spawns {
        for dy in -5i64..=5 {
            for dx in -5i64..=5 {
                let (x, y) = (i64::from(sx) + dx, i64::from(sy) + dy);
                let d = dx * dx + dy * dy;
                if d <= 26 && x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                    let i = (y as usize * w + x as usize) * 3;
                    let c = if d <= 10 { [235, 60, 50] } else { [20, 16, 12] };
                    rgb[i..i + 3].copy_from_slice(&c);
                }
            }
        }
    }
    rgb
}

/// An uncompressed PNG: stored deflate blocks, so no dependencies.
fn png(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    let mut raw = Vec::new();
    for row in rgb.chunks(width as usize * 3) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut zlib = vec![0x78, 0x01];
    let blocks = raw.len().div_ceil(0xFFFF);
    for (i, block) in raw.chunks(0xFFFF).enumerate() {
        zlib.push(u8::from(i + 1 == blocks));
        let len = block.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    zlib.extend_from_slice(&(b << 16 | a).to_be_bytes());

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut crc = !0u32;
        for &byte in kind.iter().chain(data) {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
            }
        }
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&(!crc).to_be_bytes());
    };
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(b"IHDR", &header);
    chunk(b"IDAT", &zlib);
    chunk(b"IEND", &[]);
    out
}
