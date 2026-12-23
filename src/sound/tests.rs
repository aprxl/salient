//! The rules of the sound, checked without ears or a device.

use super::{
    Channel, Director, Moment, STEPS, Touch, Volumes, analysis,
    bank::{self, Bank, CEILING_DB, Cut, Id, RECIPES},
    clip::{Clip, Wave},
    cues::{Cues, Listener, Places},
    mix::{self, Layer, Scene, Smoother},
    mixer::{self, Bus, Frame, MAX_VOICES, Message, Mixer, RATE, Shot},
    view,
};
use crate::{camera::GameCamera, game::PLAYER};
use salient_sim::{
    BuildingId, BuildingKind, Event, NationId, StrikeKind,
    map::{MapConfig, Setting},
};
use std::sync::Arc;

const US: NationId = PLAYER;

// ---- The ambience model. ----

fn close(scene: Scene) -> Scene {
    Scene {
        zoom: 0.05,
        ..scene
    }
}

fn gain(scene: Scene, layer: Layer) -> f32 {
    mix::targets(&scene)[layer as usize]
}

fn heard(scene: Scene) -> Vec<Layer> {
    let gains = mix::targets(&scene);
    Layer::ALL
        .iter()
        .copied()
        .filter(|&l| gains[l as usize] > 0.)
        .collect()
}

#[test]
fn the_whole_map_and_the_middle_distance_are_silent() {
    let busy = Scene {
        sea: 0.5,
        land: 0.5,
        river: 0.1,
        ice: 0.1,
        nuclear: 0.3,
        factory: 1.,
        port: 1.,
        market: 1.,
        ..Scene::default()
    };
    // 0.4 is the zoom a match opens at.
    for zoom in [1., 0.8, 0.5, 0.4, 0.36] {
        let scene = Scene { zoom, ..busy };
        assert_eq!(heard(scene), [], "at {zoom}");
        assert_eq!(mix::harbour(&scene), 0.);
    }
    assert!(!heard(close(busy)).is_empty());
}

#[test]
fn only_a_front_is_heard_from_the_middle_distance() {
    let scene = Scene {
        zoom: 0.45,
        front: true,
        ..Scene::default()
    };
    assert_eq!(heard(scene), [Layer::Rumble]);
    assert_eq!(heard(Scene { zoom: 0.8, ..scene }), []);
}

#[test]
fn each_place_has_its_own_sound() {
    let base = close(Scene::default());
    assert_eq!(heard(base), [Layer::Taiga]);
    let desert = Scene {
        setting: Setting::Desert,
        sand: 1.,
        ..base
    };
    assert_eq!(heard(desert), [Layer::Desert, Layer::Sand]);
    let tundra = Scene {
        setting: Setting::Tundra,
        ..base
    };
    assert_eq!(heard(tundra), [Layer::Tundra]);
    assert!(
        heard(Scene {
            ice: 0.08,
            ..tundra
        })
        .contains(&Layer::Ice)
    );
    assert!(
        heard(Scene {
            river: 0.08,
            ..base
        })
        .contains(&Layer::Stream)
    );
    let coast = heard(Scene {
        sea: 0.4,
        land: 0.6,
        ..base
    });
    assert!(coast.contains(&Layer::Waves) && coast.contains(&Layer::Gulls));
    for (scene, layer) in [
        (
            Scene {
                factory: 0.8,
                ..base
            },
            Layer::Factory,
        ),
        (
            Scene {
                market: 0.8,
                ..base
            },
            Layer::Market,
        ),
    ] {
        assert!(heard(scene).contains(&layer));
    }
    assert!(mix::harbour(&Scene { port: 1., ..base }) > 0.9);
}

#[test]
fn wasteland_is_nearly_quiet_and_nuclear_wasteland_crackles() {
    let living = close(Scene::default());
    let waste = Scene {
        waste: 1.,
        ..living
    };
    assert!(gain(waste, Layer::Taiga) < 0.15 * gain(living, Layer::Taiga));
    assert_eq!(gain(waste, Layer::Geiger), 0.);
    let nuclear = Scene {
        nuclear: 1.,
        ..waste
    };
    assert!(gain(nuclear, Layer::Geiger) > 0.9);
}

