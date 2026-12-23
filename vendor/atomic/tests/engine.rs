use atomic::{
    document::{Document, encode},
    scene::{Scene, Vec3},
    simulation::{Play, PlayerInput},
};
use std::path::Path;

fn district() -> Scene {
    Document::load(Path::new("scenes/district07.json"))
        .unwrap()
        .scene()
        .clone()
}

#[test]
fn edit_history_and_conflicting_save() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("district.json");
    std::fs::copy("scenes/district07.json", &path).unwrap();
    let mut doc = Document::load(&path).unwrap();
    let mut stale = Document::load(&path).unwrap();
    let old = doc.scene().objects[0].clone();
    assert!(doc.insert(old.clone()).is_err());
    assert!(doc.edit(0, |o| o.size[1] = 0.).is_err());
    doc.edit(0, |o| o.open = true).unwrap();
    assert!(doc.dirty());
    doc.history(false).unwrap();
    assert!(!doc.dirty());
    doc.history(true).unwrap();
    doc.save().unwrap();
    stale.remove(0).unwrap();
    assert!(stale.save().is_err());
    assert!(stale.dirty());
    let saved = Document::load(&path).unwrap();
    assert!(saved.scene().objects[0].open);
    doc.remove(0).unwrap();
    doc.history(false).unwrap();
    assert!(!doc.dirty());
    doc.edit(0, |o| o.size[1] = 1.9).unwrap();
    assert!(doc.history(true).is_err());
}

#[test]
fn round_trip_and_invalid_scene() {
    let mut scene = district();
    let data = encode(&scene).unwrap();
    assert_eq!(
        encode(&serde_json::from_slice(&data).unwrap()).unwrap(),
        data
    );
    scene.objects[1].id = scene.objects[0].id.clone();
    assert!(scene.validate().is_err());
    scene.version = 2;
    assert!(scene.validate().is_err());
}

#[test]
fn center_ray_and_spawn_clearance() {
    let scene = district();
    let c = scene.camera;
    let v = c.ray([0.5, 0.5], 1.2);
    assert_eq!(v, c.basis().1);
    let p = Play::below(&scene, c).unwrap();
    assert!(p.player.feet[1].abs() < 0.001);
    assert!(Play::at(&scene, [0., 0., -14.], 0.).is_err());
    assert!(Play::at(&scene, [4., 20., 5.], 0.).is_err());
    assert!(Play::at(&scene, [0., 9., -17.], 0.).is_ok());
}

fn walk(p: &mut Play, x: f32, z: f32) {
    let distance = x.hypot(z);
    // Include acceleration and braking on each leg so the test turns at the landing.
    let seconds = distance / 3.1 + 0.5 * 3.1 * (1. / 26. - 1. / 34.);
    let count = (seconds * 60.).ceil() as usize;
    for _ in 0..count {
        p.step(
            seconds / count as f32,
            PlayerInput {
                movement: [x / distance, -z / distance],
                ..Default::default()
            },
        );
    }
    p.step(0.1, PlayerInput::default());
}
fn assert_near(p: &Play, expected: Vec3) {
    let pos = p.player.feet;
    assert!(
        (0..3).all(|i| (pos[i] - expected[i]).abs() < 0.15),
        "{pos:?} expected {expected:?}"
    );
}

#[test]
fn from_courtyard_through_door_to_every_landing_and_back() {
    let scene = district();
    let mut p = Play::at(&scene, [0., 0., -12.], 0.).unwrap();
    walk(&mut p, 0., -3.);
    assert_near(&p, [0., 0., -13.67]);
    p.interact().unwrap();
    assert!(!scene.objects[0].open);
    for _ in 0..18 {
        p.step(1. / 60., PlayerInput::default());
    }
    assert!(p.scene.objects[0].open);
    walk(&mut p, 0., -6.3);
    assert_near(&p, [0., 0., -20.]);
    for floor in 1..=4 {
        let y = floor as f32 * 3.;
        walk(&mut p, -1.1, 0.);
        walk(&mut p, 0., -5.);
        assert_near(&p, [-1.1, y - 1.5, -25.]);
        walk(&mut p, 2.2, 0.);
        walk(&mut p, 0., 5.);
        assert_near(&p, [1.1, y, -20.]);
        walk(&mut p, -1.1, 0.);
    }
    for floor in (0..4).rev() {
        walk(&mut p, 1.1, 0.);
        walk(&mut p, 0., -5.);
        walk(&mut p, -2.2, 0.);
        walk(&mut p, 0., 5.);
        assert_near(&p, [-1.1, floor as f32 * 3., -20.]);
        walk(&mut p, 1.1, 0.);
    }
}

#[test]
fn apartment_door_is_solid_and_a_wall_allows_sliding() {
    let scene = district();
    let mut p = Play::at(&scene, [5., 3.005, -20.], 0.).unwrap();
    walk(&mut p, 0., -2.);
    assert_near(&p, [5., 3., -20.69]);
    p.interact().unwrap();
    for _ in 0..18 {
        p.step(1. / 60., PlayerInput::default());
    }
    assert_eq!(p.revision, 1);
    walk(&mut p, 0., -3.);
    assert_near(&p, [5., 3., -23.69]);
    for _ in 0..90 {
        p.step(
            1. / 60.,
            PlayerInput {
                movement: [1., 1.],
                sprint: true,
                ..Default::default()
            },
        );
    }
    assert_near(&p, [7.66, 3., -25.63]);
}
