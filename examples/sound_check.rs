//! `cargo run --release --example sound_check` makes every clip, measures it,
//! then plays scripted situations through the real director and mixer into WAV
//! files under `target/sound-check/`. Nothing is played aloud.

use salient::{
    camera::GameCamera,
    game::{Difficulty, PLAYER, Session},
    render,
    sound::{
        Director, Moment, Touch, Volumes, analysis,
        analysis::db,
        bank::{Bank, Cut, RECIPES, build},
        clip::Wave,
        cues::{Listener, Places},
        mix::{Layer, Scene},
        mixer::{self, Mixer, RATE},
        view,
    },
};
use salient_sim::{
    BuildingId, BuildingKind, Event, NationId, StrikeKind,
    map::{MapConfig, Setting},
};
use std::{path::PathBuf, sync::Arc, time::Instant};

const FRAME: f32 = 1. / 60.;
const VIEW: [f32; 2] = [1360., 800.];

struct Anywhere;

impl Places for Anywhere {
    fn nation(&self, id: NationId) -> Option<[f32; 2]> {
        // Some to the east and some far to the west.
        Some(if id.is_multiple_of(2) {
            [900., 400.]
        } else {
            [40., 380.]
        })
    }
    fn building(&self, _: BuildingId) -> Option<[f32; 2]> {
        Some([330., 205.])
    }
    fn cell(&self, cell: u32) -> [f32; 2] {
        [(cell % 640) as f32, (cell / 640) as f32]
    }
}

/// What holds at one moment of a script.
#[derive(Clone)]
struct Now {
    scene: Option<Scene>,
    speed: u32,
    invaders: Vec<NationId>,
    mirv: bool,
    focused: bool,
}

enum Step {
    Event(Event),
    Touch(Touch),
}

fn script(
    bank: &Arc<Bank>,
    seconds: f32,
    mut state: impl FnMut(f32) -> Now,
    steps: &[(f32, Step)],
) -> Wave {
    let (send, receive) = mixer::channel();
    let mut mixer = Mixer::new(bank.clone(), receive);
    let mut director = Director::default();
    let listener = Listener {
        centre: [320., 200.],
        half: [40., 24.],
    };
    let per_frame = (RATE as f32 * FRAME) as usize;
    let mut out = Vec::new();
    let mut block = vec![0.; per_frame * 2];
    let mut done = 0;
    for frame in 0..(seconds / FRAME) as usize {
        let t = frame as f32 * FRAME;
        let now = state(t);
        let mut events = Vec::new();
        while done < steps.len() && steps[done].0 <= t {
            match &steps[done].1 {
                Step::Event(e) => events.push(*e),
                Step::Touch(touch) => director.touch(*touch),
            }
            done += 1;
        }
        director.set_focused(now.focused);
        director.update(Moment {
            dt: FRAME,
            speed: now.speed,
            scene: now.scene,
            listener,
            events: &events,
            invaders: &now.invaders,
            places: Some(&Anywhere),
            mirv_in_flight: now.mirv,
            volumes: Volumes::default(),
        });
        for message in director.take() {
            send.try_send(message).expect("the queue filled");
        }
        mixer.render(&mut block);
        out.extend_from_slice(&block);
    }
    Wave {
        rate: RATE,
        channels: 2,
        data: out,
    }
}

