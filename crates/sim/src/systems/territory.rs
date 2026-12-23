//! Who holds which cell: incremental borders and contacts, spawns, the ragged
//! capture order, expansion into neutral land and the spread-out supply scan.

use crate::balance::*;
use crate::map::Map;
use crate::rng::Rng;
use crate::state::{MAX_NATIONS, NationId, Target, Waste, World};

use super::buildings::BuildingKind;

/// Contact category of wasteland cells.
pub(crate) const WASTE_CONTACT: u8 = MAX_NATIONS as u8 + 1;
/// Contact category of water cells.
const WATER_CONTACT: u8 = MAX_NATIONS as u8 + 2;
const CATEGORIES: usize = MAX_NATIONS + 3;
const NOT_BORDER: u32 = u32::MAX;

/// Calls `f` with each of the up to four edge neighbours of a cell.
#[inline]
pub(crate) fn neighbours4(width: usize, height: usize, i: usize, mut f: impl FnMut(usize)) {
    let (x, y) = (i % width, i / width);
    if x > 0 {
        f(i - 1);
    }
    if x + 1 < width {
        f(i + 1);
    }
    if y > 0 {
        f(i - width);
    }
    if y + 1 < height {
        f(i + width);
    }
}

pub(crate) struct Grid {
    width: usize,
    height: usize,
    water: Vec<bool>,
    pub owner: Vec<NationId>,
    pub waste: Vec<Waste>,
    /// Who held a wasted cell, or 0.
    pub ghost: Vec<NationId>,
    /// Cut off from supply, as of the last scan of the owner.
    pub cut: Vec<bool>,
    /// Id of the building on a cell, or 0.
    pub structure: Vec<u32>,
    /// Serial of the landing whose beachhead a cell belongs to, or 0.
    pub beach: Vec<u32>,
    pub changed: Vec<u32>,
    changed_at: Vec<u32>,
    generation: u32,
    /// `contacts[n][c]`: cell edges between nation `n` and category `c`.
    contacts: Vec<[u32; CATEGORIES]>,
    /// Per nation, its cells touching anything it does not hold.
    borders: Vec<Vec<u32>>,
    /// Position of a cell in its owner's border list.
    slot: Vec<u32>,
    /// Smoothed seeded noise, for tongues and salients.
    surge: Vec<f32>,
}

impl Grid {
    pub fn new(map: &Map, rng: &mut Rng) -> Self {
        let (width, height) = (map.width as usize, map.height as usize);
        let cells = width * height;
        Self {
            width,
            height,
            water: map.terrain.iter().map(|t| t.is_water()).collect(),
            owner: vec![0; cells],
            waste: vec![Waste::None; cells],
            ghost: vec![0; cells],
            cut: vec![false; cells],
            beach: vec![0; cells],
            structure: vec![0; cells],
            changed: Vec::new(),
            changed_at: vec![0; cells],
            generation: 0,
            contacts: vec![[0; CATEGORIES]; MAX_NATIONS + 1],
            borders: vec![Vec::new(); MAX_NATIONS + 1],
            slot: vec![NOT_BORDER; cells],
            surge: surge_field(width, height, rng),
        }
    }

    pub fn begin_changes(&mut self) {
        self.changed.clear();
        self.generation += 1;
    }

    /// Whether `taker` borders wasteland that was `of`'s.
    pub fn craters_of(&self, taker: NationId, of: NationId) -> bool {
        if self.contacts[usize::from(taker)][usize::from(WASTE_CONTACT)] == 0 {
            return false;
        }
        self.borders[usize::from(taker)].iter().any(|&cell| {
            let mut found = false;
            neighbours4(self.width, self.height, cell as usize, |n| {
                found |= self.waste[n] != Waste::None && self.ghost[n] == of;
            });
            found
        })
    }

    pub fn contact(&self, nation: NationId, category: u8) -> u32 {
        self.contacts[usize::from(nation)][usize::from(category)]
    }

    pub fn border(&self, nation: NationId) -> &[u32] {
        &self.borders[usize::from(nation)]
    }

    pub fn surrounder(&self, nation: NationId, nations: usize) -> Option<NationId> {
        let row = &self.contacts[usize::from(nation)];
        if row[0] > 0 || row[usize::from(WASTE_CONTACT)] > 0 || row[usize::from(WATER_CONTACT)] > 0
        {
            return None;
        }
        let mut found = None;
        for other in (1..=nations).filter(|&o| o != usize::from(nation) && row[o] > 0) {
            if found.replace(other as NationId).is_some() {
                return None;
            }
        }
        found
    }

