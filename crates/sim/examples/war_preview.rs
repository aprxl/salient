//! Runs a scripted match and writes pictures of the owner grid to
//! `target/war_preview/`, with step timings and pacing on stdout.
//!
//! `cargo run --release -p salient-sim --example war_preview -- [seed] [setting] [peace_seconds]`

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use salient_sim::balance::TICKS_PER_SECOND;
use salient_sim::map::{Map, MapConfig, Setting, Terrain};
use salient_sim::{Command, Event, MatchConfig, NationId, Target, Waste, World};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let seed: u64 = args.first().and_then(|s| s.parse().ok()).unwrap_or(7);
    let setting = match args.get(1).map(String::as_str) {
        Some("desert") => Setting::Desert,
        Some("tundra") => Setting::Tundra,
        _ => Setting::Taiga,
    };
    let peace: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(180);
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/war_preview");
    fs::create_dir_all(&out).expect("output directory");

    let started = Instant::now();
    let map = Map::generate(&MapConfig {
        width: 1280,
        height: 800,
        seed,
        setting,
        nations: 32,
    });
    println!(
        "map: {:?}, {} land cells",
        started.elapsed(),
        map.land_cells
    );
    let mut world = World::new(
        map,
        MatchConfig {
            seed,
            ..MatchConfig::default()
        },
    );
    world.begin();

    let mut run = Run {
        world,
        out,
        times: Vec::new(),
        wars: Vec::new(),
        filled: None,
    };
    for second in [20, 45, 90, 135, peace] {
        run.until(second.min(peace), false);
        run.picture(&format!("peace_{second:03}s"), None);
    }
    run.report("after expansion");

    // Follow the first war closely.
    let pair = run.showcase_pair();
    if let Some((attacker, defender)) = pair {
        let commands = [
            (attacker, Command::SetCommitment(75)),
            (attacker, Command::Attack { target: defender }),
        ];
        run.describe(attacker, "attacker");
        run.describe(defender, "defender");
        let view = run.view(&[attacker, defender]);
        run.picture("duel_000s", Some(view));
        run.step(&commands);
        for n in 1..=8 {
            run.until(peace + n * 6, false);
            run.picture(&format!("duel_{:03}s", n * 6), Some(view));
            run.describe(attacker, "attacker");
            run.describe(defender, "defender");
        }
    }
    for n in 1..=8 {
        run.until(peace + 48 + n * 45, true);
        run.picture(&format!("war_{:03}s", n * 45), None);
        run.report(&format!("war +{}s", n * 45));
        if run.world.winner().is_some() {
            break;
        }
    }
    run.summary();
    stress(seed, setting, peace);
}

/// Every nation attacking every neighbour at once: the most fronts there can be.
fn stress(seed: u64, setting: Setting, peace: u64) {
    let map = Map::generate(&MapConfig {
        width: 1280,
        height: 800,
        seed,
        setting,
        nations: 32,
    });
    let mut world = World::new(map, MatchConfig::default());
    world.begin();
    for _ in 0..peace * u64::from(TICKS_PER_SECOND) {
        world.step(&[]);
    }
    let mut times = Vec::new();
    let mut most = 0;
    for tick in 0..600 {
        let mut commands = Vec::new();
        if tick % 20 == 0 {
            for n in world.nations().iter().filter(|n| n.alive) {
                commands.push((n.id, Command::SetCommitment(90)));
                for other in world.neighbours(n.id) {
                    commands.push((
                        n.id,
                        Command::Attack {
                            target: other.nation,
                        },
                    ));
                }
            }
        }
        let started = Instant::now();
        world.step(&commands);
        times.push(started.elapsed());
        most = most.max(world.attacks().len());
    }
    times.sort_unstable();
    let total: Duration = times.iter().sum();
    println!(
        "all-out war: up to {most} attacks; mean {:?}, p99 {:?}, worst {:?}",
        total / times.len() as u32,
        times[times.len() * 99 / 100],
        times[times.len() - 1],
    );
}

struct Run {
    world: World,
    out: PathBuf,
    times: Vec<Duration>,
    /// Attacker, defender, start tick.
    wars: Vec<(NationId, NationId, u64)>,
    filled: Option<u64>,
}

