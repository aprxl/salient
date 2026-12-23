//! What is under the camera, sampled coarsely: cheap enough to do often.

use super::{cues::Listener, cues::Places, mix::Scene};
use crate::camera::GameCamera;
use salient_sim::{
    BuildingId, BuildingKind, NationId, Target, Waste, World,
    map::{Map, Terrain},
};

/// Samples across and down the screen.
const GRID: [usize; 2] = [12, 9];

impl Places for World {
    fn nation(&self, id: NationId) -> Option<[f32; 2]> {
        World::nation(self, id).map(|n| n.centre)
    }

    fn building(&self, id: BuildingId) -> Option<[f32; 2]> {
        World::building(self, id).map(|b| Places::cell(self, b.cell))
    }

    fn cell(&self, cell: u32) -> [f32; 2] {
        let width = self.map().width;
        [(cell % width) as f32 + 0.5, (cell / width) as f32 + 0.5]
    }
}

/// The map cell position where the ray through `uv` meets sea level.
fn ground(camera: &GameCamera, map: &Map, uv: [f32; 2]) -> [f32; 2] {
    let (origin, dir) = camera.ray(uv);
    let t = -origin[1] / dir[1].min(-1e-3);
    [
        origin[0] + dir[0] * t + map.width as f32 * 0.5,
        origin[2] + dir[2] * t + map.height as f32 * 0.5,
    ]
}

/// Where the listener is over the map.
pub fn listener(camera: &GameCamera, map: &Map) -> Listener {
    let at = |u, v| ground(camera, map, [u, v]);
    Listener {
        centre: at(0.5, 0.5),
        half: [
            (at(1., 0.5)[0] - at(0., 0.5)[0]).abs() * 0.5,
            (at(0.5, 1.)[1] - at(0.5, 0.)[1]).abs() * 0.5,
        ],
    }
}

/// Look over the ground in view. Nearer the middle counts for more.
pub fn observe(camera: &GameCamera, world: &World) -> Scene {
    let map = world.map();
    let [columns, rows] = GRID;
    let mut scene = Scene {
        setting: map.setting,
        zoom: camera.zoom_level(),
        ..Scene::default()
    };
    let (mut all, mut on) = (0., 0.);
    let mut sums = [0f32; 8];
    let mut owners = [0u8; GRID[0] * GRID[1]];
    for row in 0..rows {
        for column in 0..columns {
            let uv = [
                (column as f32 + 0.5) / columns as f32,
                (row as f32 + 0.5) / rows as f32,
            ];
            let weight = 1. - 0.7 * (uv[0] - 0.5).hypot(uv[1] - 0.5);
            all += weight;
            let [x, y] = ground(camera, map, uv);
            if !(x >= 0. && y >= 0. && x < map.width as f32 && y < map.height as f32) {
                continue;
            }
            on += weight;
            let i = map.index(x as u32, y as u32);
            owners[row * columns + column] = world.owner()[i];
            let terrain = map.terrain[i];
            let waste = world.waste()[i];
            let sea = matches!(terrain, Terrain::DeepWater | Terrain::ShallowWater);
            let kinds = [
                !terrain.is_water(),
                sea,
                terrain == Terrain::River,
                terrain == Terrain::Ice,
                terrain == Terrain::Forest,
                matches!(terrain, Terrain::Sand | Terrain::Sandstone),
                waste != Waste::None,
                waste == Waste::Nuclear,
            ];
            for (sum, is) in sums.iter_mut().zip(kinds) {
                *sum += if is { weight } else { 0. };
            }
        }
    }
    scene.on_map = on / all;
    let share = sums.map(|s| if on > 0. { s / on } else { 0. });
    [
        scene.land,
        scene.sea,
        scene.river,
        scene.ice,
        scene.forest,
        scene.sand,
        scene.waste,
        scene.nuclear,
    ] = share;

    // Fighting shows where two samples side by side are held by the two sides
    // of an attack, or where troops have just come ashore.
    let fighting = |a: u8, b: u8| {
        a != b
            && a != 0
            && b != 0
            && (world.is_attacking(a, Target::Nation(b))
                || world.is_attacking(b, Target::Nation(a)))
    };
    scene.front = (0..owners.len()).any(|i| {
        (i % columns + 1 < columns && fighting(owners[i], owners[i + 1]))
            || (i + columns < owners.len() && fighting(owners[i], owners[i + columns]))
    });
    let listener = listener(camera, map);
    let near = |at: [f32; 2]| {
        let [x, y] = [0, 1].map(|i| (at[i] - listener.centre[i]) / listener.half[i].max(1.));
        (1.2 - x.hypot(y)).clamp(0., 1.)
    };
    scene.front |= world
        .landings()
        .iter()
        .any(|l| l.front > 0 && near(Places::cell(world, l.cell)) > 0.);
    for building in world.buildings() {
        if building.level == 0 {
            continue;
        }
        let share = match building.kind {
            BuildingKind::Factory => &mut scene.factory,
            BuildingKind::Port => &mut scene.port,
            BuildingKind::Market => &mut scene.market,
            _ => continue,
        };
        *share = (*share + near(Places::cell(world, building.cell))).min(1.);
    }
    scene
}
