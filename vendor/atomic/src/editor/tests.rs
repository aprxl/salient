use super::*;
use winit::event::ElementState;

fn district() -> Editor {
    let doc = Document::load(std::path::Path::new("scenes/district07.json")).unwrap();
    Editor::new(doc, [1360., 800.])
}
fn click(e: &mut Editor, x: f32, y: f32, shift: bool) {
    e.event(&InputEvent::MouseButton {
        button: MouseButton::Left,
        state: ElementState::Pressed,
        position: (x, y),
        modifiers: if shift {
            ModifiersState::SHIFT
        } else {
            ModifiersState::empty()
        },
    })
    .unwrap();
}

#[test]
fn pick_and_play_from_viewport_restore_editor() {
    let mut e = district();
    e.select(None);
    click(&mut e, 654., 445., false);
    assert_eq!(e.selected, Some(0));
    let before = e.camera;
    click(&mut e, 654., 509., true);
    let play = e.play.as_ref().unwrap();
    assert!(play.player.feet[2] < 0.);
    assert!(e.captured);
    e.key(KeyCode::Escape, ModifiersState::empty()).unwrap();
    assert_eq!(e.camera, before);
    assert_eq!(e.selected, Some(0));
    assert!(!e.captured);
    e.action(Action::Start).unwrap();
    assert!((e.play.as_ref().unwrap().player.feet[2] - 13.).abs() < 0.01);
}

#[test]
fn place_box_on_path_and_undo() {
    let mut e = district();
    e.action(Action::Add).unwrap();
    let i = e.selected.unwrap();
    let original = e.scene().objects[i].position;
    e.cursor = (654., 510.);
    e.click_world(ModifiersState::CONTROL).unwrap();
    assert!(e.scene().objects[i].bounds().min[1].abs() < 0.001);
    e.action(Action::Undo).unwrap();
    assert_eq!(e.scene().objects[i].position, original);
}

#[test]
fn typed_properties_are_validated_and_undoable() {
    let mut e = district();
    e.action(Action::Field(3)).unwrap();
    e.event(&InputEvent::Text("-5".into())).unwrap();
    assert!(e.commit().is_err());
    assert!(!e.doc.dirty());
    e.key(KeyCode::Escape, ModifiersState::empty()).unwrap();
    e.action(Action::Field(3)).unwrap();
    e.event(&InputEvent::Text("1,8".into())).unwrap();
    e.key(KeyCode::Enter, ModifiersState::empty()).unwrap();
    assert_eq!(e.scene().objects[0].size[0], 1.8);
    e.action(Action::Duplicate).unwrap();
    let index = e.selected.unwrap();
    assert_ne!(e.scene().objects[index].id, e.scene().objects[0].id);
    e.action(Action::Undo).unwrap();
    e.action(Action::Undo).unwrap();
    assert!(!e.doc.dirty());
    e.action(Action::Redo).unwrap();
    e.request_close();
    assert!(e.closing && !e.exit);
    e.action(Action::Cancel).unwrap();
    assert!(e.doc.dirty() && !e.closing);
}

#[test]
#[ignore = "requires a graphics adapter"]
fn rendered_controls_drive_the_scene() {
    let mut e = district();
    let pixels = crate::cli::capture(&mut e, 1360, 800, true).unwrap();
    assert_eq!(pixels.len(), 1360 * 800 * 4);
    let pixel = |x: usize, y: usize| &pixels[(y * 1360 + x) * 4..][..3];
    assert_eq!(pixel(695, 16), [255, 189, 98]);
    assert!(pixel(654, 455) != pixel(570, 455));
    click(&mut e, 1250., 201., false);
    assert!(e.scene().objects[0].open);
    click(&mut e, 1085., 25., false);
    assert!(!e.scene().objects[0].open);
    click(&mut e, 1115., 310., false);
    assert!(e.number.is_some());
    click(&mut e, 650., 26., false);
    assert!(e.play.is_some());
    let playing = crate::cli::capture(&mut e, 1360, 800, true).unwrap();
    assert_ne!(&playing[..3], &pixels[..3]);
    e.key(KeyCode::Escape, ModifiersState::empty()).unwrap();
    assert_eq!(e.selected, Some(0));
}