#[test]
fn off_the_map_there_is_nothing() {
    let scene = close(Scene {
        on_map: 0.,
        ..Scene::default()
    });
    assert_eq!(heard(scene), []);
}

#[test]
fn layers_glide_over_one_to_two_seconds() {
    let mut target = [0.; mix::LAYERS];
    target[0] = 1.;
    let mut smoother = Smoother::default();
    let run = |s: &mut Smoother, t: &mix::Gains, seconds: f32| {
        for _ in 0..(seconds * 60.) as u32 {
            s.step(t, 1. / 60.);
        }
        s.gains[0]
    };
    let early = run(&mut smoother, &target, 0.2);
    assert!(early < 0.5, "{early}");
    let settled = run(&mut smoother, &target, 1.4);
    assert!(settled > 0.95, "{settled}");
    let silent = run(&mut smoother, &[0.; mix::LAYERS], 3.);
    assert_eq!(silent, 0., "not a whisper left");
}

#[test]
fn the_view_is_read_from_the_camera() {
    let session = crate::game::Session::new(
        &MapConfig {
            width: 320,
            height: 200,
            seed: 7,
            setting: Setting::Taiga,
            nations: 4,
        },
        crate::game::Difficulty::Normal,
    );
    let mut camera = GameCamera::new([320., 200.], 20., [1360., 800.]);
    let whole = view::observe(&camera, &session.world);
    assert!(whole.zoom > 0.99 && !whole.front);
    assert_eq!(heard(whole), []);
    camera.set_zoom(0.05);
    camera.look_at([160., 100.]);
    let near = view::observe(&camera, &session.world);
    assert!(near.on_map > 0.9 && (near.land + near.sea + near.river - 1.).abs() < 1e-4);
    let listener = view::listener(&camera, session.world.map());
    assert!((listener.centre[0] - 160.).abs() < 1. && (listener.centre[1] - 100.).abs() < 1.);
    assert!(listener.half[0] > 10. && listener.half[0] < 100.);
}

// ---- Events. ----

struct Flat;

impl Places for Flat {
    fn nation(&self, id: NationId) -> Option<[f32; 2]> {
        Some([f32::from(id) * 100., 0.])
    }
    fn building(&self, _: BuildingId) -> Option<[f32; 2]> {
        Some([0., 0.])
    }
    fn cell(&self, cell: u32) -> [f32; 2] {
        [cell as f32, 0.]
    }
}

const HERE: Listener = Listener {
    centre: [0., 0.],
    half: [50., 30.],
};

struct Room {
    cues: Cues,
    invaders: Vec<NationId>,
    speed: u32,
    mirv: bool,
}

impl Room {
    fn new() -> Self {
        Self {
            cues: Cues::new(US),
            invaders: Vec::new(),
            speed: 1,
            mirv: false,
        }
    }

    fn shots(&mut self) -> Vec<Shot> {
        self.cues
            .take()
            .into_iter()
            .filter_map(|m| match m {
                Message::Play(shot) => Some(shot),
                _ => None,
            })
            .collect()
    }

    fn hear(&mut self, event: Event) -> Vec<Id> {
        self.cues.hear(&event, &Flat, &HERE);
        self.shots().iter().map(|s| s.id).collect()
    }

    /// Let `seconds` of frames pass, and say what sounded.
    fn wait(&mut self, seconds: f32) -> Vec<Id> {
        for _ in 0..(seconds * 20.).round() as u32 {
            self.cues.advance(0.05, self.speed, self.mirv);
            self.cues.watch(&self.invaders, &Flat, &HERE);
        }
        self.shots().iter().map(|s| s.id).collect()
    }
}

fn war(attacker: NationId, defender: NationId) -> Event {
    Event::WarStarted { attacker, defender }
}

fn strike(kind: StrikeKind, against: Option<NationId>) -> Event {
    Event::StrikeLaunched {
        id: 1,
        kind,
        by: 3,
        cell: 10,
        against,
        arrives: 100,
    }
}

fn warhead() -> Event {
    Event::StrikeLanded {
        id: 1,
        kind: StrikeKind::Mirv,
        by: 3,
        cell: 10,
        cells: 5,
        troops_killed: 0.,
    }
}

fn losing() -> Event {
    Event::LosingLand {
        nation: US,
        to: 2,
        lost: 30,
    }
}

