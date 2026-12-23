use atomic::scene::Material::{self, *};
pub const SIZE: u32 = 128;
pub const MIPS: u32 = SIZE.ilog2() + 1;

fn noise(x: i32, y: i32) -> i32 {
    let n = (x as u32).wrapping_mul(1597334677) ^ (y as u32).wrapping_mul(3812015801);
    let n = (n ^ n >> 16).wrapping_mul(2246822519);
    (n >> 24) as i32 - 128
}

fn texel(material: Material, x: i32, y: i32) -> [u8; 4] {
    let grain = noise(x, y);
    let blotches = noise(x / 8, y / 8) / 19 + noise(x / 3, y / 3) / 19;
    let (tint, wear) = match material {
        Plaster => ([197, 181, 154], blotches + grain / 12),
        Concrete => (
            [140, 137, 131],
            blotches + grain / 9 + noise(x / 3, y / 28) / 18,
        ),
        Enamel => ([63, 111, 100], grain / 16 + blotches / 2),
        Glass => ([67, 86, 99], grain / 32),
        Snow => ([220, 227, 233], grain / 30 + blotches / 2),
        Asphalt => ([111, 114, 118], grain / 6 + blotches),
        Tile => (
            [174, 161, 142],
            if x % 24 <= 1 || y % 24 <= 1 {
                -45
            } else {
                grain / 12
            },
        ),
        Steel => ([63, 70, 75], blotches + grain / 15),
        Wood => (
            [158, 109, 73],
            grain / 14 + noise(x, y / 12) / 9 + if x % 16 == 0 { -33 } else { 0 },
        ),
        Brick => {
            let mortar = y % 8 == 0 || (x + 8 * ((y / 8) % 2)) % 16 == 0;
            if mortar {
                ([146, 134, 116], grain / 8)
            } else {
                ([149, 89, 61], noise(x / 16, y / 8) / 7 + grain / 9)
            }
        }
        Pine => ([36, 65, 58], blotches + grain / 11),
        Orange => ([221, 110, 53], grain / 17),
        Grid => ([155, 159, 163], grain / 20 + blotches / 3),
        Stripe => ([242, 238, 215], grain / 18),
    };
    let [r, g, b] = tint.map(|c| (c + wear).clamp(0, 255) as u8);
    [r, g, b, 255]
}

// Layer-major mip chains keep the distant slats and stencils from shimmering.
pub fn layers() -> Vec<u8> {
    let mut bytes = Vec::new();
    for material in Material::ALL {
        for y in 0..SIZE {
            for x in 0..SIZE {
                bytes.extend(texel(material, x as i32, y as i32));
            }
        }
        let mut size = SIZE as usize;
        while size > 1 {
            let base = bytes.len() - size * size * 4;
            for y in (0..size).step_by(2) {
                for x in (0..size).step_by(2) {
                    for channel in 0..4 {
                        let i = base + (x + y * size) * 4 + channel;
                        let sum: u16 = [i, i + 4, i + size * 4, i + size * 4 + 4]
                            .iter()
                            .map(|&index| bytes[index] as u16)
                            .sum();
                        bytes.push((sum / 4) as u8);
                    }
                }
            }
            size /= 2;
        }
    }
    bytes
}