    fn category(&self, i: usize) -> u8 {
        if self.water[i] {
            WATER_CONTACT
        } else if self.waste[i] != Waste::None {
            WASTE_CONTACT
        } else {
            self.owner[i]
        }
    }

    /// Adds or removes the contacts on the edge between two cells.
    fn count_edge(&mut self, a: u8, b: u8, add: bool) {
        if a == b {
            return;
        }
        for (x, y) in [(a, b), (b, a)] {
            // Only nations keep a tally.
            if x >= 1 && usize::from(x) <= MAX_NATIONS {
                let slot = &mut self.contacts[usize::from(x)][usize::from(y)];
                if add {
                    *slot += 1;
                } else {
                    *slot -= 1;
                }
            }
        }
    }

    fn remove_border(&mut self, i: usize) {
        let at = self.slot[i];
        if at == NOT_BORDER {
            return;
        }
        let list = &mut self.borders[usize::from(self.owner[i])];
        list.swap_remove(at as usize);
        if let Some(&moved) = list.get(at as usize) {
            self.slot[moved as usize] = at;
        }
        self.slot[i] = NOT_BORDER;
    }

    fn refresh_border(&mut self, i: usize) {
        let owner = self.owner[i];
        let mut touches = false;
        if owner != 0 {
            // Coast and map edge count too, so that every separate piece of a
            // nation, such as a whole island, has cells in the list.
            let (x, y) = (i % self.width, i / self.width);
            touches = x == 0 || y == 0 || x + 1 == self.width || y + 1 == self.height;
            neighbours4(self.width, self.height, i, |n| {
                touches |= self.water[n] || self.owner[n] != owner;
            });
        }
        if !touches {
            self.remove_border(i);
        } else if self.slot[i] == NOT_BORDER {
            let list = &mut self.borders[usize::from(owner)];
            self.slot[i] = list.len() as u32;
            list.push(i as u32);
        }
    }

    /// Changes a land cell, keeping contacts, borders and the change list right.
    /// Callers must keep nation land counts (see [`set_cell`]).
    fn write(&mut self, i: usize, owner: NationId, waste: Waste) {
        let (width, height) = (self.width, self.height);
        let old = self.category(i);
        self.remove_border(i);
        self.owner[i] = owner;
        self.waste[i] = waste;
        self.cut[i] = false;
        self.beach[i] = 0;
        let new = self.category(i);
        // The map edge shuts a nation in no more than water does: without
        // this, two nations splitting an island-free map surround each other.
        let edges = usize::from(i.is_multiple_of(width))
            + usize::from(i % width == width - 1)
            + usize::from(i / width == 0)
            + usize::from(i / width == height - 1);
        for _ in 0..edges {
            self.count_edge(old, WATER_CONTACT, false);
            self.count_edge(new, WATER_CONTACT, true);
        }
        if old != new {
            neighbours4(width, height, i, |n| {
                let other = self.category(n);
                self.count_edge(old, other, false);
                self.count_edge(new, other, true);
            });
        }
        self.refresh_border(i);
        neighbours4(width, height, i, |n| {
            if !self.water[n] {
                self.refresh_border(n);
            }
        });
        if self.changed_at[i] != self.generation {
            self.changed_at[i] = self.generation;
            self.changed.push(i as u32);
        }
    }
}

/// Changes a land cell's owner and waste, with every running count.
pub(crate) fn set_cell(world: &mut World, i: usize, owner: NationId, waste: Waste) {
    let old = world.grid.owner[i];
    if old == owner && world.grid.waste[i] == waste {
        return;
    }
    let beach = world.grid.beach[i];
    if beach != 0
        && let Some(landing) = world.landings.iter_mut().find(|l| l.serial == beach)
    {
        landing.cells -= 1;
    }
    if old != owner {
        if old != 0 {
            world.pockets.note_loss(i, old, world.tick);
            let nation = &mut world.nations[usize::from(old) - 1];
            nation.land -= 1;
            nation.last_taker = owner;
        }
        if owner != 0 {
            let gainer = &mut world.nations[usize::from(owner) - 1];
            gainer.land += 1;
            gainer.peak_land = gainer.peak_land.max(gainer.land);
        }
    }
    world.grid.ghost[i] = match waste {
        Waste::None => 0,
        _ if old != 0 => old,
        _ => world.grid.ghost[i],
    };
    world.grid.write(i, owner, waste);
    if world.grid.structure[i] != 0 && (old != owner || waste != Waste::None) {
        super::buildings::ground_lost(world, i, owner);
    }
}