const PHONE: Id = Id::Telephone;
const URGENT: [Id; 2] = [Id::TelephoneAgain, Id::TelephoneAgain];

#[test]
fn only_what_concerns_us_sounds() {
    let mut room = Room::new();
    room.wait(1.);
    for event in [
        war(2, 3),
        Event::AllianceOffered { from: 2, to: 3 },
        Event::AllianceFormed { a: 2, b: 3 },
        Event::AllianceBroken { by: 2, other: 3 },
        Event::Landed {
            nation: 2,
            cell: 1,
            against: None,
        },
        strike(StrikeKind::Nuke, Some(2)),
        Event::BuildingStarted {
            id: 1,
            nation: 2,
            kind: BuildingKind::City,
        },
        Event::BuildingFinished {
            id: 1,
            nation: 2,
            level: 1,
        },
        Event::PoolExhausted { nation: 2 },
        Event::TradeArrived {
            from: US,
            to: 2,
            gold: 5.,
            cell: 0,
        },
    ] {
        assert_eq!(room.hear(event), [], "{event:?}");
    }
    // Others falling and rising are news.
    let fallen = Event::NationEliminated {
        nation: 4,
        by: Some(2),
        gold: 0.,
    };
    assert_eq!(room.hear(fallen), [Id::PieceFalls]);
    assert_eq!(room.hear(Event::LeaderAlert { nation: 5 }), [Id::LowBell]);
}

#[test]
fn our_own_doings_are_objects_on_the_table() {
    let mut room = Room::new();
    room.wait(1.);
    assert_eq!(
        room.hear(Event::BuildingStarted {
            id: 1,
            nation: US,
            kind: BuildingKind::City,
        }),
        [Id::Counter]
    );
    assert_eq!(
        room.hear(Event::BuildingFinished {
            id: 1,
            nation: US,
            level: 1,
        }),
        [Id::BrassTick]
    );
    assert_eq!(room.hear(war(US, 2)), [Id::Stamp, Id::Snare]);
    assert_eq!(
        room.hear(Event::AllianceOffered { from: 2, to: US }),
        [Id::TelegramBell]
    );
    assert_eq!(
        room.hear(Event::AllianceFormed { a: 2, b: US }),
        [Id::WaxSeal, Id::PaperSlip]
    );
    assert_eq!(
        room.hear(Event::AllianceBroken { by: 2, other: US }),
        [Id::PaperTear, Id::Stamp, Id::HeavyWood]
    );
    assert_eq!(
        room.hear(Event::Landed {
            nation: US,
            cell: 3,
            against: Some(2),
        }),
        [Id::ShipHorn]
    );
    assert_eq!(
        room.hear(strike(StrikeKind::Missile, Some(US))),
        [Id::Siren]
    );
}

#[test]
fn the_telephone_rings_once_for_an_invasion() {
    let mut room = Room::new();
    assert_eq!(room.wait(1.), []);
    room.invaders = vec![2];
    assert_eq!(room.wait(1.), [PHONE]);
    assert_eq!(room.wait(120.), [], "not while it goes on");
    // Broken off and resumed within the half minute is the same invasion.
    room.invaders.clear();
    room.wait(10.);
    room.invaders = vec![2];
    assert_eq!(room.wait(1.), []);
    // Long after, it is news again.
    room.invaders.clear();
    room.wait(40.);
    room.invaders = vec![2];
    assert_eq!(room.wait(1.), [PHONE]);
}

#[test]
fn several_fronts_opening_together_make_one_call() {
    let mut room = Room::new();
    room.invaders = vec![2];
    room.wait(0.5);
    room.invaders = vec![2, 3, 4];
    assert_eq!(room.wait(1.), []);
    // A later one gets its own.
    room.wait(8.);
    room.invaders.push(5);
    assert_eq!(room.wait(1.), [PHONE]);
}

#[test]
fn the_telephone_grows_insistent_only_as_things_worsen() {
    let mut room = Room::new();
    room.invaders = vec![2];
    assert_eq!(room.wait(5.), [PHONE]);
    assert_eq!(room.hear(losing()), URGENT);
    room.wait(5.);
    assert_eq!(room.hear(losing()), [], "no worse than before");
    assert_eq!(room.hear(Event::PoolExhausted { nation: US }), URGENT);
    room.wait(5.);
    assert_eq!(room.hear(Event::PoolExhausted { nation: US }), []);
    assert_eq!(room.hear(losing()), []);
    // Peace, then a new war: it starts over.
    room.invaders.clear();
    room.wait(40.);
    room.invaders = vec![3];
    assert_eq!(room.wait(1.), [PHONE]);
    assert_eq!(room.hear(losing()), URGENT);
}