fn lab() -> Editor {
    Editor::new(Document::load(&crate::map_path(0)).unwrap(), [1360., 800.])
}
fn release(e: &mut Editor, position: (f32, f32)) {
    e.event(&InputEvent::MouseButton {
        button: MouseButton::Left,
        state: ElementState::Released,
        position,
        modifiers: ModifiersState::empty(),
    })
    .unwrap();
}

#[test]
fn one_drag_one_edit_and_cancel_restores_the_original() {
    let mut e = lab();
    let original = e.object().unwrap().clone();
    let [x, y] = e.camera.project(original.position, e.area()).unwrap();
    click(&mut e, x + 70., y, false);
    for dx in 1..=35 {
        e.event(&InputEvent::MouseMoved {
            position: (x + 70. + dx as f32, y),
            delta: (1., 0.),
        })
        .unwrap();
    }
    let preview = e.object().unwrap().clone();
    assert!(preview.position[0] > original.position[0] + 0.5);
    assert_eq!(preview.position[1..], original.position[1..]);
    assert!(!e.doc.dirty());
    release(&mut e, (x + 105., y));
    assert_eq!(e.object(), Some(&preview));
    e.action(Action::Undo).unwrap();
    assert_eq!(e.object(), Some(&original));
    assert!(!e.doc.dirty());
    e.key(KeyCode::KeyR, ModifiersState::empty()).unwrap();
    click(&mut e, x, y, false);
    e.event(&InputEvent::MouseMoved {
        position: (x + 35., y),
        delta: (35., 0.),
    })
    .unwrap();
    assert!(e.object().unwrap().size[2] > original.size[2]);
    e.key(KeyCode::Escape, ModifiersState::empty()).unwrap();
    release(&mut e, (x + 35., y));
    assert_eq!(e.object(), Some(&original));
    assert!(!e.doc.dirty());
}

#[test]
fn map_switch_never_discards_unsaved_work() {
    let mut e = lab();
    e.action(Action::Add).unwrap();
    assert!(e.action(Action::Load(1)).is_err());
    assert!(e.doc.dirty());
    e.action(Action::Undo).unwrap();
    let revision = e.revision();
    e.action(Action::Load(1)).unwrap();
    assert_ne!(e.revision(), revision);
    assert_eq!(e.scene().name, "District 07");
    assert_eq!(e.scene().objects[0].rotation, [0.; 3]);
    e.action(Action::Load(0)).unwrap();
    assert_eq!(e.scene().name, "Movement lab");
    e.action(Action::Start).unwrap();
    assert_eq!(e.play.as_ref().unwrap().player.feet[1], 0.);
}

#[test]
#[ignore = "requires a graphics adapter"]
fn rendered_gizmos_and_map_menu_use_their_visible_targets() {
    let mut e = lab();
    let render = |e: &mut Editor| crate::cli::capture(e, 1360, 800, true).unwrap();
    let first = render(&mut e);
    click(&mut e, 374., 87., false);
    assert_eq!(e.tool, Tool::Rotate);
    let rotated = render(&mut e);
    assert!(rotated != first);
    click(&mut e, 476., 87., false);
    assert_eq!(e.tool, Tool::Scale);
    let [x, y] = e
        .camera
        .project(e.object().unwrap().position, e.area())
        .unwrap();
    click(&mut e, x + 70., y, false);
    e.event(&InputEvent::MouseMoved {
        position: (x + 100., y),
        delta: (30., 0.),
    })
    .unwrap();
    assert!(e.preview().is_some());
    let preview = render(&mut e);
    assert!(preview != first);
    e.cancel_drag();
    click(&mut e, 184., 25., false);
    assert!(e.map_menu);
    render(&mut e);
    click(&mut e, 184., 110., false);
    assert_eq!(e.scene().name, "District 07");
}