/// Gives a nation its starting disc: land reachable from its spawn.
pub(crate) fn claim_spawn(world: &mut World, id: NationId) {
    let spawn = world.map.spawns[world.nations[usize::from(id) - 1].spawn];
    let (width, height) = (world.map.width as i32, world.map.height as i32);
    let (sx, sy) = (
        (spawn[0] as i32).min(width - 1),
        (spawn[1] as i32).min(height - 1),
    );
    let free = |world: &World, x: i32, y: i32| {
        if x < 0 || y < 0 || x >= width || y >= height {
            return None;
        }
        let i = (y * width + x) as usize;
        (!world.map.terrain[i].is_water() && world.grid.owner[i] == 0).then_some(i)
    };
    // A spawn that is somehow on water or taken starts on the nearest free land.
    let start = (0..width.max(height)).find_map(|r| {
        (-r..=r)
            .flat_map(|d| {
                [
                    (sx + d, sy - r),
                    (sx + d, sy + r),
                    (sx - r, sy + d),
                    (sx + r, sy + d),
                ]
            })
            .find_map(|(x, y)| free(world, x, y))
    });
    let Some(start) = start else { return };
    let (cx, cy) = (start as i32 % width, start as i32 / width);
    let mut stack = vec![start];
    set_cell(world, start, id, Waste::None);
    while let Some(i) = stack.pop() {
        let (x, y) = (i as i32 % width, i as i32 / width);
        for (x, y) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
            let (dx, dy) = (x - cx, y - cy);
            if dx * dx + dy * dy <= SPAWN_RADIUS * SPAWN_RADIUS
                && let Some(n) = free(world, x, y)
            {
                set_cell(world, n, id, Waste::None);
                stack.push(n);
            }
        }
    }
    world.nations[usize::from(id) - 1].centre = [cx as f32, cy as f32];
}

pub(crate) fn pick_spawn(world: &mut World, id: NationId, spawn: usize) {
    let holder = world.spawn_holder(spawn);
    if holder == id {
        return;
    }
    let previous = world.nations[usize::from(id) - 1].spawn;
    let movers = [id, holder];
    for i in 0..world.grid.owner.len() {
        if world.grid.owner[i] != 0 && movers.contains(&world.grid.owner[i]) {
            set_cell(world, i, 0, Waste::None);
        }
    }
    world.nations[usize::from(id) - 1].spawn = spawn;
    claim_spawn(world, id);
    if holder != 0 {
        world.nations[usize::from(holder) - 1].spawn = previous;
        claim_spawn(world, holder);
    }
}

/// Buffers for gathering capture candidates, reused between ticks.
pub(crate) struct Workspace {
    seen: Vec<u32>,
    stamp: u32,
    /// Candidate cells and their relative capture weights.
    pub cells: Vec<(u32, f32)>,
}

impl Workspace {
    pub fn new(map: &Map) -> Self {
        Self {
            seen: vec![0; map.terrain.len()],
            stamp: 0,
            cells: Vec::new(),
        }
    }
}

