use crate::model::Model;
use glam::{Mat4, Vec3};
use std::sync::{Arc, OnceLock};

/// Runtime equipment is independent from map objects and editor history.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Item {
    Crowbar,
    Pistol,
}

impl Item {
    pub const ALL: [Self; 2] = [Self::Crowbar, Self::Pistol];
    pub fn name(self) -> &'static str {
        match self {
            Self::Crowbar => "Crowbar",
            Self::Pistol => "Compact pistol",
        }
    }
    pub fn file(self) -> &'static str {
        match self {
            Self::Crowbar => "crowbar.glb",
            Self::Pistol => "compact.glb",
        }
    }
    pub fn asset(self) -> Result<Arc<Model>, String> {
        static CROWBAR: OnceLock<Result<Arc<Model>, String>> = OnceLock::new();
        static PISTOL: OnceLock<Result<Arc<Model>, String>> = OnceLock::new();
        let (slot, bytes): (_, &[u8]) = match self {
            Self::Crowbar => (&CROWBAR, include_bytes!("../scenes/models/crowbar.glb")),
            Self::Pistol => (&PISTOL, include_bytes!("../scenes/models/compact.glb")),
        };
        slot.get_or_init(|| Model::parse(bytes).map(Arc::new))
            .clone()
    }

    /// Transform from the item's Blender origin into Hand.R bone space.
    pub fn grip(self) -> Mat4 {
        let offset = match self {
            Self::Crowbar => Vec3::new(-0.035, 0.014, -0.079),
            Self::Pistol => Vec3::new(-0.035, 0.018, -0.094),
        };
        Mat4::from_translation(offset)
    }
}

/// A selection can change while the previous item is lowering or a reach is playing.
#[derive(Default)]
pub(crate) struct Equipment {
    pub selected: Option<Item>,
    pub held: Option<Item>,
    pub lift: f32,
}

impl Equipment {
    pub fn advance(&mut self, dt: f32, hand_busy: bool) {
        let target = if hand_busy { None } else { self.selected };
        if self.held.is_some() && self.held != target {
            self.lift = (self.lift - dt / 0.18).max(0.);
            if self.lift == 0. {
                self.held = None;
            }
        } else if target.is_some() {
            self.held = target;
            self.lift = (self.lift + dt / 0.24).min(1.);
        }
    }
}
