//! The guarantees of design section 2, checked over many maps.

use super::grid::Grid;
use super::land::{MIN_LAND, MIN_WATER, island_limit};
use super::{Map, MapConfig, Setting, Terrain};

const SETTINGS: [Setting; 3] = [Setting::Taiga, Setting::Desert, Setting::Tundra];

fn make(seed: u64, setting: Setting, width: u32, height: u32, nations: usize) -> Map {
    Map::generate(&MapConfig {
        width,
        height,
        seed,
        setting,
        nations,
    })
}

fn check(map: &Map, nations: usize) {
    let what = format!(
        "seed {} {:?} {}x{} {nations}",
        map.seed, map.setting, map.width, map.height
    );
    let grid = Grid {
        w: map.width as usize,
        h: map.height as usize,
    };
    let n = grid.len();
    assert_eq!(map.terrain.len(), n, "{what}");
    assert_eq!(map.elevation.len(), n, "{what}");

    let dry: Vec<bool> = map.terrain.iter().map(|t| !t.is_water()).collect();
    let land = dry.iter().filter(|&&d| d).count();
    assert_eq!(land, map.land_cells as usize, "{what}");
    let fraction = land as f64 / n as f64;
    assert!((0.45..=0.75).contains(&fraction), "{what}: land {fraction}");

    let (labels, sizes) = grid.components(&dry);
    assert!(
        sizes[1..].iter().all(|&s| s >= MIN_LAND),
        "{what}: islet in {sizes:?}"
    );
    let wet: Vec<bool> = dry.iter().map(|&d| !d).collect();
    let (_, water_sizes) = grid.components(&wet);
    assert!(
        water_sizes[1..].iter().all(|&s| s >= MIN_WATER),
        "{what}: puddle in {water_sizes:?}"
    );

    // Elevation agrees with terrain and has no cliffs.
    let hill = if map.setting == Setting::Tundra {
        super::relief::TUNDRA_HILL
    } else {
        super::relief::HILL
    };
    for i in 0..n {
        let (t, e) = (map.terrain[i], map.elevation[i]);
        if t.is_water() {
            assert!((-1. ..0.).contains(&e), "{what}: {t:?} at {e}");
        } else {
            assert!(e > 0. && e <= 1., "{what}: {t:?} at {e}");
            match t {
                Terrain::Mountain => assert!(e >= 0.39, "{what}: mountain at {e}"),
                Terrain::Hills => assert!(e >= hill - 0.01, "{what}: hills at {e}"),
                Terrain::Ice => assert!(e < 0.01, "{what}: ice at {e}"),
                _ => assert!(e <= hill + 0.01, "{what}: {t:?} at {e}"),
            }
            for j in grid.neighbours(i).filter(|&j| dry[j]) {
                let step = (e - map.elevation[j]).abs();
                assert!(step < 0.11, "{what}: step of {step}");
            }
        }
    }

    // Rivers, frozen or not, drain into a sea or lake.
    let sea: Vec<bool> = map
        .terrain
        .iter()
        .map(|t| matches!(t, Terrain::DeepWater | Terrain::ShallowWater))
        .collect();
    let stream: Vec<bool> = map
        .terrain
        .iter()
        .map(|&t| matches!(t, Terrain::River | Terrain::Ice))
        .collect();
    let (streams, stream_sizes) = grid.components(&stream);
    let mut reaches = vec![false; stream_sizes.len()];
    for i in 0..n {
        if stream[i] && grid.neighbours(i).any(|j| sea[j]) {
            reaches[streams[i] as usize] = true;
        }
    }
    assert!(
        reaches[1..].iter().all(|&r| r),
        "{what}: a river is cut off"
    );

    // Spawns.
    assert_eq!(map.spawns.len(), nations, "{what}");
    let mut held = vec![false; sizes.len()];
    for (k, &[x, y]) in map.spawns.iter().enumerate() {
        let i = map.index(x, y);
        assert!(dry[i], "{what}: spawn in water");
        assert!(
            !map.spawns[..k].contains(&[x, y]),
            "{what}: shared spawn {x},{y}"
        );
        assert!(
            sizes[labels[i] as usize] > island_limit(n),
            "{what}: spawn on an island"
        );
        held[labels[i] as usize] = true;
    }
    let covered: u32 = (1..sizes.len())
        .filter(|&c| held[c])
        .map(|c| sizes[c])
        .sum();
    assert!(
        covered as f64 >= 0.7 * land as f64,
        "{what}: spawns reach {covered} of {land}"
    );

    // Room to grow and separation, scaled to each nation's fair share.
    let share = land as f32 / nations.max(1) as f32;
    let apart = share.sqrt() * 0.32;
    let radius = (share.sqrt() * 0.5).clamp(3., 24.) as i64;
    for (k, &[x, y]) in map.spawns.iter().enumerate() {
        for &[ox, oy] in &map.spawns[..k] {
            let (dx, dy) = (x as f32 - ox as f32, y as f32 - oy as f32);
            let d = (dx * dx + dy * dy).sqrt();
            assert!(d >= apart, "{what}: spawns {d} apart, want {apart}");
        }
        // Land connected to the spawn within `radius`.
        let start = map.index(x, y);
        let mut seen = std::collections::BTreeSet::from([start]);
        let mut stack = vec![start];
        while let Some(i) = stack.pop() {
            for j in grid.neighbours(i) {
                let dx = (j % grid.w) as i64 - i64::from(x);
                let dy = (j / grid.w) as i64 - i64::from(y);
                if dry[j] && dx * dx + dy * dy <= radius * radius && seen.insert(j) {
                    stack.push(j);
                }
            }
        }
        let disc = 3 * radius * radius;
        assert!(
            seen.len() as i64 >= disc / 4,
            "{what}: spawn {x},{y} has {} of {disc} cells",
            seen.len()
        );
    }
}