#[test]
fn repeats_merge_and_more_so_in_fast_play() {
    let mut room = Room::new();
    room.wait(1.);
    let tick = Event::BuildingFinished {
        id: 1,
        nation: US,
        level: 1,
    };
    assert_eq!(room.hear(tick), [Id::BrassTick]);
    assert_eq!(room.hear(tick), []);
    room.wait(2.);
    assert_eq!(room.hear(tick), [Id::BrassTick]);
    room.speed = 4;
    room.wait(2.);
    assert_eq!(room.hear(tick), [], "at four times, two seconds is soon");
    room.wait(5.);
    assert_eq!(room.hear(tick), [Id::BrassTick]);
}

#[test]
fn a_mirv_silences_everything_until_its_last_warhead() {
    let mut room = Room::new();
    room.wait(1.);
    room.cues
        .hear(&strike(StrikeKind::Mirv, Some(US)), &Flat, &HERE);
    let out = room.cues.take();
    assert_eq!(out[0], Message::Cut, "all other sound cuts out first");
    assert!(
        matches!(out[1], Message::Play(s) if s.id == Id::LowTone && s.through_silence),
        "{out:?}"
    );
    assert_eq!(out.len(), 2);
    room.mirv = true;
    room.invaders = vec![3];
    assert_eq!(room.wait(3.), []);
    for event in [
        war(US, 2),
        strike(StrikeKind::Nuke, Some(US)),
        losing(),
        Event::LeaderAlert { nation: 2 },
    ] {
        assert_eq!(room.hear(event), []);
    }
    room.cues.touch(Touch::Key);
    assert!(room.shots().is_empty());
    assert_eq!(room.hear(warhead()), [Id::Impact]);
    room.wait(1.);
    assert_eq!(room.hear(warhead()), [Id::Impact]);
    room.mirv = false;
    assert_eq!(room.wait(2.), [], "the quiet after");
    assert!(room.cues.silence());
    // What began under the silence is told once it lifts.
    assert_eq!(room.wait(2.), [PHONE]);
}

#[test]
fn a_harbour_rings_now_and_then_not_on_a_beat() {
    let mut room = Room::new();
    let mut rang = Vec::new();
    for second in 0..120 {
        room.wait(1.);
        room.cues.harbour(1.);
        if !room.shots().is_empty() {
            rang.push(second);
        }
    }
    let gaps: Vec<i32> = rang.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.iter().all(|g| (11..=24).contains(g)), "{gaps:?}");
    assert!(gaps.windows(2).any(|g| g[0] != g[1]), "{gaps:?}");
}

#[test]
fn the_end_sounds_once() {
    let mut room = Room::new();
    room.wait(1.);
    let fall = Event::NationEliminated {
        nation: US,
        by: Some(2),
        gold: 0.,
    };
    assert_eq!(room.hear(fall), [Id::LampClick]);
    assert_eq!(room.hear(Event::Victory { nation: 2 }), []);
    let mut room = Room::new();
    assert_eq!(room.hear(Event::Victory { nation: US }), [Id::Trumpet]);
    assert_eq!(room.hear(Event::Victory { nation: US }), []);
}

#[test]
fn what_is_off_the_screen_is_muffled_and_to_its_side() {
    let near = HERE.place(Some([10., 0.]), Bus::Events);
    assert!(near.0 == 1. && near.2 == 0. && near.1.abs() < 0.2);
    let (gain, pan, muffle) = HERE.place(Some([-900., 0.]), Bus::Events);
    assert!(gain < 1. && pan < -0.5 && muffle > 0.);
    let east = HERE.place(Some([900., 0.]), Bus::Alarms);
    assert!(east.1 > 0.5 && east.2 > muffle && east.0 > gain);
    assert_eq!(HERE.place(None, Bus::Events), (1., 0., 0.));
}