#[test]
#[ignore = "requires a graphics adapter"]
fn play_camera_roll_and_debug_overlay_are_visible() {
    let mut e = lab();
    e.action(Action::Start).unwrap();
    e.key(KeyCode::F3, ModifiersState::empty()).unwrap();
    let start = crate::cli::capture(&mut e, 1360, 800, true).unwrap();
    let play = e.play.as_mut().unwrap();
    for _ in 0..19 {
        play.step(
            1. / 60.,
            PlayerInput {
                lean: 1.,
                ..Default::default()
            },
        );
    }
    let view = e.view();
    assert!((view.roll.to_degrees() - 10.).abs() < 0.001);
    for uv in [[0.35, 0.65], [0.8, 0.4]] {
        let ray = view.ray(uv, 1.7);
        let p = atomic::math::add(view.position, atomic::math::mul(ray, 8.));
        let pixel = view.project(p, e.area()).unwrap();
        assert!((pixel[0] - uv[0] * 1360.).abs() < 0.001);
        assert!((pixel[1] - uv[1] * 800.).abs() < 0.001);
    }
    let rolled = crate::cli::capture(&mut e, 1360, 800, true).unwrap();
    let offset = (1360 * 21 + 45) * 4;
    assert_eq!(&rolled[offset..offset + 3], &[25, 28, 34]);
    let changes = rolled
        .iter()
        .zip(start)
        .filter(|(a, b)| a.abs_diff(*b) > 25)
        .count();
    assert!(changes > rolled.len() / 10);
    image::save_buffer(
        "target/movement-lean.png",
        &rolled,
        1360,
        800,
        image::ColorType::Rgba8,
    )
    .unwrap();
    e.key(KeyCode::KeyR, ModifiersState::empty()).unwrap();
    assert_eq!(e.view().roll, 0.);
    e.key(KeyCode::Escape, ModifiersState::empty()).unwrap();
    assert_eq!(e.camera, e.doc.scene().camera);
}

#[test]
fn tuning_survives_play_reset_and_map_changes_but_never_touches_a_scene() {
    use Setting::*;
    let mut e = lab();
    let defaults = e.settings;
    let key = |e: &mut Editor, key| e.key(key, ModifiersState::empty()).unwrap();
    key(&mut e, KeyCode::F4);
    assert!(e.player_tab);
    e.action(Action::Tune(WalkSpeed)).unwrap();
    e.event(&InputEvent::Text("4,25".into())).unwrap();
    key(&mut e, KeyCode::Enter);
    assert_eq!(e.settings[WalkSpeed], 4.25);
    e.action(Action::Start).unwrap();
    let player = &e.play.as_ref().unwrap().player;
    assert_eq!(player.settings, e.settings);
    key(&mut e, KeyCode::F4);
    assert!(e.play_panel && !e.captured);
    e.tune(LeanAngle, 25.).unwrap();
    let play = e.play.as_mut().unwrap();
    let forward = PlayerInput {
        movement: [0., 1.],
        ..Default::default()
    };
    for _ in 0..20 {
        play.step(1. / 60., forward);
    }
    let feet = play.player.feet;
    assert!((play.player.speed() - 4.25).abs() < 0.001);
    e.tune(WalkSpeed, 3.8).unwrap();
    let play = e.play.as_mut().unwrap();
    assert_eq!(play.player.feet, feet);
    assert!((play.player.speed() - 4.25).abs() < 0.001);
    for _ in 0..5 {
        play.step(1. / 60., forward);
    }
    assert!((play.player.speed() - 3.8).abs() < 0.001);
    key(&mut e, KeyCode::KeyR);
    assert_eq!(e.play.as_ref().unwrap().player.settings[LeanAngle], 25.);
    key(&mut e, KeyCode::Escape);
    assert!(!e.doc.dirty() && e.doc.revision() == 0);
    e.action(Action::Load(1)).unwrap();
    assert_eq!(e.settings[WalkSpeed], 3.8);
    assert_eq!(e.settings[LeanAngle], 25.);
    assert_eq!(lab().settings, defaults);
    e.action(Action::Start).unwrap();
    assert_eq!(e.play.as_ref().unwrap().player.settings, e.settings);
    e.action(Action::Defaults).unwrap();
    assert_eq!(e.play.as_ref().unwrap().player.settings, defaults);
    assert!(!e.doc.dirty());
}

