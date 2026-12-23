use atomic::{
    document::encode,
    scene::{
        Kind,
        Material::{self, *},
        Object, Scene, Vec3,
    },
};
use std::{fs::OpenOptions, io::Write};

struct Builder {
    scene: Scene,
    block: usize,
    floor: usize,
    group: String,
}

impl Builder {
    fn part(
        &mut self,
        label: &str,
        [x, bottom, z]: Vec3,
        mut size: Vec3,
        material: Material,
    ) -> &mut Object {
        let y = bottom + size[1] / 2.;
        let position = match self.block {
            1 => [x, y, z - 20.],
            2 => {
                size.swap(0, 2);
                [z - 20., y, 1. - x]
            }
            3 => {
                size.swap(0, 2);
                [20. - z, y, 1. + x]
            }
            _ => [x, y, z],
        };
        let id = format!(
            "b{:02}.f{:02}.{:04}",
            self.block,
            self.floor,
            self.scene.objects.len()
        );
        self.scene.objects.push(Object {
            model: None,
            id,
            name: label.to_owned(),
            group: self.group.clone(),
            position,
            rotation: [0.; 3],
            size,
            material,
            kind: Kind::Box,
            open: false,
            solid: true,
        });
        self.scene.objects.last_mut().unwrap()
    }

    fn level(&mut self, floor: usize) {
        self.floor = floor;
        let y = (floor - 1) as f32 * 3.;
        let group = format!("Block {:02}/Floor {floor:02}", self.block);
        self.group = group.clone();
        if floor == 1 {
            let block = self.block;
            let door = self.part("Entrance door", [0., 0., 6.], [1.4, 2.2, 0.12], Enamel);
            door.id = format!("b{block:02}.f01.entrance");
            door.kind = Kind::Door;
            self.part("Canopy", [0., 2.44, 6.8], [3.6, 0.19, 2.05], Concrete);
            self.group = format!("{group}/Entry");
            self.part("Snow cap", [0., 2.63, 6.8], [3.65, 0.08, 2.1], Snow);
            self.part("Entrance lintel", [0., 2.2, 6.], [1.4, 0.8, 0.2], Concrete);
            for s in [-1., 1.] {
                self.part("Entry panel", [1.1 * s, 0., 6.], [0.8, 3., 0.2], Brick);
            }
        }
        self.group = group.clone();
        self.part("Lobby floor", [0., y - 0.18, 2.5], [4.5, 0.18, 7.], Tile);
        if floor == 1 {
            self.part("Stairwell floor", [0., -0.18, -3.5], [4.5, 0.18, 5.], Tile);
        }
        self.group = format!("{group}/Structure");
        for s in [-1., 1.] {
            self.part(
                "Apartment floor",
                [s * 7.875, y - 0.18, 0.],
                [11.25, 0.18, 12.],
                Wood,
            );
            self.part(
                "Hall floor",
                [s * 7.875, y - 0.005, 0.],
                [11.25, 0.01, 2.],
                Tile,
            );
            self.part("End wall", [s * 13.4, y, 0.], [0.2, 3., 12.2], Concrete);
            self.part(
                "Stairwell wall",
                [s * 2.25, y, -3.5],
                [0.15, 3., 5.],
                Plaster,
            );
            self.part("Lobby wall", [s * 2.25, y, 3.5], [0.15, 3., 5.], Plaster);
            for normal in [-1., 1.] {
                self.part(
                    "Partition",
                    [s * 8., y, normal * 3.5],
                    [0.14, 3., 5.],
                    Plaster,
                );
            }
        }
        self.group = format!("{group}/Apartments");
        for s in [-1., 1.] {
            for z in [-1., 1.] {
                // Three wall segments around two 1.2 m openings on each side.
                for (left, right) in [(2.25, 4.4), (5.6, 9.9), (11.1, 13.4)] {
                    self.part(
                        "Corridor wall",
                        [s * (left + right) * 0.5, y, z],
                        [right - left, 3., 0.14],
                        Plaster,
                    );
                }
                for x in [5., 10.5] {
                    self.part(
                        "Door frame",
                        [s * x, y + 2.18, z],
                        [1.2, 0.82, 0.14],
                        Plaster,
                    );
                    let d = self.part("Apartment door", [s * x, y, z], [1.2, 2.18, 0.08], Wood);
                    d.kind = Kind::Door;
                }
            }
        }
        self.group = format!("{group}/Staircase");
        if floor < 5 {
            let tread = 3.15 / 9.;
            for step in 0..9 {
                let t = step as f32;
                self.part(
                    "Lower flight",
                    [-1.145, y + t / 6., -1. - (t + 0.5) * tread],
                    [2.04, 1. / 6., tread],
                    Concrete,
                );
                self.part(
                    "Upper flight",
                    [1.145, y + 1.5 + t / 6., -4.15 + (t + 0.5) * tread],
                    [2.04, 1. / 6., tread],
                    Concrete,
                );
            }
            self.part(
                "Half landing",
                [0., y + 1.32, -5.075],
                [4.5, 0.18, 1.85],
                Tile,
            );
            self.part("Stair divider", [0., y, -2.575], [0.14, 3., 3.15], Enamel);
        } else {
            self.part("Guard rail", [-1.12, y, -1.], [2.25, 0.97, 0.1], Enamel);
        }
        self.group = format!("{group}/Facade");
        for face in [-1., 1.] {
            for panel in -4i32..=4 {
                if panel == 0 && floor == 1 && face > 0. {
                    continue;
                }
                let x = panel as f32 * 3.;
                let z = face * 6.;
                self.part("Sill panel", [x, y, z], [3., 0.86, 0.2], Plaster);
                self.part("Header panel", [x, y + 2.38, z], [3., 0.62, 0.2], Plaster);
                for s in [-1., 1.] {
                    self.part(
                        "Pier",
                        [x + s * 1.235, y + 0.86, z],
                        [0.53, 1.52, 0.2],
                        Plaster,
                    );
                }
                self.part("Window", [x, y + 0.86, z], [1.94, 1.52, 0.09], Glass);
                self.part(
                    "Sill",
                    [x, y + 0.81, z + face * 0.08],
                    [2.08, 0.06, 0.32],
                    Snow,
                );
                if floor > 1 && panel.abs() == 3 {
                    self.part(
                        "Balcony",
                        [x, y, z + face * 0.58],
                        [2.86, 0.16, 1.22],
                        Concrete,
                    );
                    self.part(
                        "Balcony front",
                        [x, y + 0.16, z + face * 1.14],
                        [2.86, 0.88, 0.11],
                        Enamel,
                    );
                    self.part(
                        "Balcony cap",
                        [x, y + 1.04, z + face * 1.14],
                        [2.88, 0.07, 0.15],
                        Snow,
                    );
                    for s in [-1., 1.] {
                        self.part(
                            "Balcony side",
                            [x + s * 1.37, y + 0.16, z + face * 0.6],
                            [0.1, 0.88, 1.1],
                            Enamel,
                        );
                    }
                }
            }
            self.part(
                "Floor band",
                [0., y + 2.93, face * 6.085],
                [27., 0.07, 0.08],
                Concrete,
            );
        }
    }