impl Run {
    fn step(&mut self, commands: &[(NationId, Command)]) {
        let started = Instant::now();
        self.world.step(commands);
        self.times.push(started.elapsed());
        let tick = self.world.tick();
        for &event in self.world.events() {
            match event {
                Event::WarStarted { attacker, defender } => {
                    self.wars.push((attacker, defender, tick));
                }
                Event::NationEliminated { nation, by, .. } => {
                    let since = self
                        .wars
                        .iter()
                        .find(|w| Some(w.0) == by && w.1 == nation)
                        .map(|w| (tick - w.2) / u64::from(TICKS_PER_SECOND));
                    println!(
                        "  {}s: nation {nation} eliminated by {by:?}, {since:?}s after first attack",
                        tick / u64::from(TICKS_PER_SECOND)
                    );
                }
                Event::Victory { nation } => println!(
                    "  {}s: nation {nation} wins",
                    tick / u64::from(TICKS_PER_SECOND)
                ),
                _ => {}
            }
        }
    }

    fn until(&mut self, second: u64, scripted: bool) {
        while self.world.tick() < second * u64::from(TICKS_PER_SECOND)
            && self.world.winner().is_none()
        {
            let commands = if scripted && self.world.tick().is_multiple_of(30) {
                orders(&self.world)
            } else {
                Vec::new()
            };
            self.step(&commands);
            if self.filled.is_none() && self.world.tick().is_multiple_of(50) {
                let held: u32 = self.world.nations().iter().map(|n| n.land).sum();
                if u64::from(held) * 100 >= u64::from(self.world.map().land_cells) * 90 {
                    self.filled = Some(self.world.tick() / u64::from(TICKS_PER_SECOND));
                }
            }
        }
    }

    /// The pair of neighbours with the longest border among similar sizes.
    fn showcase_pair(&self) -> Option<(NationId, NationId)> {
        let mut best = None;
        for a in self.world.nations() {
            for n in self.world.neighbours(a.id) {
                let Some(b) = self.world.nation(n.nation) else {
                    continue;
                };
                let ratio = a.land as f32 / b.land.max(1) as f32;
                if (0.7..1.4).contains(&ratio) && a.troops >= b.troops {
                    let score = n.border + (a.land + b.land) / 300;
                    if best.is_none_or(|(s, _, _)| score > s) {
                        best = Some((score, a.id, b.id));
                    }
                }
            }
        }
        best.map(|(_, a, b)| (a, b))
    }

    fn describe(&self, id: NationId, role: &str) {
        let s = self.world.stats(id).expect("nation");
        let attack = self
            .world
            .attacks()
            .iter()
            .find(|a| a.attacker == id && matches!(a.target, Target::Nation(_)));
        println!(
            "  {role} {id}: land {} troops {:.0}/{:.0} committed {:.0} reserve {:.0} {}",
            s.land,
            s.troops,
            s.max_troops,
            s.committed,
            s.reserve,
            attack.map_or(String::new(), |a| format!(
                "front {:.0} v {:.0}, {:.0} cells/s",
                a.attacker_strength, a.defender_strength, a.rate
            ))
        );
    }

    fn report(&self, label: &str) {
        let living: Vec<_> = self.world.nations().iter().filter(|n| n.alive).collect();
        let held: u32 = living.iter().map(|n| n.land).sum();
        let top = living.iter().map(|n| n.land).max().unwrap_or(0);
        println!(
            "{label}: t={}s living {} held {:.0}% leader {:.0}% attacks {}",
            self.world.tick() / u64::from(TICKS_PER_SECOND),
            living.len(),
            100.0 * held as f32 / self.world.map().land_cells as f32,
            100.0 * top as f32 / self.world.map().land_cells as f32,
            self.world.attacks().len(),
        );
    }

    fn summary(&mut self) {
        let mut times = std::mem::take(&mut self.times);
        times.sort_unstable();
        let total: Duration = times.iter().sum();
        println!(
            "steps {}: mean {:?}, p99 {:?}, worst {:?}; 90% of land held at {:?}s",
            times.len(),
            total / times.len().max(1) as u32,
            times[times.len() * 99 / 100],
            times.last().expect("steps"),
            self.filled,
        );
        println!("pictures in {}", self.out.display());
    }