#[test]
fn sensitivity_only_changes_captured_player_look() {
    let mut e = lab();
    let input = Input::new(1.);
    let step = |e: &mut Editor| e.update(&input, 1. / 60., (100., -40.));
    e.tune(Setting::Sensitivity, 150.).unwrap();
    e.captured = true;
    let camera = e.camera;
    step(&mut e);
    assert!((e.camera.yaw - camera.yaw - 0.2).abs() < 1e-5);
    e.camera = camera;
    e.action(Action::Start).unwrap();
    step(&mut e);
    assert!((e.view().yaw - camera.yaw - 0.3).abs() < 1e-5);
    assert!((e.view().pitch - 0.12).abs() < 1e-5);
    e.key(KeyCode::F4, ModifiersState::empty()).unwrap();
    let yaw = e.view().yaw;
    step(&mut e);
    assert_eq!(e.view().yaw, yaw);
    e.tune(Setting::Sensitivity, 50.).unwrap();
    e.key(KeyCode::F4, ModifiersState::empty()).unwrap();
    assert!(e.captured);
    step(&mut e);
    assert!((e.view().yaw - yaw - 0.1).abs() < 1e-5);
}

#[test]
fn invalid_edits_do_not_replace_working_values() {
    use Setting::*;
    let mut e = lab();
    let initial = e.settings;
    e.action(Action::ShowPlayer(true)).unwrap();
    e.action(Action::Tune(SprintRamp)).unwrap();
    e.event(&InputEvent::Text("0".into())).unwrap();
    assert!(e.commit().is_err());
    e.key(KeyCode::Escape, ModifiersState::empty()).unwrap();
    assert!(e.tune(SprintSpeed, 1.).is_err());
    assert!(e.tune(CrouchSpeed, 5.).is_err());
    for key in Setting::ALL {
        assert!(e.tune(key, f32::NAN).is_err());
        assert!(e.tune(key, f32::INFINITY).is_err());
    }
    assert_eq!(e.settings, initial);
}

