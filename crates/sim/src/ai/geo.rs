//! Facts about the map that never change: landmasses, seas and their shores.

use crate::map::Map;

/// Shore cells remembered per landmass.
const SHORES: usize = 24;
/// Pieces of water smaller than this are no use to boats here.
const SEA_CELLS: u32 = 60;

pub(super) struct Landmass {
    pub cells: u32,
    /// Whether anyone started on it.
    pub settled: bool,
    /// Sample shore cells, spread along the coast, with the sea each faces.
    pub shores: Vec<(u32, u32)>,
}

pub(super) struct Geo {
    pub width: u32,
    pub height: u32,
    /// Landmass of each cell plus one; 0 on water.
    land: Vec<u32>,
    /// Sea of each water cell plus one; 0 on land and on puddles.
    sea: Vec<u32>,
    pub masses: Vec<Landmass>,
}

/// Labels the 4-connected pieces of the cells for which `inside` holds.
fn pieces(width: usize, inside: &[bool]) -> (Vec<u32>, Vec<u32>) {
    let mut label = vec![0u32; inside.len()];
    let mut sizes = Vec::new();
    let mut stack = Vec::new();
    for start in 0..inside.len() {
        if !inside[start] || label[start] != 0 {
            continue;
        }
        let id = sizes.len() as u32 + 1;
        let mut size = 0;
        label[start] = id;
        stack.push(start);
        while let Some(i) = stack.pop() {
            size += 1;
            let x = i % width;
            let around = [
                (x > 0).then(|| i - 1),
                (x + 1 < width).then(|| i + 1),
                i.checked_sub(width),
                (i + width < inside.len()).then(|| i + width),
            ];
            for n in around.into_iter().flatten() {
                if inside[n] && label[n] == 0 {
                    label[n] = id;
                    stack.push(n);
                }
            }
        }
        sizes.push(size);
    }
    (label, sizes)
}

impl Geo {
    pub fn new(map: &Map) -> Self {
        let width = map.width as usize;
        let dry: Vec<bool> = map.terrain.iter().map(|t| !t.is_water()).collect();
        let wet: Vec<bool> = dry.iter().map(|&d| !d).collect();
        let (land, land_sizes) = pieces(width, &dry);
        let (mut sea, sea_sizes) = pieces(width, &wet);
        for s in &mut sea {
            if *s != 0 && sea_sizes[*s as usize - 1] < SEA_CELLS {
                *s = 0;
            }
        }
        let mut coast: Vec<Vec<(u32, u32)>> = vec![Vec::new(); land_sizes.len()];
        for i in 0..dry.len() {
            if !dry[i] {
                continue;
            }
            let x = i % width;
            let around = [
                (x > 0).then(|| i - 1),
                (x + 1 < width).then(|| i + 1),
                i.checked_sub(width),
                (i + width < dry.len()).then(|| i + width),
            ];
            if let Some(n) = around.into_iter().flatten().find(|&n| sea[n] != 0) {
                coast[land[i] as usize - 1].push((i as u32, sea[n]));
            }
        }
        let mut masses: Vec<Landmass> = land_sizes
            .iter()
            .zip(coast)
            .map(|(&cells, shore)| {
                let step = shore.len().div_ceil(SHORES).max(1);
                Landmass {
                    cells,
                    settled: false,
                    shores: shore.into_iter().step_by(step).collect(),
                }
            })
            .collect();
        for &[x, y] in &map.spawns {
            let at = land[map.index(x, y)];
            if at != 0 {
                masses[at as usize - 1].settled = true;
            }
        }
        Self {
            width: map.width,
            height: map.height,
            land,
            sea,
            masses,
        }
    }

    pub fn mass_of(&self, cell: u32) -> Option<usize> {
        (self.land[cell as usize] as usize).checked_sub(1)
    }

    /// The seas within `reach` cells of a shore cell (at most three).
    pub fn seas_near(&self, cell: u32, reach: i32) -> impl Iterator<Item = u32> {
        let (x, y) = ((cell % self.width) as i32, (cell / self.width) as i32);
        let mut found = [0u32; 3];
        let mut count = 0;
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1)] {
            for r in 1..=reach {
                let (nx, ny) = (x + dx * r, y + dy * r);
                if nx < 0 || ny < 0 || nx >= self.width as i32 || ny >= self.height as i32 {
                    break;
                }
                let s = self.sea[(ny as u32 * self.width + nx as u32) as usize];
                if s != 0 && count < 3 && !found[..count].contains(&s) {
                    found[count] = s;
                    count += 1;
                }
            }
        }
        found.into_iter().take(count)
    }

    pub fn distance(&self, a: u32, b: u32) -> f32 {
        let dx = (a % self.width).abs_diff(b % self.width) as f32;
        let dy = (a / self.width).abs_diff(b / self.width) as f32;
        (dx * dx + dy * dy).sqrt()
    }
}