    /// A rectangle around the given nations: left, top, width, height.
    fn view(&self, ids: &[NationId]) -> [usize; 4] {
        let width = self.world.map().width as usize;
        let height = self.world.map().height as usize;
        let (mut x0, mut y0, mut x1, mut y1) = (width, height, 0, 0);
        for (i, owner) in self.world.owner().iter().enumerate() {
            if ids.contains(owner) {
                let (x, y) = (i % width, i / width);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
        let (x0, y0) = (x0.saturating_sub(10), y0.saturating_sub(10));
        [
            x0,
            y0,
            (x1 + 10).min(width) - x0,
            (y1 + 10).min(height) - y0,
        ]
    }

    fn picture(&self, name: &str, view: Option<[usize; 4]>) {
        let map = self.world.map();
        let width = map.width as usize;
        let [left, top, w, h] = view.unwrap_or([0, 0, width, map.height as usize]);
        // Enlarge close views so single cells can be judged.
        let zoom = (900 / w.max(h)).clamp(1, 5);
        let owner = self.world.owner();
        let mut pixels = Vec::with_capacity(w * h * zoom * zoom * 3);
        for py in 0..h * zoom {
            for px in 0..w * zoom {
                let (x, y) = (left + px / zoom, top + py / zoom);
                let i = y * width + x;
                let terrain = map.terrain[i];
                let border = owner[i] != 0
                    && [(x + 1, y), (x, y + 1)].into_iter().any(|(nx, ny)| {
                        nx < width
                            && ny < map.height as usize
                            && owner[ny * width + nx] != owner[i]
                            && !map.terrain[ny * width + nx].is_water()
                    });
                let shade = match terrain {
                    Terrain::Mountain => 0.7,
                    Terrain::Hills => 0.85,
                    Terrain::Forest => 0.8,
                    _ => 1.0,
                };
                let mut color = if terrain.is_water() {
                    [70, 105, 140]
                } else if self.world.waste()[i] != Waste::None {
                    [80, 70, 60]
                } else if owner[i] == 0 {
                    [222, 214, 190]
                } else {
                    nation_color(owner[i])
                };
                if !terrain.is_water() {
                    color = color.map(|c| (f32::from(c) * shade) as u8);
                }
                if border {
                    color = [25, 20, 18];
                }
                if self.world.is_cut_off(i) && (px + py) % 4 < 2 {
                    color = [255, 255, 255];
                }
                pixels.extend_from_slice(&color);
            }
        }
        write_png(
            &self.out.join(format!("{name}.png")),
            (w * zoom) as u32,
            (h * zoom) as u32,
            &pixels,
        )
        .expect("write picture");
    }
}

/// Idle nations attack their weakest neighbour; losers pull back.
fn orders(world: &World) -> Vec<(NationId, Command)> {
    let mut commands = Vec::new();
    for n in world.nations().iter().filter(|n| n.alive) {
        let busy = world.attacks().iter().any(|a| a.attacker == n.id);
        let fill = n.troops / n.max_troops();
        if busy || fill < 0.55 {
            continue;
        }
        let weakest = world
            .neighbours(n.id)
            .filter_map(|x| world.nation(x.nation))
            .min_by(|a, b| a.troops.total_cmp(&b.troops));
        if let Some(target) = weakest
            && n.troops > target.troops * 1.25
        {
            commands.push((n.id, Command::SetCommitment(70)));
            commands.push((n.id, Command::Attack { target: target.id }));
        }
    }
    commands
}

/// Well separated hues for up to 60 nations.
fn nation_color(id: NationId) -> [u8; 3] {
    let hue = (f32::from(id) * 0.618_034).fract() * 6.0;
    let value = [235.0, 185.0, 140.0][usize::from(id) % 3];
    let x = 1.0 - (hue % 2.0 - 1.0).abs();
    let rgb = match hue as u32 {
        0 => [1.0, x, 0.0],
        1 => [x, 1.0, 0.0],
        2 => [0.0, 1.0, x],
        3 => [0.0, x, 1.0],
        4 => [x, 0.0, 1.0],
        _ => [1.0, 0.0, x],
    };
    rgb.map(|c| (value * (0.3 + 0.7 * c)) as u8)
}

/// An RGB PNG with stored (uncompressed) data.
fn write_png(path: &Path, width: u32, height: u32, rgb: &[u8]) -> std::io::Result<()> {
    fn crc(data: &[u8]) -> u32 {
        let mut table = [0u32; 256];
        for (n, slot) in table.iter_mut().enumerate() {
            let mut c = n as u32;
            for _ in 0..8 {
                c = if c & 1 == 1 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            *slot = c;
        }
        !data.iter().fold(!0u32, |c, &byte| {
            table[usize::from(c as u8 ^ byte)] ^ (c >> 8)
        })
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let sum = crc(&out[start..]);
        out.extend_from_slice(&sum.to_be_bytes());
    }

    let row = width as usize * 3;
    let mut raw = Vec::with_capacity((row + 1) * height as usize);
    for line in rgb.chunks(row) {
        raw.push(0);
        raw.extend_from_slice(line);
    }
    let mut zlib = vec![0x78, 0x01];
    let blocks = raw.chunks(65_535).count();
    for (i, block) in raw.chunks(65_535).enumerate() {
        zlib.push(u8::from(i + 1 == blocks));
        let len = block.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend_from_slice(&(b << 16 | a).to_be_bytes());

    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    fs::File::create(path)?.write_all(&out)
}