#[test]
#[ignore = "requires a graphics adapter"]
fn player_tab_and_live_panel_use_the_rendered_controls() {
    use Setting::*;
    let mut e = lab();
    let draw = |e: &mut Editor, name: &str| {
        let [w, h] = e.layout.size.map(|v| v as u32);
        let pixels = crate::cli::capture(e, w, h, true).unwrap();
        image::save_buffer(
            format!("target/{name}.png"),
            &pixels,
            w,
            h,
            image::ColorType::Rgba8,
        )
        .unwrap();
    };
    let check_fields = |e: &Editor| {
        for key in Setting::ALL {
            for target in [Action::Tune(key), Action::Slide(key)] {
                let x = if matches!(target, Action::Tune(_)) {
                    e.layout.size[0] - 68.
                } else {
                    e.layout.size[0] - 140.
                };
                assert!(
                    (0..e.layout.size[1] as i32)
                        .any(|y| e.controls.hit((x, y as f32)) == Some(target.clone())),
                    "missing {target:?}"
                );
            }
        }
    };
    crate::cli::capture(&mut e, 1360, 800, true).unwrap();
    click(&mut e, 1240., 76., false);
    assert!(e.player_tab);
    draw(&mut e, "player-settings");
    check_fields(&e);
    click(&mut e, 1290., 150., false);
    e.event(&InputEvent::Text("3.55".into())).unwrap();
    e.key(KeyCode::Enter, ModifiersState::empty()).unwrap();
    assert_eq!(e.settings[WalkSpeed], 3.55);
    e.cursor = (1290., 150.);
    e.event(&InputEvent::Scroll { delta: (0., 1.) }).unwrap();
    assert_eq!(e.settings[WalkSpeed], 3.6);
    click(&mut e, 1200., 150., false);
    assert!(e.slider.is_some());
    e.event(&InputEvent::MouseMoved {
        position: (1257., 150.),
        delta: (57., 0.),
    })
    .unwrap();
    assert_eq!(e.settings[WalkSpeed], e.settings[SprintSpeed]);
    e.key(KeyCode::Escape, ModifiersState::empty()).unwrap();
    assert_eq!(e.settings[WalkSpeed], 3.6);
    click(&mut e, 1160., 75., false);
    assert!(!e.player_tab);
    e.layout = Layout::new([960., 680.]);
    e.key(KeyCode::F4, ModifiersState::empty()).unwrap();
    draw(&mut e, "player-settings-compact");
    check_fields(&e);
    e.action(Action::Start).unwrap();
    e.key(KeyCode::F4, ModifiersState::empty()).unwrap();
    draw(&mut e, "player-settings-play");
    check_fields(&e);
    click(&mut e, 817., 607., false);
    e.event(&InputEvent::MouseMoved {
        position: (857., 607.),
        delta: (40., 0.),
    })
    .unwrap();
    assert_eq!(e.play.as_ref().unwrap().player.settings[Sensitivity], 300.);
    release(&mut e, (857., 607.));
    assert_eq!(e.settings[Sensitivity], 300.);
    assert!(!e.captured);
    assert_eq!(e.play.as_ref().unwrap().player.settings, e.settings);
    click(&mut e, 874., 650., false);
    assert_eq!(e.settings, ControllerSettings::default());
    click(&mut e, 400., 332., false);
    assert!(e.captured && !e.play_panel);
}

#[test]
fn inspector_model_playback_scrub_and_undo() {
    let mut e = lab();
    let index = e.scene().index("field.arms").unwrap();
    e.select(Some(index));
    assert!(e.handles().is_none());
    e.action(Action::Clip(1)).unwrap();
    e.animation.time = 0.;
    let input = Input::new(1.);
    assert!(e.update(&input, 0.05, (0., 0.)));
    assert_eq!(e.animation.time, 0.05);
    e.action(Action::Pause).unwrap();
    assert!(!e.update(&input, 0.05, (0., 0.)));
    assert_eq!(e.animation.time, 0.05);
    e.cursor = (1262., 549.);
    e.action(Action::Scrub).unwrap();
    release(&mut e, (1262., 549.));
    assert!(e.animation.paused && !e.animation.scrubbing);
    let link = e.object().unwrap().model.as_ref().unwrap();
    let clip = &link.asset.as_ref().unwrap().clips[link.clip];
    assert!((e.animation.time - clip.duration / 2.).abs() < 0.001);
    e.action(Action::Restart).unwrap();
    assert_eq!(e.animation.time, 0.);
    e.action(Action::Role).unwrap();
    assert!(!e.object().unwrap().first_person());
    e.action(Action::Undo).unwrap();
    assert!(e.object().unwrap().first_person());
}

#[test]
#[ignore = "requires a graphics adapter"]
fn model_preview_and_first_person_frames_are_skinned() {
    let mut e = lab();
    let render = |e: &mut Editor| crate::cli::capture(e, 960, 680, true).unwrap();
    e.layout = Layout::new([960., 680.]);
    e.select(Some(e.scene().index("field.arms").unwrap()));
    e.action(Action::Focus).unwrap();
    let idle = render(&mut e);
    click(&mut e, 918., 495., false);
    e.animation.time = 0.15;
    let frame = render(&mut e);
    assert!(
        idle.iter()
            .zip(&frame)
            .filter(|(a, b)| a.abs_diff(**b) > 24)
            .count()
            > 15000
    );
    click(&mut e, 744., 541., false);
    assert!(e.animation.paused);
    click(&mut e, 748., 200., false);
    assert!(!e.object().unwrap().first_person());
    let world = render(&mut e);
    assert!(world != frame);
    e.action(Action::Undo).unwrap();
    e.action(Action::Start).unwrap();
    let start = render(&mut e);
    let play = e.play.as_mut().unwrap();
    for _ in 0..14 {
        play.step(
            1. / 60.,
            PlayerInput {
                movement: [0., 1.],
                sprint: true,
                ..Default::default()
            },
        );
    }
    let running = render(&mut e);
    assert!(
        running
            .iter()
            .zip(start)
            .filter(|(a, b)| a.abs_diff(*b) > 35)
            .count()
            > 20000
    );
}