fn save(folder: &std::path::Path, name: &str, w: &Wave) {
    let data = (w.data.len() * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + data as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&RATE.to_le_bytes());
    bytes.extend_from_slice(&(RATE * 4).to_le_bytes());
    bytes.extend_from_slice(&4u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for s in &w.data {
        bytes.extend_from_slice(&((s.clamp(-1., 1.) * 32767.) as i16).to_le_bytes());
    }
    std::fs::write(folder.join(format!("{name}.wav")), bytes).expect("cannot write");
}

/// Level of each whole second, in dB, "--" for digital silence.
fn timeline(w: &Wave) -> String {
    let n = RATE as usize;
    (0..w.frames() / n)
        .map(|s| {
            let part = &w.data[s * n * 2..(s + 1) * n * 2];
            let power = part.iter().map(|x| x * x).sum::<f32>() / part.len() as f32;
            if power == 0. {
                "--".to_string()
            } else {
                format!("{:.0}", db(power.sqrt()))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A close look at a place on a generated map that has plenty of `wanted`.
fn place(setting: Setting, wanted: impl Fn(&Scene) -> f32) -> Scene {
    let session = Session::new(
        &MapConfig {
            width: 640,
            height: 400,
            seed: 1944,
            setting,
            nations: 8,
        },
        Difficulty::Normal,
    );
    let map = session.world.map();
    let heights = render::bake(map).heights;
    let mut camera = GameCamera::new([640., 400.], heights.max(), VIEW);
    camera.set_zoom(0.06);
    let mut best = (0., Scene::default());
    for y in (20..380).step_by(12) {
        for x in (30..610).step_by(16) {
            camera.look_at([x as f32, y as f32]);
            let scene = view::observe(&camera, &session.world);
            let score = wanted(&scene);
            if score > best.0 {
                best = (score, scene);
            }
        }
    }
    assert!(best.0 > 0., "nowhere to hear in {setting:?}");
    let s = best.1;
    println!(
        "  {setting:?}: land {:.2} sea {:.2} river {:.3} ice {:.3} forest {:.2} sand {:.2}",
        s.land, s.sea, s.river, s.ice, s.forest, s.sand
    );
    s
}

/// What it costs to look over a large map and decide, per look.
fn cost() {
    let mut session = Session::new(
        &MapConfig {
            width: 1280,
            height: 800,
            seed: 1944,
            setting: Setting::Taiga,
            nations: 32,
        },
        Difficulty::Hard,
    );
    let _ = session.order(salient_sim::Command::Begin);
    for _ in 0..1500 {
        session.step();
    }
    let map = session.world.map();
    let mut camera = GameCamera::new([1280., 800.], 30., VIEW);
    let mut director = Director::default();
    let rounds = 2000;
    let mut spent = [0f64; 2];
    for i in 0..rounds {
        camera.set_zoom((i % 100) as f32 / 100.);
        camera.look_at([(i * 37 % 1280) as f32, (i * 53 % 800) as f32]);
        let start = Instant::now();
        let scene = view::observe(&camera, &session.world);
        spent[0] += start.elapsed().as_secs_f64();
        let start = Instant::now();
        let invaders = session.invaders();
        director.update(Moment {
            dt: FRAME,
            speed: 1,
            scene: Some(scene),
            listener: view::listener(&camera, map),
            events: session.world.events(),
            invaders: &invaders,
            places: Some(&session.world),
            mirv_in_flight: false,
            volumes: Volumes::default(),
        });
        director.take();
        spent[1] += start.elapsed().as_secs_f64();
    }
    println!(
        "cost: look over the ground {:.1} us ({} buildings, {} attacks), decide {:.1} us",
        spent[0] / f64::from(rounds) * 1e6,
        session.world.buildings().len(),
        session.world.attacks().len(),
        spent[1] / f64::from(rounds) * 1e6,
    );
}

fn main() {
    let folder = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/target/sound-check"));
    std::fs::create_dir_all(&folder).expect("cannot make the folder");

    println!("== clips as the game makes them");
    for recipe in RECIPES {
        let start = Instant::now();
        let w = build(recipe).expect("a clip failed");
        let took = start.elapsed();
        let seam = match recipe.cut {
            Cut::Loop { .. } => {
                let [jump, step] = analysis::seam(&w);
                format!(" seam jump {jump:.2} level {step:+.1} dB")
            }
            Cut::Once { .. } => {
                let end = w.level(w.frames() - 1).max(w.level(0));
                format!(" ends {end:.3}")
            }
        };
        println!(
            "{:15} {took:>7.0?} {}{seam}",
            format!("{:?}", recipe.id),
            analysis::report(&w)
        );
    }
    let bank = Arc::new(Bank::default());
    let start = Instant::now();
    bank.load(2);
    println!(
        "loaded on two threads in {:.0?}, holding {:.1} MB",
        start.elapsed(),
        bank.bytes() as f64 / 1e6
    );

    println!("== places");
    let taiga = place(Setting::Taiga, |s| s.forest * s.land);
    let desert = place(Setting::Desert, |s| s.sand * s.land);
    let tundra = place(Setting::Tundra, |s| s.ice);
    let river = place(Setting::Taiga, |s| s.river * s.land);
    let coast = place(Setting::Taiga, |s| s.sea.min(s.land));
    let close = Scene {
        zoom: 0.06,
        ..Scene::default()
    };
    let town = Scene {
        factory: 1.,
        market: 1.,
        port: 1.,
        sea: 0.2,
        land: 0.8,
        ..close
    };
    let poisoned = Scene {
        waste: 1.,
        nuclear: 1.,
        ..close
    };
    let zoom = |mut s: Scene, z: f32| {
        s.zoom = z;
        s
    };
    let at = |scene: Scene| {
        move |_: f32| Now {
            scene: Some(scene),
            speed: 1,
            invaders: Vec::new(),
            mirv: false,
            focused: true,
        }
    };
    let us = PLAYER;
    let cell = 205 * 640 + 340;
    let far_cell = 100 * 640 + 20;
    let e = |t: f32, event: Event| (t, Step::Event(event));
    let strike = |kind, against| Event::StrikeLaunched {
        id: 1,
        kind,
        by: 2,
        cell,
        against,
        arrives: 100,
    };
    let landed = |cell| Event::StrikeLanded {
        id: 1,
        kind: StrikeKind::Mirv,
        by: 2,
        cell,
        cells: 10,
        troops_killed: 1.,
    };

    let mut shots: Vec<(&str, Wave)> = Vec::new();
    let mut add = |name, w| shots.push((name, w));
    add("01_whole_map", script(&bank, 8., at(zoom(taiga, 1.)), &[]));
    add(
        "02_mid_zoom_peace",
        script(&bank, 8., at(zoom(taiga, 0.45)), &[]),
    );
    let front = Scene {
        front: true,
        ..zoom(taiga, 0.45)
    };
    add("03_mid_zoom_front", script(&bank, 14., at(front), &[]));
    add("04_close_taiga", script(&bank, 48., at(taiga), &[]));
    add("05_close_desert", script(&bank, 30., at(desert), &[]));
    add("06_close_tundra_ice", script(&bank, 30., at(tundra), &[]));
    add("07_close_river", script(&bank, 30., at(river), &[]));
    add("08_close_coast", script(&bank, 48., at(coast), &[]));
    add("09_close_buildings", script(&bank, 30., at(town), &[]));
    add("10_nuclear_waste", script(&bank, 24., at(poisoned), &[]));
    add(
        "11_zoom_in_and_out",
        script(
            &bank,
            24.,
            |t| {
                // Whole map, down to the trees, and back.
                let z = if t < 12. {
                    1. - (t - 3.).clamp(0., 6.) / 6.
                } else {
                    (t - 15.).clamp(0., 5.) / 5.
                };
                at(zoom(taiga, z.max(0.06)))(t)
            },
            &[],
        ),
    );
    add(
        "12_invasion",
        script(
            &bank,
            26.,
            |t| Now {
                invaders: if t > 3. { vec![2] } else { vec![] },
                ..at(taiga)(t)
            },
            &[
                e(
                    3.,
                    Event::WarStarted {
                        attacker: 2,
                        defender: us,
                    },
                ),
                e(
                    10.,
                    Event::LosingLand {
                        nation: us,
                        to: 2,
                        lost: 40,
                    },
                ),
                // Said again, and no worse: nothing.
                e(
                    13.,
                    Event::LosingLand {
                        nation: us,
                        to: 2,
                        lost: 40,
                    },
                ),
                e(18., Event::PoolExhausted { nation: us }),
            ],
        ),
    );
    add(
        "13_alliance",
        script(
            &bank,
            14.,
            at(taiga),
            &[
                e(2., Event::AllianceOffered { from: 2, to: us }),
                e(8., Event::AllianceFormed { a: us, b: 2 }),
            ],
        ),
    );
    add(
        "14_betrayal",
        script(
            &bank,
            9.,
            at(taiga),
            &[e(2., Event::AllianceBroken { by: 3, other: us })],
        ),
    );
    add(
        "15_attack_build_landing",
        script(
            &bank,
            24.,
            at(zoom(coast, 0.45)),
            &[
                e(
                    1.,
                    Event::WarStarted {
                        attacker: us,
                        defender: 2,
                    },
                ),
                e(
                    4.,
                    Event::BuildingStarted {
                        id: 1,
                        nation: us,
                        kind: BuildingKind::City,
                    },
                ),
                e(
                    7.,
                    Event::BuildingFinished {
                        id: 1,
                        nation: us,
                        level: 1,
                    },
                ),
                e(
                    10.,
                    Event::Landed {
                        nation: us,
                        cell,
                        against: None,
                    },
                ),
            ],
        ),
    );
    add(
        "16_missile_inbound",
        script(
            &bank,
            14.,
            at(coast),
            &[e(
                3.,
                Event::StrikeLaunched {
                    id: 1,
                    kind: StrikeKind::Nuke,
                    by: 2,
                    cell,
                    against: Some(us),
                    arrives: 100,
                },
            )],
        ),
    );
    add(
        "17_mirv",
        script(
            &bank,
            28.,
            |t| Now {
                mirv: (4. ..15.).contains(&t),
                invaders: if t > 7. { vec![3] } else { vec![] },
                ..at(coast)(t)
            },
            &[
                // A siren and a telephone are cut off with everything else.
                e(3., strike(StrikeKind::Missile, Some(us))),
                e(4., strike(StrikeKind::Mirv, Some(us))),
                e(8., Event::LeaderAlert { nation: 2 }),
                e(13., landed(cell)),
                e(13.6, landed(far_cell)),
                e(14.3, landed(cell + 30)),
                e(14.95, landed(far_cell + 500)),
            ],
        ),
    );
    add(
        "18_victory",
        script(
            &bank,
            12.,
            at(zoom(taiga, 0.7)),
            &[e(2., Event::Victory { nation: us })],
        ),
    );
    add(
        "19_defeat",
        script(
            &bank,
            7.,
            at(zoom(taiga, 0.7)),
            &[
                e(
                    2.,
                    Event::NationEliminated {
                        nation: us,
                        by: Some(2),
                        gold: 0.,
                    },
                ),
                e(2.5, Event::Victory { nation: 2 }),
            ],
        ),
    );
    add(
        "20_others_fall_and_rise",
        script(
            &bank,
            16.,
            at(zoom(taiga, 0.7)),
            &[
                e(
                    1.,
                    Event::NationEliminated {
                        nation: 4,
                        by: Some(2),
                        gold: 0.,
                    },
                ),
                e(6., Event::LeaderAlert { nation: 5 }),
            ],
        ),
    );
    let mut touches: Vec<(f32, Step)> = (0..10)
        .map(|i| (1. + i as f32 * 0.09, Step::Touch(Touch::Lever)))
        .collect();
    touches.extend([
        (3., Step::Touch(Touch::Key)),
        (4.5, Step::Touch(Touch::Paper)),
        (6., Step::Touch(Touch::Switch)),
    ]);
    add(
        "21_interface",
        script(&bank, 8., at(zoom(taiga, 0.7)), &touches),
    );
    add(
        "22_pause_and_resume",
        script(
            &bank,
            18.,
            |t| Now {
                speed: if (6. ..12.).contains(&t) { 0 } else { 1 },
                ..at(coast)(t)
            },
            &[],
        ),
    );
    add(
        "23_focus_lost",
        script(
            &bank,
            14.,
            |t| Now {
                focused: !(5. ..9.).contains(&t),
                ..at(coast)(t)
            },
            &[],
        ),
    );
    add(
        "24_everything_at_once",
        script(
            &bank,
            12.,
            |t| Now {
                invaders: if t > 2. { vec![2, 3, 4] } else { vec![] },
                speed: 4,
                ..at(Scene {
                    front: true,
                    ..town
                })(t)
            },
            &[
                e(2., strike(StrikeKind::Missile, Some(us))),
                e(
                    2.,
                    Event::WarStarted {
                        attacker: us,
                        defender: 2,
                    },
                ),
                e(2., Event::AllianceBroken { by: us, other: 3 }),
                e(
                    2.,
                    Event::Landed {
                        nation: us,
                        cell,
                        against: None,
                    },
                ),
                e(
                    2.,
                    Event::NationEliminated {
                        nation: 4,
                        by: None,
                        gold: 0.,
                    },
                ),
                e(2., Event::LeaderAlert { nation: 2 }),
                e(2.1, Event::PoolExhausted { nation: us }),
                e(2.1, Event::AllianceOffered { from: 2, to: us }),
                e(
                    2.2,
                    Event::BuildingFinished {
                        id: 1,
                        nation: us,
                        level: 1,
                    },
                ),
            ],
        ),
    );

    println!("== renders (peak dB, loudest step, level per second)");
    for (name, w) in &shots {
        save(&folder, name, w);
        println!(
            "{name:24} pk {:6.1} step {:.3} | {}",
            db(w.peak()),
            analysis::largest_step(w),
            timeline(w)
        );
    }
    println!("== layers alone at full gain, as played");
    for &layer in Layer::ALL {
        let clip = bank.get(layer.clip()).expect("missing");
        println!(
            "{:8} loudness {:6.1}",
            format!("{layer:?}"),
            analysis::loudness(&clip.wave())
        );
    }
    // Mixing cost: the busiest script again, against the clock.
    let start = Instant::now();
    let w = script(
        &bank,
        30.,
        at(Scene {
            front: true,
            ..town
        }),
        &[],
    );
    println!(
        "mixing {:.0} s of audio took {:.0?}",
        w.seconds(),
        start.elapsed()
    );
    cost();
    println!("written to {}", folder.display());
}
