//! The generated world: terrain, elevation and spawn points on a cell grid.

mod generate;
mod grid;
mod land;
mod noise;
mod relief;
mod rivers;
mod spawns;
#[cfg(test)]
mod tests;

/// The environment a map is generated in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Taiga,
    Desert,
    Tundra,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Terrain {
    DeepWater,
    ShallowWater,
    River,
    Plains,
    RedGrass,
    Sand,
    Sandstone,
    Forest,
    Hills,
    Mountain,
    Snow,
    /// A frozen river. Land in every rule.
    Ice,
}

impl Terrain {
    pub fn is_water(self) -> bool {
        matches!(self, Self::DeepWater | Self::ShallowWater | Self::River)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapConfig {
    pub width: u32,
    pub height: u32,
    pub seed: u64,
    pub setting: Setting,
    /// How many spawn points to place.
    pub nations: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Map {
    pub width: u32,
    pub height: u32,
    pub seed: u64,
    pub setting: Setting,
    /// Row-major: `y * width + x`.
    pub terrain: Vec<Terrain>,
    /// Sea level is 0, land rises to 1 and water is negative.
    pub elevation: Vec<f32>,
    /// Cells where a nation may start.
    pub spawns: Vec<[u32; 2]>,
    pub land_cells: u32,
}

impl Map {
    pub fn generate(config: &MapConfig) -> Self {
        generate::generate(config)
    }

    pub fn index(&self, x: u32, y: u32) -> usize {
        y as usize * self.width as usize + x as usize
    }
}