#[test]
fn a_resume_click_does_not_trigger_a_punch() {
    let mut e = lab();
    e.action(Action::Start).unwrap();
    e.event(&InputEvent::Focus(false)).unwrap();
    click(&mut e, 400., 300., false);
    assert!(
        e.play
            .as_ref()
            .unwrap()
            .body_pose(glam::Mat4::IDENTITY)
            .gesture
            .is_none()
    );
    click(&mut e, 400., 300., false);
    assert!(
        e.play
            .as_ref()
            .unwrap()
            .body_pose(glam::Mat4::IDENTITY)
            .gesture
            .is_some()
    );
    e.key(KeyCode::KeyR, ModifiersState::empty()).unwrap();
    e.key(KeyCode::F4, ModifiersState::empty()).unwrap();
    click(&mut e, 400., 300., false);
    assert!(
        e.play
            .as_ref()
            .unwrap()
            .body_pose(glam::Mat4::IDENTITY)
            .gesture
            .is_none()
    );
}

#[test]
#[ignore = "requires a graphics adapter"]
fn first_person_body_follows_look_and_actions() {
    let mut e = lab();
    let size = (1152, 684);
    e.layout = Layout::new([size.0 as f32, size.1 as f32]);
    e.action(Action::Start).unwrap();
    let mut surface = atomos::renderer::test_support::Scene::new(size).unwrap();
    let (device, queue) = surface.gpu();
    let mut world = crate::render::WorldRenderer::new(device, queue, size.0, size.1, e.scene());
    surface.set_background(Some(&world.color));
    let mut draw = |e: &Editor, key: &str| {
        let (device, queue) = surface.gpu();
        world.update_models(device, queue, e);
        world.update_camera(queue, &e.view(), e.area(), e.layout.size, None);
        let mut commands = device.create_command_encoder(&Default::default());
        world.draw(&mut commands);
        queue.submit([commands.finish()]);
        surface.frame(1.);
        let pixels = surface.pixels();
        image::save_buffer(
            format!("target/body-check-{key}.png"),
            &pixels,
            size.0,
            size.1,
            image::ColorType::Rgba8,
        )
        .unwrap();
        pixels
    };
    let step = |e: &mut Editor, n: usize, input: PlayerInput| {
        for _ in 0..n {
            e.play.as_mut().unwrap().step(1. / 60., input);
        }
    };
    let forward = draw(&e, "forward");
    e.play.as_mut().unwrap().punch();
    step(&mut e, 14, PlayerInput::default());
    let punch = draw(&e, "punch");
    let changes = |a: &[u8], b: &[u8]| {
        a.iter()
            .zip(b)
            .filter(|(a, b)| a.abs_diff(**b) > 16)
            .count()
    };
    assert!(changes(&forward, &punch) > 20000);
    step(&mut e, 30, PlayerInput::default());
    let recovered = draw(&e, "rest");
    assert!(changes(&forward, &recovered) < 2500);
    step(
        &mut e,
        1,
        PlayerInput {
            look: [0., -2.],
            ..Default::default()
        },
    );
    let down = draw(&e, "down");
    e.play
        .as_mut()
        .unwrap()
        .scene
        .objects
        .retain(|o| !o.first_person());
    let bare = draw(&e, "ground");
    assert!(changes(&down, &bare) > 100000);
    e.play = Some(Play::at(e.doc.scene(), [0., 0., 12.], 0.).unwrap());
    step(
        &mut e,
        20,
        PlayerInput {
            crouch: true,
            ..Default::default()
        },
    );
    draw(&e, "duck-level");
    step(
        &mut e,
        1,
        PlayerInput {
            look: [0., -2.],
            crouch: true,
            ..Default::default()
        },
    );
    draw(&e, "duck");
    e.play = Some(Play::at(e.doc.scene(), [5.3, 0., -13.45], 0.).unwrap());
    e.play.as_mut().unwrap().interact().unwrap();
    step(&mut e, 16, PlayerInput::default());
    draw(&e, "door");
}