/// Collects into `world.work.cells` the land cells of `target` that touch
/// `taker` (or only its beachhead `beach`), weighted for the capture order.
pub(crate) fn gather(world: &mut World, taker: NationId, target: Target, beach: Option<u32>) {
    let World {
        grid, work, tick, ..
    } = world;
    let (width, height) = (grid.width, grid.height);
    work.cells.clear();
    work.stamp += 1;
    let wanted = |grid: &Grid, i: usize| {
        !grid.water[i]
            && match target {
                Target::Nation(id) => {
                    grid.owner[i] == id && grid.waste[i] == Waste::None
                        || id != 0 && grid.waste[i] != Waste::None && grid.ghost[i] == id
                }
                Target::Waste => grid.waste[i] != Waste::None,
            }
    };
    // Surges drift over time and differ per nation, so fronts keep changing.
    let drift = (*tick / SURGE_DRIFT_TICKS) as usize;
    let shift_x = usize::from(taker) * 131 + drift;
    let shift_y = usize::from(taker) * 71 + drift / 2;
    let mut add = |grid: &Grid, i: usize| {
        if work.seen[i] == work.stamp {
            return;
        }
        work.seen[i] = work.stamp;
        let (x, y) = (i % width, i / width);
        let mut held = 0;
        for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
            for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                held += usize::from(grid.owner[ny * width + nx] == taker);
            }
        }
        // Clearing wasteland is steady work, with no lagging sectors.
        let surge = if target == Target::Waste {
            1.0
        } else {
            grid.surge[(y + shift_y) % height * width + (x + shift_x) % width]
        };
        work.cells
            .push((i as u32, NEIGHBOUR_WEIGHT[held.min(8)] * surge));
    };
    // Walk whichever border is shorter.
    match target {
        Target::Nation(id)
            if id != 0
                && beach.is_none()
                && grid.contact(taker, WASTE_CONTACT) == 0
                && grid.border(id).len() < grid.border(taker).len() =>
        {
            for &cell in grid.border(id) {
                let i = cell as usize;
                let mut touches = false;
                neighbours4(width, height, i, |n| touches |= grid.owner[n] == taker);
                if touches && wanted(grid, i) {
                    add(grid, i);
                }
            }
        }
        _ => {
            for &cell in grid.border(taker) {
                if beach.is_some_and(|serial| grid.beach[cell as usize] != serial) {
                    continue;
                }
                neighbours4(width, height, cell as usize, |n| {
                    if wanted(grid, n) {
                        add(grid, n);
                    }
                });
            }
        }
    }
}

/// Mean weight of the gathered candidates, for turning a speed into chances.
pub(crate) fn mean_weight(work: &Workspace) -> f32 {
    let total: f32 = work.cells.iter().map(|c| c.1).sum();
    total / work.cells.len().max(1) as f32
}

/// Automatic expansion into unclaimed land.
pub(crate) fn expand(world: &mut World) {
    let count = world.nations.len();
    // Rotate who goes first so that nobody wins every tie.
    for turn in 0..count {
        let index = (turn + world.tick as usize) % count;
        let id = world.nations[index].id;
        if !world.nations[index].alive || world.grid.contact(id, 0) == 0 {
            continue;
        }
        gather(world, id, Target::Nation(0), None);
        let scale = EXPAND_SPEED * DT / mean_weight(&world.work);
        let mut spent = 0.0;
        for n in 0..world.work.cells.len() {
            let (cell, weight) = world.work.cells[n];
            let terrain = world.map.terrain[cell as usize];
            if world.rng.next_f32() < weight * scale * terrain_speed(terrain) {
                set_cell(world, cell as usize, id, Waste::None);
                super::landing::inherit(world, cell as usize, id);
                spent += EXPAND_COST * terrain_loss(terrain);
            }
        }
        world.nations[index].lose(spent);
    }
}