#[test]
fn small_maps_keep_every_guarantee() {
    for setting in SETTINGS {
        for seed in 0..40 {
            let nations = [2, 3, 7, 12, 24, 60][seed as usize % 6];
            check(&make(seed, setting, 160, 100, nations), nations);
        }
    }
}

#[test]
fn odd_and_mid_sizes_keep_every_guarantee() {
    for setting in SETTINGS {
        for seed in 0..5 {
            for (w, h) in [(161, 101), (333, 517), (640, 400)] {
                let nations = [2, 12, 60][seed as usize % 3];
                check(&make(1000 + seed, setting, w, h, nations), nations);
            }
        }
    }
}

/// Seeds that once broke a guarantee.
#[test]
fn old_failures_stay_fixed() {
    check(&make(910_685, Setting::Tundra, 160, 100, 12), 12);
    check(&make(791_901, Setting::Tundra, 161, 333, 32), 32);
}

#[test]
fn large_maps_keep_every_guarantee() {
    for (k, setting) in SETTINGS.into_iter().enumerate() {
        check(&make(k as u64 + 77, setting, 1280, 800, 32), 32);
    }
    check(&make(u64::MAX, Setting::Taiga, 960, 600, 60), 60);
}

#[test]
fn the_same_config_gives_the_same_map() {
    for setting in SETTINGS {
        let a = make(9, setting, 320, 200, 10);
        assert_eq!(a, make(9, setting, 320, 200, 10));
        let b = make(10, setting, 320, 200, 10);
        assert_ne!(a.terrain, b.terrain, "{setting:?} ignores the seed");
    }
}

/// Pins the output, so a change in platform or code that would break shared
/// seeds is noticed. Update the numbers when the generator changes on purpose.
#[test]
fn shared_seeds_are_stable() {
    let digests = SETTINGS.map(|setting| {
        let map = make(2024, setting, 320, 200, 10);
        let bytes = map
            .terrain
            .iter()
            .map(|&t| t as u64)
            .chain(map.elevation.iter().map(|e| u64::from(e.to_bits())))
            .chain(map.spawns.iter().flatten().map(|&v| u64::from(v)));
        bytes.fold(0xcbf2_9ce4_8422_2325u64, |h, v| {
            (h ^ v).wrapping_mul(0x100_0000_01b3)
        })
    });
    assert_eq!(
        digests,
        [
            0xf595_877e_8daf_1707,
            0x0018_a4e6_b857_28f3,
            0x4391_0988_b69f_ec2a
        ],
        "digests are {digests:x?}"
    );
}

#[test]
fn settings_look_different() {
    let share = |setting, wanted: &[Terrain]| {
        let map = make(5, setting, 640, 400, 12);
        let n = map.terrain.iter().filter(|t| wanted.contains(t)).count();
        n as f32 / map.land_cells as f32
    };
    use Terrain::*;
    assert!(share(Setting::Taiga, &[Forest]) > 0.08);
    assert!(share(Setting::Taiga, &[Mountain]) > 0.02);
    assert!(share(Setting::Taiga, &[Sand, Ice, Snow, RedGrass]) == 0.);
    assert!(share(Setting::Desert, &[Sand, Sandstone]) > 0.8);
    assert!(share(Setting::Desert, &[Forest, Plains]) < 0.08);
    assert!(share(Setting::Desert, &[Ice]) == 0.);
    assert!(share(Setting::Tundra, &[Plains, RedGrass]) > 0.7);
    assert!(share(Setting::Tundra, &[Snow]) > 0.02);
    assert!(share(Setting::Tundra, &[Mountain, Forest, Sand]) == 0.);
    let desert = make(5, Setting::Desert, 640, 400, 12);
    assert!(!desert.terrain.contains(&River));
}