fn press(e: &mut Editor, code: KeyCode) {
    e.event(&InputEvent::Key {
        code: Some(code),
        state: ElementState::Pressed,
        repeat: false,
        modifiers: ModifiersState::empty(),
    })
    .unwrap();
}

#[test]
fn viewer_isolates_the_document_and_preserves_a_good_preview() {
    let mut e = lab();
    let i = e.scene().index("field.arms").unwrap();
    e.select(Some(i));
    e.action(Action::Clip(1)).unwrap();
    e.action(Action::Focus).unwrap();
    e.animation.time = 0.21;
    let original = e.object().unwrap().clone();
    let camera = e.camera;
    let revision = e.doc.revision();
    press(&mut e, KeyCode::KeyV);
    let viewer = e.viewer.as_ref().unwrap();
    assert_eq!(viewer.entry().file, "field_body.glb");
    assert_eq!(e.scene().objects.len(), 1);
    let clip = viewer.clip;
    press(&mut e, KeyCode::ArrowDown);
    assert_ne!(e.viewer.as_ref().unwrap().clip, clip);
    assert!(e.update(&Input::new(1.), 0.05, (0., 0.)));
    assert_eq!(e.animation.time, 0.21);
    let file = std::path::Path::new("scenes/models/compact.glb");
    e.import_glb(file).unwrap();
    let n = e.viewer.as_ref().unwrap().entries.len();
    e.import_glb(file).unwrap();
    assert!(e.import_glb(&crate::map_path(0)).is_err());
    let viewer = e.viewer.as_ref().unwrap();
    assert_eq!(viewer.entries.len(), n);
    assert_eq!(viewer.entry().file, "compact.glb");
    press(&mut e, KeyCode::F5);
    assert!(e.play.is_none());
    press(&mut e, KeyCode::Escape);
    assert!(e.viewer.is_none() && !e.captured);
    assert_eq!(e.camera, camera);
    assert_eq!(e.selected, Some(i));
    assert_eq!(e.object(), Some(&original));
    assert_eq!(e.doc.revision(), revision);
    assert!(e.doc.dirty());
    e.action(Action::Undo).unwrap();
    assert!(!e.doc.dirty());
}

