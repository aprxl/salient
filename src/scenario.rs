//! What a headless command renders: the map, the view and the clock.

use crate::{
    camera::GameCamera,
    demo::{self, Demo, TICK},
    render::{Options, Overlay, WorldRenderer},
};
use salient_sim::map::{Map, MapConfig, Setting};

#[derive(Clone, Debug)]
pub struct Scenario {
    pub seed: u64,
    pub setting: Setting,
    pub map: [u32; 2],
    pub nations: usize,
    /// 0 near to 1 whole map.
    pub zoom: f32,
    /// A cell, or a name the demo knows.
    pub focus: Focus,
    pub time: f32,
    pub out: [u32; 2],
    pub samples: u32,
    /// Render scale of the world.
    pub scale: f32,
    /// `integrated`, `discrete` or part of an adapter's name.
    pub adapter: Option<String>,
    pub ui: bool,
    /// Capture a screen of the game instead of the renderer's demo.
    pub screen: Option<String>,
    /// Things to stage before the picture is taken.
    pub show: Vec<String>,
    /// What to have picked out.
    pub select: Option<String>,
    /// Where the mouse is, in interface units.
    pub pointer: Option<[f32; 2]>,
    /// The display's scale factor.
    pub dpi: f32,
    /// Frames of the demo to lay out on a contact sheet.
    pub frames: u32,
    /// Seconds between them.
    pub step: f32,
    /// Where the zoom ends up over the sheet, if it moves.
    pub zoom_to: Option<f32>,
}

#[derive(Clone, Debug)]
pub enum Focus {
    Centre,
    Cell([f32; 2]),
    Named(String),
}

impl Default for Scenario {
    fn default() -> Self {
        Self {
            seed: 1944,
            setting: Setting::Taiga,
            map: [1280, 800],
            nations: 32,
            zoom: 1.,
            focus: Focus::Centre,
            time: 6.,
            out: [1360, 800],
            samples: 4,
            scale: 1.,
            adapter: None,
            ui: true,
            screen: None,
            show: Vec::new(),
            select: None,
            pointer: None,
            dpi: 1.,
            frames: 1,
            step: 0.15,
            zoom_to: None,
        }
    }
}

/// A scenario set up on a device.
pub struct Stage {
    pub demo: Demo,
    pub world: WorldRenderer,
    pub camera: GameCamera,
    pub overlay: Overlay,
}

impl Stage {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, s: &Scenario) -> Result<Self, String> {
        let map = Map::generate(&MapConfig {
            width: s.map[0],
            height: s.map[1],
            seed: s.seed,
            setting: s.setting,
            nations: s.nations,
        });
        let demo = Demo::new(&map);
        let mut world = WorldRenderer::new(
            device,
            queue,
            &map,
            s.out,
            Options {
                samples: s.samples,
                scale: s.scale,
            },
        );
        world.set_player(demo::PLAYER);
        world.set_relations(&demo.relations);
        let mut camera = world.camera();
        camera.set_zoom(s.zoom);
        match &s.focus {
            Focus::Centre => {}
            Focus::Cell(cell) => camera.look_at(*cell),
            Focus::Named(name) => camera.look_at(
                demo.point(name)
                    .ok_or_else(|| format!("no point of interest called {name:?}"))?,
            ),
        }
        let mut stage = Self {
            demo,
            world,
            camera,
            overlay: Overlay::default(),
        };
        stage.world.update_territory(queue, stage.demo.view(), 0.);
        // Fight up to the requested moment.
        while stage.demo.now() + TICK <= s.time {
            stage.demo.tick();
            let now = stage.demo.now();
            stage.world.update_territory(queue, stage.demo.view(), now);
        }
        stage.world.flush(device, queue);
        stage.overlay = stage.demo.overlay(s.time);
        Ok(stage)
    }

    /// Fight on until `time` and take stock of what is in the air.
    pub fn advance(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, time: f32) {
        while self.demo.now() + TICK <= time {
            self.demo.tick();
            let now = self.demo.now();
            self.world.update_territory(queue, self.demo.view(), now);
        }
        self.world.flush(device, queue);
        self.overlay = self.demo.overlay(time);
    }

    /// Record a frame at `time`.
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        time: f32,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        self.world.render(
            device,
            queue,
            encoder,
            &self.camera,
            &self.overlay,
            time,
            1.,
            timestamps,
        );
    }

    /// Draw until everything in view has been built.
    pub fn settle(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, time: f32) {
        for _ in 0..100 {
            let mut encoder = device.create_command_encoder(&Default::default());
            self.draw(device, queue, &mut encoder, time, None);
            queue.submit([encoder.finish()]);
            if self.world.settled(&self.camera) {
                break;
            }
        }
    }
}