/// Seeded capture weights averaging near 1: broad surges that make whole
/// sectors push or lag, narrow fast channels that tongues run along, and grain.
fn surge_field(width: usize, height: usize, rng: &mut Rng) -> Vec<f32> {
    let mut field = vec![0.0; width * height];
    for (scale, share, ridged) in [
        (SURGE_SCALE, 0.45, false),
        (CHANNEL_SCALE, 0.4, true),
        (GRAIN_SCALE, 0.15, false),
    ] {
        // A lattice that wraps, so drifting across the map edge has no seam.
        let columns = ((width as f32 / scale).round() as usize).max(1);
        let rows = ((height as f32 / scale).round() as usize).max(1);
        let lattice: Vec<f32> = (0..columns * rows).map(|_| rng.next_f32()).collect();
        for y in 0..height {
            let v = y as f32 / height as f32 * rows as f32;
            let (y0, fy) = (v as usize % rows, smooth(v.fract()));
            let y1 = (y0 + 1) % rows;
            for x in 0..width {
                let u = x as f32 / width as f32 * columns as f32;
                let (x0, fx) = (u as usize % columns, smooth(u.fract()));
                let x1 = (x0 + 1) % columns;
                let at = |x: usize, y: usize| lattice[y * columns + x];
                let top = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * fx;
                let bottom = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * fx;
                let mut value = top + (bottom - top) * fy;
                if ridged {
                    // Thin lines where the noise crosses its middle.
                    value = (1.0 - (value - 0.5).abs() * 5.0).max(0.0);
                }
                field[y * width + x] += share * value;
            }
        }
    }
    for value in &mut field {
        *value = ((*value - 0.45) * SURGE_CONTRAST).exp();
    }
    field
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// A connected piece of one nation's territory, as a range of visited cells.
struct Piece {
    start: usize,
    end: usize,
    sum: [u64; 2],
    /// Holds a port or city of the nation.
    supplied: bool,
}

/// The connectivity scan of one nation at a time, a budget of cells per tick.
pub(crate) struct Scanner {
    seen: Vec<u32>,
    stamp: u32,
    nation: NationId,
    seeds: Vec<u32>,
    next_seed: usize,
    stack: Vec<u32>,
    visited: Vec<u32>,
    pieces: Vec<Piece>,
    /// Set once flooding is done: how far marking has got.
    marking: Option<usize>,
    piece: usize,
    main: Option<usize>,
    best: (f32, u32),
    last: [u64; MAX_NATIONS + 1],
}

impl Scanner {
    pub fn new(map: &Map) -> Self {
        Self {
            seen: vec![0; map.terrain.len()],
            stamp: 0,
            nation: 0,
            seeds: Vec::new(),
            next_seed: 0,
            stack: Vec::new(),
            visited: Vec::new(),
            pieces: Vec::new(),
            marking: None,
            piece: 0,
            main: None,
            best: (f32::MAX, 0),
            last: [0; MAX_NATIONS + 1],
        }
    }

    fn start(&mut self, nation: NationId, border: &[u32]) {
        self.stamp += 1;
        self.nation = nation;
        self.seeds.clear();
        self.seeds.extend_from_slice(border);
        self.next_seed = 0;
        self.visited.clear();
        self.pieces.clear();
        self.marking = None;
    }
}

/// A finished port or city of the cell's owner keeps its piece supplied.
fn is_supply_source(world: &World, cell: usize) -> bool {
    world
        .building_at(cell as u32)
        .is_some_and(|b| b.active() && matches!(b.kind, BuildingKind::Port | BuildingKind::City))
}

/// Advances the supply scan by one tick's budget.
pub(crate) fn scan(world: &mut World) {
    let mut budget = SCAN_BUDGET;
    // Bounded, so that many tiny nations cannot make one tick do everything.
    for _ in 0..8 {
        if world.scanner.nation == 0 && !start_next(world) {
            return;
        }
        if world.scanner.marking.is_none() {
            flood(world, &mut budget);
        }
        if world.scanner.marking.is_some() {
            mark(world, &mut budget);
        }
        if budget == 0 {
            return;
        }
    }
}

/// Starts on the nation that has waited longest, if any is due.
fn start_next(world: &mut World) -> bool {
    let tick = world.tick;
    let scanner = &mut world.scanner;
    let due = world
        .nations
        .iter()
        .filter(|n| n.alive && tick >= scanner.last[usize::from(n.id)] + SCAN_INTERVAL)
        .min_by_key(|n| scanner.last[usize::from(n.id)]);
    let Some(nation) = due else { return false };
    scanner.last[usize::from(nation.id)] = tick;
    scanner.start(nation.id, world.grid.border(nation.id));
    true
}

fn flood(world: &mut World, budget: &mut usize) {
    while *budget > 0 {
        let before = world.scanner.visited.len();
        if !flood_step(world) {
            return;
        }
        if world.scanner.visited.len() > before {
            *budget -= 1;
            let cell = world.scanner.visited[before] as usize;
            if world.grid.structure[cell] != 0
                && is_supply_source(world, cell)
                && let Some(piece) = world.scanner.pieces.last_mut()
            {
                piece.supplied = true;
            }
        }
    }
}

/// One move of the flood; false once it is done.
fn flood_step(world: &mut World) -> bool {
    let World { grid, scanner, .. } = world;
    let nation = scanner.nation;
    let width = grid.width;
    if let Some(cell) = scanner.stack.pop() {
        let i = cell as usize;
        scanner.visited.push(cell);
        if let Some(piece) = scanner.pieces.last_mut() {
            piece.end = scanner.visited.len();
            piece.sum[0] += (i % width) as u64;
            piece.sum[1] += (i / width) as u64;
        }
        neighbours4(width, grid.height, i, |n| {
            if grid.owner[n] == nation && scanner.seen[n] != scanner.stamp {
                scanner.seen[n] = scanner.stamp;
                scanner.stack.push(n as u32);
            }
        });
    } else if let Some(&seed) = scanner.seeds.get(scanner.next_seed) {
        scanner.next_seed += 1;
        let i = seed as usize;
        if grid.owner[i] == nation && scanner.seen[i] != scanner.stamp {
            scanner.seen[i] = scanner.stamp;
            scanner.stack.push(seed);
            scanner.pieces.push(Piece {
                start: scanner.visited.len(),
                end: scanner.visited.len(),
                sum: [0; 2],
                supplied: false,
            });
        }
    } else {
        scanner.main = (0..scanner.pieces.len())
            .max_by_key(|&p| scanner.pieces[p].end - scanner.pieces[p].start);
        scanner.marking = Some(0);
        scanner.piece = 0;
        scanner.best = (f32::MAX, 0);
        return false;
    }
    true
}

/// Flags cut-off cells and finds the label position.
fn mark(world: &mut World, budget: &mut usize) {
    let nation = world.scanner.nation;
    let width = world.grid.width;
    let Some(mut at) = world.scanner.marking else {
        return;
    };
    while at < world.scanner.visited.len() && *budget > 0 {
        while at >= world.scanner.pieces[world.scanner.piece].end {
            world.scanner.piece += 1;
        }
        let i = world.scanner.visited[at] as usize;
        at += 1;
        *budget -= 1;
        if world.grid.owner[i] != nation {
            continue;
        }
        let main = world.scanner.main == Some(world.scanner.piece);
        let supplied = world.scanner.pieces[world.scanner.piece].supplied;
        world.grid.cut[i] = !main && !supplied && !super::landing::graced(world, i);
        if main {
            super::landing::link_up(world, i);
            let piece = &world.scanner.pieces[world.scanner.piece];
            let size = (piece.end - piece.start) as f32;
            let (x, y) = ((i % width) as f32, (i / width) as f32);
            let (dx, dy) = (
                x - piece.sum[0] as f32 / size,
                y - piece.sum[1] as f32 / size,
            );
            // Prefer cells near the middle with their own land all around.
            let mut score = (dx * dx + dy * dy).sqrt();
            for (ox, oy) in [(-8isize, 0isize), (8, 0), (0, -5), (0, 5)] {
                let (px, py) = ((i % width) as isize + ox, (i / width) as isize + oy);
                let inside = px >= 0
                    && (px as usize) < width
                    && py >= 0
                    && (py as usize) < world.grid.height
                    && world.grid.owner[py as usize * width + px as usize] == nation;
                score += if inside { 0.0 } else { 25.0 };
            }
            if score < world.scanner.best.0 {
                world.scanner.best = (score, i as u32);
            }
        }
    }
    world.scanner.marking = Some(at);
    if at == world.scanner.visited.len() {
        finish(world);
    }
}

/// Publishes the label and lets small cut-off pockets collapse.
fn finish(world: &mut World) {
    let nation = world.scanner.nation;
    let width = world.grid.width;
    if world.scanner.main.is_some() && world.scanner.best.0 < f32::MAX {
        let cell = world.scanner.best.1 as usize;
        world.nations[usize::from(nation) - 1].centre =
            [(cell % width) as f32, (cell / width) as f32];
    }
    for p in 0..world.scanner.pieces.len() {
        let (start, end) = (world.scanner.pieces[p].start, world.scanner.pieces[p].end);
        if world.scanner.main == Some(p)
            || world.scanner.pieces[p].supplied
            || end - start >= POCKET_CELLS
        {
            continue;
        }
        let graced = world.scanner.visited[start..end]
            .iter()
            .any(|&c| super::landing::graced(world, c as usize));
        if graced {
            continue;
        }
        let mut enemy = 0;
        for &cell in &world.scanner.visited[start..end] {
            neighbours4(width, world.grid.height, cell as usize, |n| {
                let other = world.grid.owner[n];
                let at_war = world.attacks.iter().any(|a| {
                    (a.attacker == other && a.target == Target::Nation(nation))
                        || (a.attacker == nation && a.target == Target::Nation(other))
                });
                if enemy == 0 && other != 0 && other != nation && at_war {
                    enemy = other;
                }
            });
        }
        if enemy != 0 {
            for at in start..end {
                let i = world.scanner.visited[at] as usize;
                if world.grid.owner[i] == nation {
                    set_cell(world, i, enemy, Waste::None);
                }
            }
        }
    }
    world.scanner.nation = 0;
}