#[test]
fn pausing_fades_the_ambience_out() {
    let mut director = Director::default();
    let mut frames = |speed: u32, seconds: f32| {
        for _ in 0..(seconds * 60.) as u32 {
            director.update(Moment {
                speed,
                scene: Some(close(Scene::default())),
                ..Moment::still(1. / 60., Volumes::default())
            });
        }
        director.frame().layers[Layer::Taiga as usize]
    };
    assert!(frames(1, 3.) > 0.3);
    assert!(frames(0, 0.2) > 0.1, "a fade, not a cut");
    assert_eq!(frames(0, 3.), 0.);
    assert!(frames(4, 3.) > 0.3);
}

#[test]
fn volumes_step_and_stop_at_the_ends() {
    let mut v = Volumes::default();
    v.nudge(Channel::Alarms, 9);
    v.nudge(Channel::Events, -100);
    assert_eq!((v.alarms, v.events), (STEPS, 0));
    assert_eq!(v.gain(Bus::Events), 0.);
    assert_eq!(v.gain(Bus::Ambience), 1.);
    v.muted = true;
    assert_eq!(v.gain(Bus::Alarms), 0.);
}

// ---- The mixer. ----

/// A bank with a plain tone for every clip, one second long.
fn tones() -> Arc<Bank> {
    let bank = Bank::default();
    for &id in Id::ALL {
        let data = (0..RATE)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                ((t * 200. * std::f32::consts::TAU).sin() * 16_000.) as i16
            })
            .collect();
        bank.put(
            id,
            Clip {
                rate: RATE,
                channels: 1,
                data,
            },
        );
    }
    Arc::new(bank)
}

fn run(mixer: &mut Mixer, seconds: f32) -> Wave {
    let mut data = vec![0.; (seconds * RATE as f32) as usize * 2];
    mixer.render(&mut data);
    Wave {
        rate: RATE,
        channels: 2,
        data,
    }
}

fn shot(id: Id, priority: u8) -> Message {
    Message::Play(Shot {
        id,
        bus: Bus::Events,
        gain: 1.,
        pan: 0.,
        muffle: 0.,
        delay: 0.,
        priority,
        through_silence: false,
    })
}

fn frame(taiga: f32, silence: bool) -> Message {
    let mut layers = [0.; mix::LAYERS];
    layers[Layer::Taiga as usize] = taiga;
    Message::Frame(Frame {
        layers,
        volumes: Volumes::default(),
        focused: true,
        silence,
    })
}

/// No step bigger than a 200 Hz tone at this peak could take, with room for a
/// ramp: a click would be many times it.
fn assert_smooth(w: &Wave) {
    let step = analysis::largest_step(w);
    assert!(step < 0.05, "a step of {step}");
}

#[test]
fn nothing_asked_is_nothing_played() {
    let (send, receive) = mixer::channel();
    let mut mixer = Mixer::new(tones(), receive);
    send.send(frame(0., false)).unwrap();
    assert_eq!(run(&mut mixer, 1.).peak(), 0.);
}

#[test]
fn loops_go_round_and_fade_without_clicks() {
    let (send, receive) = mixer::channel();
    let mut mixer = Mixer::new(tones(), receive);
    send.send(frame(1., false)).unwrap();
    let on = run(&mut mixer, 2.5);
    assert!(on.peak() > 0.3);
    assert_smooth(&on);
    send.send(frame(0., false)).unwrap();
    let off = run(&mut mixer, 1.);
    assert_smooth(&off);
    assert_eq!(off.slice(RATE as usize / 2, RATE as usize).peak(), 0.);
}

#[test]
fn a_mirv_cuts_everything_quickly_and_cleanly() {
    let (send, receive) = mixer::channel();
    let mut mixer = Mixer::new(tones(), receive);
    send.send(frame(1., false)).unwrap();
    send.send(shot(Id::Siren, 4)).unwrap();
    assert!(run(&mut mixer, 0.3).peak() > 0.3);
    send.send(frame(1., true)).unwrap();
    send.send(Message::Cut).unwrap();
    let cut = run(&mut mixer, 0.5);
    assert_smooth(&cut);
    let after = RATE as usize / 25;
    assert_eq!(cut.slice(after, cut.frames()).peak(), 0., "within 40 ms");
    send.send(shot(Id::Stamp, 2)).unwrap();
    assert_eq!(run(&mut mixer, 0.2).peak(), 0.);
}