struct Island {
    cells: u32,
    /// Spawns on mainland that shares a sea with this island.
    rivals: usize,
}

/// Every land body nobody starts on by design.
fn islands_of(map: &Map) -> Vec<Island> {
    let grid = Grid {
        w: map.width as usize,
        h: map.height as usize,
    };
    let dry: Vec<bool> = map.terrain.iter().map(|t| !t.is_water()).collect();
    let (labels, sizes) = grid.components(&dry);
    let wet: Vec<bool> = dry.iter().map(|&d| !d).collect();
    let (seas, _) = grid.components(&wet);
    let mut touching = vec![std::collections::BTreeSet::new(); sizes.len()];
    for i in (0..grid.len()).filter(|&i| dry[i]) {
        for j in grid.neighbours(i).filter(|&j| wet[j]) {
            touching[labels[i] as usize].insert(seas[j]);
        }
    }
    let limit = island_limit(grid.len());
    (1..sizes.len())
        .filter(|&c| sizes[c] <= limit)
        .map(|c| Island {
            cells: sizes[c],
            rivals: map
                .spawns
                .iter()
                .filter(|&&[x, y]| {
                    let home = labels[map.index(x, y)] as usize;
                    !touching[home].is_disjoint(&touching[c])
                })
                .count(),
        })
        .collect()
}

/// Counts, sizes and access of islands over `seeds` maps of each setting.
fn island_survey(width: u32, height: u32, nations: usize, seeds: u64, at_least: usize) {
    for setting in SETTINGS {
        let mut counts = Vec::new();
        let mut cells = Vec::new();
        let mut contested = 0;
        for seed in 0..seeds {
            let found = islands_of(&make(seed, setting, width, height, nations));
            counts.push(found.len());
            contested += found.iter().filter(|i| i.rivals >= 2).count();
            cells.extend(found.iter().map(|i| i.cells));
        }
        counts.sort_unstable();
        cells.sort_unstable();
        let enough = counts.iter().filter(|&&c| c >= at_least).count();
        let pick = |v: &[u32], q: usize| v.get(v.len().saturating_sub(1) * q / 100).copied();
        println!(
            "{width}x{height} {setting:?}: islands per map min {} median {} max {}; \
             {enough}/{seeds} maps have {at_least}+; cells p0 {:?} p25 {:?} p50 {:?} p75 {:?} \
             p100 {:?}; {contested}/{} reachable by 2+ nations",
            counts[0],
            counts[counts.len() / 2],
            counts[counts.len() - 1],
            pick(&cells, 0),
            pick(&cells, 25),
            pick(&cells, 50),
            pick(&cells, 75),
            pick(&cells, 100),
            cells.len()
        );
        assert!(enough * 4 >= seeds as usize * 3, "{setting:?}: {counts:?}");
        assert!(contested * 100 >= cells.len() * 95, "{setting:?}");
    }
}

#[test]
fn most_maps_have_islands_that_nations_can_race_for() {
    island_survey(640, 400, 12, 10, 3);
}

#[test]
#[ignore = "takes minutes"]
fn island_distribution() {
    island_survey(1280, 800, 32, 60, 4);
    island_survey(960, 600, 22, 60, 3);
    island_survey(640, 400, 12, 100, 3);
    island_survey(160, 100, 4, 300, 1);
}

/// The long sweep: `cargo test --release -p salient-sim map::tests::sweep --
/// --ignored`.
#[test]
#[ignore = "takes minutes"]
fn sweep() {
    let sizes = [
        (160, 100),
        (161, 333),
        (400, 250),
        (640, 400),
        (960, 600),
        (1280, 800),
    ];
    let mut failures = Vec::new();
    let mut maps = 0;
    for setting in SETTINGS {
        for (s, &(w, h)) in sizes.iter().enumerate() {
            let seeds = if w >= 960 {
                25
            } else if w >= 640 {
                60
            } else {
                300
            };
            for seed in 0..seeds {
                let nations = [2, 3, 5, 12, 22, 32, 45, 60][(seed as usize + s) % 8];
                let seed = seed * 7919 + s as u64;
                maps += 1;
                let result = std::panic::catch_unwind(|| {
                    check(&make(seed, setting, w, h, nations), nations);
                });
                if result.is_err() {
                    failures.push((seed, setting, w, h, nations));
                }
            }
        }
    }
    println!("{maps} maps, {} failed", failures.len());
    assert!(failures.is_empty(), "{failures:?}");
}