    fn district() -> Scene {
        let mut b = Self {
            scene: Scene {
                version: 1,
                name: "District 07".into(),
                camera: atomic::camera::Camera {
                    roll: 0.,
                    position: [0., 4.7, 13.],
                    yaw: 0.,
                    pitch: -0.075,
                },
                objects: vec![],
            },
            block: 0,
            floor: 0,
            group: String::new(),
        };
        for block in 1..=3 {
            b.block = block;
            for floor in 1..=5 {
                b.level(floor);
            }
            b.group = format!("Block {block:02}/Roof");
            b.part("Roof", [0., 14.82, 0.], [27.5, 0.36, 12.5], Steel);
            b.part("Snow", [0., 15.18, 0.], [27.5, 0.12, 12.5], Snow);
            for x in [-9., -4., 4., 9.] {
                b.part("Vent", [x, 15.3, -1.], [1.1, 0.8, 1.1], Brick);
                b.part("Vent cap", [x, 16.1, -1.], [1.3, 0.1, 1.3], Snow);
            }
        }
        b.block = 0;
        b.floor = 0;
        b.group = "Courtyard".into();
        b.part("Snowfield", [0., -0.4, 0.], [180., 0.38, 180.], Snow);
        b.part("Main path", [0., -0.12, 13.], [3.4, 0.12, 53.8], Asphalt);
        for s in [-1., 1.] {
            b.part("Crossing", [s * 7.8, -0.12, 1.], [12.2, 0.12, 3.4], Asphalt);
            for (x, z, h) in [
                (8., -6., 6.),
                (11., -10., 4.7),
                (7.7, 5.5, 5.4),
                (10., 9., 6.2),
                (11., -3., 3.4),
                (6., 16., 5.8),
                (10., 20., 5.),
            ] {
                b.part("Spruce", [x * s, -0.03, z], [h * 0.48, h, h * 0.48], Pine)
                    .kind = Kind::Spruce;
            }
            for i in 0..16 {
                let h = 4. + (i * 7 % 5) as f32;
                b.part(
                    "Spruce",
                    [s * (31. + (i % 4) as f32), -0.03, i as f32 * 4. - 31.],
                    [h * 0.5, h, h * 0.5],
                    Pine,
                )
                .kind = Kind::Spruce;
            }
        }
        b.scene
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).ok_or("Pass a new output file")?;
    let scene = Builder::district();
    let data = encode(&scene)?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(&data)?;
    println!("Created {} objects", scene.objects.len());
    Ok(())
}