#[test]
fn voices_are_limited_and_alarms_come_first() {
    let (send, receive) = mixer::channel();
    let mut mixer = Mixer::new(tones(), receive);
    send.send(frame(0., false)).unwrap();
    for _ in 0..MAX_VOICES * 3 {
        send.send(shot(Id::Stamp, 2)).unwrap();
    }
    let loud = run(&mut mixer, 0.2);
    assert_eq!(mixer.voices(), MAX_VOICES);
    assert!(loud.peak() < 1., "never to full scale: {}", loud.peak());
    send.send(shot(Id::Siren, 4)).unwrap();
    send.send(shot(Id::Ratchet, 1)).unwrap();
    run(&mut mixer, 0.2);
    assert_eq!(mixer.voices(), MAX_VOICES, "the siren took a place");
    run(&mut mixer, 1.2);
    assert_eq!(mixer.voices(), 0);
}

#[test]
fn losing_focus_fades_to_nothing_and_mute_is_mute() {
    let (send, receive) = mixer::channel();
    let mut mixer = Mixer::new(tones(), receive);
    send.send(frame(1., false)).unwrap();
    run(&mut mixer, 0.5);
    let Message::Frame(mut away) = frame(1., false) else {
        unreachable!()
    };
    away.focused = false;
    send.send(Message::Frame(away)).unwrap();
    let fade = run(&mut mixer, 1.);
    assert_smooth(&fade);
    assert_eq!(fade.slice(RATE as usize / 2, RATE as usize).peak(), 0.);
    away.focused = true;
    away.volumes.muted = true;
    send.send(Message::Frame(away)).unwrap();
    run(&mut mixer, 0.5);
    assert_eq!(run(&mut mixer, 0.5).peak(), 0.);
}

#[test]
fn a_clip_not_yet_decoded_is_skipped() {
    let (send, receive) = mixer::channel();
    let mut mixer = Mixer::new(Arc::new(Bank::default()), receive);
    send.send(frame(1., false)).unwrap();
    send.send(shot(Id::Stamp, 2)).unwrap();
    assert_eq!(run(&mut mixer, 0.1).peak(), 0.);
    assert_eq!(mixer.voices(), 0);
}

#[test]
fn an_unheard_queue_fills_and_drops_without_waiting() {
    let (send, _receive) = mixer::channel();
    let refused = (0..1000).filter(|_| send.try_send(Message::Cut).is_err());
    assert!(refused.count() > 500);
}

// ---- The recordings as processed. ----

#[test]
fn every_clip_is_made_tamed_and_every_loop_closes() {
    for (i, (recipe, &id)) in RECIPES.iter().zip(Id::ALL).enumerate() {
        assert_eq!(recipe.id, id, "row {i} is out of order");
    }
    assert_eq!(RECIPES.len(), Id::ALL.len());
    std::thread::scope(|scope| {
        for recipes in RECIPES.chunks(10) {
            scope.spawn(move || {
                for recipe in recipes {
                    let id = recipe.id;
                    let w = bank::build(recipe).unwrap();
                    let peak = analysis::db(w.peak());
                    assert!(peak <= CEILING_DB + 0.01, "{id:?} peaks at {peak}");
                    assert!(peak > -30., "{id:?} is all but silent: {peak}");
                    let edge = |f: usize| w.level(f);
                    match recipe.cut {
                        Cut::Once { .. } => {
                            assert!(edge(0) < 0.001, "{id:?} starts abruptly");
                            assert!(edge(w.frames() - 1) < 0.01, "{id:?} stops abruptly");
                        }
                        Cut::Loop { .. } => {
                            let [jump, _] = analysis::seam(&w);
                            assert!(jump < 0.75, "{id:?} jumps {jump} at the seam");
                        }
                    }
                }
            });
        }
    });
}

#[test]
fn a_closed_loop_runs_on_from_its_end() {
    let tone = |i: usize| (i as f32 * 0.013).sin();
    let w = Wave::mono(1000, (0..5000).map(tone).collect());
    let closed = bank::close_loop(&w, 500);
    assert_eq!(closed.frames(), 4500);
    // The first sample is what followed the last one in the source.
    assert!((closed.data[0] - tone(4500)).abs() < 1e-4);
}