#[test]
fn viewer_orbit_zoom_pan_and_playback() {
    use viewer::Command;
    let mut e = district();
    e.action(Action::Viewer).unwrap();
    let initial = e.view();
    let drag = |e: &mut Editor, button| {
        e.event(&InputEvent::MouseButton {
            button,
            position: (510., 320.),
            state: ElementState::Pressed,
            modifiers: ModifiersState::empty(),
        })
        .unwrap();
        e.event(&InputEvent::MouseMoved {
            position: (570., 300.),
            delta: (60., -20.),
        })
        .unwrap();
        e.event(&InputEvent::MouseButton {
            button,
            position: (570., 300.),
            state: ElementState::Released,
            modifiers: ModifiersState::empty(),
        })
        .unwrap();
    };
    drag(&mut e, MouseButton::Left);
    let rotated = e.view();
    assert_ne!(initial.yaw, rotated.yaw);
    assert_ne!(initial.pitch, rotated.pitch);
    drag(&mut e, MouseButton::Right);
    assert_ne!(rotated.position, e.view().position);
    e.event(&InputEvent::Scroll { delta: (0., 1.) }).unwrap();
    assert!(e.viewer.as_ref().unwrap().zoom > 1.);
    press(&mut e, KeyCode::KeyF);
    assert_eq!(e.view(), initial);
    press(&mut e, KeyCode::KeyG);
    assert!(!e.viewer.as_ref().unwrap().grid);
    press(&mut e, KeyCode::Space);
    let v = e.viewer.as_mut().unwrap();
    assert!(!v.animated());
    assert!(v.tick(1.));
    assert_ne!(v.camera(e.layout.studio()).yaw, initial.yaw);
    v.command(Command::Speed, 0., &e.layout).unwrap();
    assert!(v.tick(0.5));
    assert_eq!(v.time, 1.75);
    v.time = v.duration() - 0.01;
    assert!(v.tick(0.04));
    assert!((v.time - 0.05).abs() < 0.0001);
    v.command(Command::Loop, 0., &e.layout).unwrap();
    v.time = v.duration() - 0.01;
    assert!(!v.tick(0.04));
    assert_eq!(v.time, v.duration());
    press(&mut e, KeyCode::Space);
    assert_eq!(e.viewer.as_ref().unwrap().time, 0.);
    press(&mut e, KeyCode::ArrowRight);
    let v = e.viewer.as_ref().unwrap();
    assert_eq!(v.time, 1. / 30.);
    assert!(!v.playing);
    press(&mut e, KeyCode::KeyV);
    assert!(e.viewer.is_none() && !e.doc.dirty());
}

#[test]
fn equipment_keys_only_act_during_captured_play() {
    let mut e = district();
    press(&mut e, KeyCode::F5);
    press(&mut e, KeyCode::Digit1);
    assert_eq!(e.play.as_ref().unwrap().equipped(), Some(Item::Crowbar));
    press(&mut e, KeyCode::F4);
    press(&mut e, KeyCode::Digit2);
    assert_eq!(e.play.as_ref().unwrap().equipped(), Some(Item::Crowbar));
    press(&mut e, KeyCode::F4);
    press(&mut e, KeyCode::Numpad2);
    assert_eq!(e.play.as_ref().unwrap().equipped(), Some(Item::Pistol));
    press(&mut e, KeyCode::Digit0);
    assert_eq!(e.play.as_ref().unwrap().equipped(), None);
    press(&mut e, KeyCode::Digit2);
    press(&mut e, KeyCode::Escape);
    press(&mut e, KeyCode::F5);
    assert_eq!(e.play.as_ref().unwrap().equipped(), None);
    assert!(!e.doc.dirty());
}

#[test]
#[ignore = "requires a graphics adapter"]
fn rendered_viewer_controls_select_scrub_and_return() {
    let mut e = lab();
    e.layout = Layout::new([960., 680.]);
    let render = |e: &mut Editor| crate::cli::capture(e, 960, 680, true).unwrap();
    render(&mut e);
    click(&mut e, 130., 75., false);
    let bar = render(&mut e);
    click(&mut e, 110., 162., false);
    let pistol = render(&mut e);
    assert_ne!(bar, pistol);
    assert_eq!(e.viewer.as_ref().unwrap().entry().file, Item::Pistol.file());
    click(&mut e, 105., 196., false);
    let idle = render(&mut e);
    click(&mut e, 577., 574., false);
    click(&mut e, 265., 618., false);
    e.event(&InputEvent::MouseMoved {
        position: (584., 618.),
        delta: (319., 0.),
    })
    .unwrap();
    release(&mut e, (584., 618.));
    let v = e.viewer.as_ref().unwrap();
    assert!(v.animated() && !v.playing);
    assert!((v.time / v.duration() - 0.5).abs() < 0.005);
    assert_ne!(idle, render(&mut e));
    click(&mut e, 875., 28., false);
    assert!(e.viewer.is_none() && !e.doc.dirty());
}
