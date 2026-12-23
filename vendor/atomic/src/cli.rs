use crate::{editor::Editor, render::WorldRenderer, ui};
use atomic::{
    document::{Document, encode},
    scene::{Kind, Material, Object, Scene, Vec3},
    simulation::{Play, PlayerInput},
};
use clap::{Parser, Subcommand};
use serde_json::json;
use std::{io::Write, path::PathBuf};

#[derive(Parser)]
#[command(
    version,
    about = "Atomic scene editor and offline tools. Commands print JSON."
)]
struct Args {
    /// JSON scene file. Defaults to the movement lab.
    #[arg(long, global = true)]
    scene: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

fn vector(s: &str) -> Result<Vec3, String> {
    let values = s
        .split(',')
        .map(|v| v.trim().parse::<f32>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    if values.iter().any(|v| !v.is_finite() || v.abs() > 10000.) {
        return Err("Expected finite coordinates within 10000 m".into());
    }
    values.try_into().map_err(|_| "Expected X,Y,Z".into())
}

#[derive(Subcommand)]
enum Command {
    /// Validate a self-contained GLB and print its clips and dimensions.
    Model { file: PathBuf },
    /// Import a GLB and save its instance in the chosen scene.
    Import {
        file: PathBuf,
        #[arg(long)]
        id: String,
        #[arg(long,value_parser=vector,allow_hyphen_values=true,default_value="0,0,0")]
        position: Vec3,
        #[arg(long)]
        first_person: bool,
        #[arg(long)]
        clip: Option<String>,
    },
    /// Create an empty scene without overwriting an existing file.
    New {
        output: PathBuf,
        #[arg(long, default_value = "Untitled")]
        name: String,
    },
    /// Open the desktop editor.
    Edit,
    /// Check the version, IDs, hierarchy and dimensions.
    Validate,
    /// List objects, optionally limited to a group or building.
    List {
        #[arg(long)]
        group: Option<String>,
    },
    /// Retrieve a single object by its stable ID.
    Inspect { id: String },
    /// Modify an object and save the scene.
    Set {
        id: String,
        #[arg(long,value_parser=vector,allow_hyphen_values=true)]
        position: Option<Vec3>,
        #[arg(long,value_parser=vector,allow_hyphen_values=true)]
        rotation: Option<Vec3>,
        #[arg(long,value_parser=vector,allow_hyphen_values=true)]
        size: Option<Vec3>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        group: Option<String>,
        #[arg(long)]
        material: Option<Material>,
        #[arg(long)]
        solid: Option<bool>,
        #[arg(long)]
        open: Option<bool>,
        #[arg(long)]
        clip: Option<String>,
    },
    /// Add a primitive. Positions and sizes are comma-separated metres.
    Add {
        id: String,
        #[arg(long, default_value = "Objects")]
        group: String,
        #[arg(long, default_value = "box")]
        kind: Kind,
        #[arg(long,value_parser=vector,allow_hyphen_values=true)]
        position: Vec3,
        #[arg(long,value_parser=vector,allow_hyphen_values=true,default_value="0,0,0")]
        rotation: Vec3,
        #[arg(long,value_parser=vector,allow_hyphen_values=true,default_value="1,1,1")]
        size: Vec3,
        #[arg(long, default_value = "concrete")]
        material: Material,
    },
    /// Remove one object and save.
    Remove { id: String },
    /// Render a PNG without creating a desktop window. Angles are in degrees.
    Capture {
        output: PathBuf,
        #[arg(long)]
        editor: bool,
        /// Render from the player spawn including any first-person rig.
        #[arg(long, conflicts_with = "editor")]
        play: bool,
        /// Start with the chosen item raised in the player's right hand.
        #[arg(long, requires = "play")]
        item: Option<atomic::equipment::Item>,
        /// Preview a bundled asset name or GLB path on the studio backdrop.
        #[arg(long,conflicts_with_all=["play","select"])]
        viewer: Option<String>,
        #[arg(long, default_value_t = 0.)]
        time: f32,
        #[arg(long)]
        clip: Option<String>,
        #[arg(long, default_value = "move")]
        tool: crate::gizmo::Tool,
        #[arg(long,value_parser=vector,allow_hyphen_values=true)]
        eye: Option<Vec3>,
        #[arg(long, allow_hyphen_values = true)]
        yaw: Option<f32>,
        #[arg(long, allow_hyphen_values = true)]
        pitch: Option<f32>,
        #[arg(long)]
        select: Option<String>,
        #[arg(long,default_value_t=1360,value_parser=clap::value_parser!(u32).range(960..=2560))]
        width: u32,
        #[arg(long,default_value_t=800,value_parser=clap::value_parser!(u32).range(680..=1440))]
        height: u32,
    },
    /// Walk straight ahead from a position on the floor, without a GPU.
    Walk {
        #[arg(long,value_parser=vector,allow_hyphen_values=true)]
        feet: Vec3,
        #[arg(long, default_value_t = 0., allow_hyphen_values = true)]
        yaw: f32,
        #[arg(long,default_value_t=60,value_parser=clap::value_parser!(u32).range(0..=3600))]
        ticks: u32,
        #[arg(long)]
        interact: bool,
        #[arg(long)]
        sprint: bool,
        #[arg(long)]
        crouch: bool,
        #[arg(long)]
        jump: bool,
        #[arg(long,value_parser=clap::value_parser!(i8).range(-1..=1),allow_hyphen_values=true,default_value_t=0)]
        lean: i8,
    },
}

fn report(data: impl serde::Serialize) -> Result<Option<Document>, String> {
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    serde_json::to_writer(&mut out, &data).map_err(|e| e.to_string())?;
    writeln!(out).map_err(|e| e.to_string())?;
    Ok(None)
}

pub fn run() -> Result<Option<Document>, String> {
    let args = Args::parse();
    if let Some(Command::Model { file }) = &args.command {
        use atomic::model::Model;
        return report(Model::parse(&Model::read(file)?)?.info());
    }
    if let Some(Command::New { output, name }) = &args.command {
        if args.scene.is_some() {
            return Err("Use new with a destination only".into());
        }
        let scene = Scene {
            version: 1,
            name: name.clone(),
            camera: Default::default(),
            objects: vec![],
        };
        let bytes = encode(&scene)?;
        let parent = output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(std::path::Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        file.write_all(&bytes)
            .and_then(|_| file.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        file.persist_noclobber(output).map_err(|e| e.to_string())?;
        return report(json!({"created":output}));
    }
    let path = args.scene.unwrap_or_else(|| crate::map_path(0));
    let mut doc = Document::load(&path)?;
    let result = match args.command.unwrap_or(Command::Edit) {
        Command::New { .. } | Command::Model { .. } => unreachable!(),
        Command::Import {
            file,
            id,
            position,
            first_person,
            clip,
        } => {
            let i = doc.import_glb(&file, id, position, first_person, clip.as_deref())?;
            doc.save()?;
            return report(&doc.scene().objects[i]);
        }
        Command::Edit => return Ok(Some(doc)),
        Command::Validate => {
            json!({"valid":true,"name":doc.scene().name,"objects":doc.scene().objects.len(),"version":doc.scene().version})
        }
        Command::Inspect { id } => return report(&doc.scene().objects[doc.scene().index(&id)?]),
        Command::List { group } => {
            let objects: Vec<_> = doc
                .scene()
                .objects
                .iter()
                .filter(|o| {
                    group.as_ref().is_none_or(|g| {
                        o.group == *g || o.group.strip_prefix(g).is_some_and(|s| s.starts_with('/'))
                    })
                })
                .collect();
            return report(objects);
        }
        Command::Set {
            id,
            position,
            rotation,
            size,
            name,
            group,
            material,
            solid,
            open,
            clip,
        } => {
            let index = doc.scene().index(&id)?;
            let choice = clip
                .map(|name| {
                    doc.scene().objects[index]
                        .model
                        .as_ref()
                        .and_then(|m| m.asset.as_ref())
                        .and_then(|m| m.clip(&name))
                        .ok_or_else(|| format!("Unknown animation {name}"))
                })
                .transpose()?;
            doc.edit(index, |o| {
                if let Some(clip) = choice {
                    o.model.as_mut().unwrap().clip = clip;
                }
                if let Some(v) = position {
                    o.position = v;
                }
                if let Some(v) = rotation {
                    o.rotation = v;
                }
                if let Some(v) = size {
                    o.size = v;
                }
                if let Some(v) = name {
                    o.name = v;
                }
                if let Some(v) = group {
                    o.group = v;
                }
                if let Some(v) = material {
                    o.material = v;
                }
                if let Some(v) = solid {
                    o.solid = v;
                }
                if let Some(v) = open {
                    o.open = v;
                }
            })?;
            doc.save()?;
            return report(&doc.scene().objects[index]);
        }
        Command::Add {
            id,
            group,
            kind,
            position,
            rotation,
            size,
            material,
        } => {
            let index = doc.insert(Object {
                model: None,
                name: id.clone(),
                id,
                group,
                kind,
                position,
                rotation,
                size,
                material,
                solid: true,
                open: false,
            })?;
            doc.save()?;
            return report(&doc.scene().objects[index]);
        }
        Command::Remove { id } => {
            doc.remove(doc.scene().index(&id)?)?;
            doc.save()?;
            json!({"removed":id})
        }
        Command::Walk {
            feet,
            yaw,
            ticks,
            interact,
            sprint,
            crouch,
            jump,
            lean,
        } => {
            let mut play = Play::at(doc.scene(), feet, yaw.to_radians())?;
            if interact {
                play.interact()?;
            }
            for tick in 0..ticks {
                play.step(
                    1. / 60.,
                    PlayerInput {
                        movement: [0., 1.],
                        sprint,
                        crouch,
                        jump: jump && tick == 0,
                        lean: lean as f32,
                        ..Default::default()
                    },
                );
            }
            json!({"feet":play.player.feet,"ticks":ticks,"speed":play.player.speed(),"height":play.player.height(),
                "roll_degrees":play.player.camera().roll.to_degrees(),"grounded":play.player.grounded(),
                "sprinting":play.player.sprinting(),"door":play.door().map(|i|&play.scene.objects[i].id)})
        }
        Command::Capture {
            output,
            editor,
            play,
            item,
            viewer,
            time,
            clip,
            tool,
            eye,
            yaw,
            pitch,
            select,
            width,
            height,
        } => {
            if output.extension().and_then(|s| s.to_str()) != Some("png") {
                return Err("Use a .png output file".into());
            }
            let mut e = Editor::new(doc, [width as f32, height as f32]);
            e.tool = tool;
            if let Some(pos) = eye {
                e.camera.position = pos;
            }
            if let Some(v) = yaw {
                e.camera.yaw = v.to_radians();
            }
            if let Some(v) = pitch {
                e.camera.pitch = v.to_radians();
            }
            if !e.camera.yaw.is_finite()
                || e.camera.pitch > 1.571
                || e.camera.pitch
                    < if play {
                        -atomic::simulation::LOOK_DOWN
                    } else {
                        -1.571
                    }
                || !e.camera.pitch.is_finite()
            {
                return Err("Invalid camera angles".into());
            }
            if let Some(id) = select {
                e.select(Some(e.scene().index(&id)?));
            } else if !editor {
                e.select(None);
            }
            if !time.is_finite() || time < 0. {
                return Err("Use a nonnegative timestamp".into());
            }
            if let Some(name) = viewer {
                e.action(ui::Action::Viewer)?;
                let v = e.viewer.as_mut().unwrap();
                let name = if name.eq_ignore_ascii_case("pistol") {
                    "compact"
                } else {
                    &name
                };
                if let Some(i) = v.entries.iter().position(|a| {
                    a.name.eq_ignore_ascii_case(name)
                        || a.file.trim_end_matches(".glb").eq_ignore_ascii_case(name)
                }) {
                    v.select(i);
                    v.reveal(&e.layout);
                } else {
                    v.open(std::path::Path::new(name), &e.layout)?;
                }
                if let Some(clip) = clip {
                    v.clip = v
                        .entry()
                        .asset
                        .clip(&clip)
                        .ok_or_else(|| format!("Unknown animation {clip}"))?;
                }
                if yaw.is_some() {
                    v.yaw = e.camera.yaw;
                }
                if pitch.is_some() {
                    v.pitch = e.camera.pitch;
                }
                v.time = time.min(v.duration());
                v.playing = false;
            } else {
                e.animation.clock = time;
                if play {
                    e.action(ui::Action::Start)?;
                    if let Some(item) = item
                        && let Some(game) = &mut e.play
                    {
                        game.equip(Some(item))?;
                        for _ in 0..15 {
                            game.step(1. / 60., Default::default());
                        }
                    }
                    if pitch.is_some()
                        && let Some(game) = &mut e.play
                    {
                        game.player.pitch = e.camera.pitch;
                        game.step(0., Default::default());
                    }
                }
                let target = if play {
                    e.scene().objects.iter().position(|o| o.first_person())
                } else {
                    e.selected
                };
                if let Some(i) = target
                    && let Some(link) = &e.scene().objects[i].model
                {
                    let model = link.asset.as_ref().unwrap();
                    let choice = match clip {
                        Some(name) => model
                            .clip(&name)
                            .ok_or_else(|| format!("Unknown animation {name}"))?,
                        None => link.clip,
                    };
                    let sample = model.looped(choice, time);
                    if let Some(play) = &mut e.play {
                        play.locomotion.current = sample;
                    } else {
                        e.doc.edit(i, |o| o.model.as_mut().unwrap().clip = choice)?;
                        e.animation.time = sample.seconds;
                    }
                } else if clip.is_some() {
                    return Err("Select a model, open it with --viewer or use --play".into());
                }
            }
            let pixels = capture(&mut e, width, height, editor)?;
            image::save_buffer(&output, &pixels, width, height, image::ColorType::Rgba8)
                .map_err(|e| e.to_string())?;
            json!({"file":output,"width":width,"height":height})
        }
    };
    report(result)
}

pub fn capture(e: &mut Editor, width: u32, height: u32, editor: bool) -> Result<Vec<u8>, String> {
    let mut canvas = atomos::renderer::test_support::Scene::new((width, height))
        .ok_or("No usable GPU adapter")?;
    let (device, queue) = canvas.gpu();
    let mut world = WorldRenderer::new(device, queue, width, height, e.scene());
    if let Some((index, obj)) = e.preview() {
        world.preview(queue, index, obj);
    }
    let screen = [width as f32, height as f32];
    let area = if editor {
        e.area()
    } else {
        [0., 0., screen[0], screen[1]]
    };
    let selected = if e.play.is_some() || e.viewer.is_some() {
        None
    } else {
        e.selected
    };
    world.update_models(device, queue, e);
    let camera = e
        .viewer
        .as_ref()
        .map_or_else(|| e.view(), |v| v.camera(area));
    world.update_camera(queue, &camera, area, screen, selected);
    let mut encoder = device.create_command_encoder(&Default::default());
    world.draw(&mut encoder);
    queue.submit([encoder.finish()]);
    canvas.set_background(Some(&world.color));
    let overlay = canvas.layer();
    if editor {
        ui::draw(e, &overlay);
    }
    canvas.frame(1.);
    Ok(canvas.pixels())
}
