use atomic::{
    document::Document,
    model::Model,
    simulation::{Play, PlayerInput},
};
use glam::Vec3;
use std::{fs, path::Path, sync::Arc};

const ARMS: &str = "scenes/models/field_arms.glb";

fn triangle() -> Vec<u8> {
    // One unindexed triangle under a translated parent, with no supplied normals.
    let mut json=serde_json::json!({
        "asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],
        "nodes":[{"translation":[4,0,0],"children":[1]},{"mesh":0,"translation":[0,3,0]}],
        "buffers":[{"byteLength":36}],
        "bufferViews":[{"buffer":0,"byteLength":36}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[2,2,0]}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}]
    }).to_string().into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut glb = b"glTF".to_vec();
    for x in [2, (28 + 36 + json.len()) as u32, json.len() as u32] {
        glb.extend(x.to_le_bytes());
    }
    glb.extend(b"JSON");
    glb.extend(json);
    glb.extend(36_u32.to_le_bytes());
    glb.extend(b"BIN\0");
    for v in [0_f32, 0., 0., 2., 0., 0., 0., 2., 0.] {
        glb.extend(v.to_le_bytes());
    }
    glb
}

#[test]
fn static_nodes_compose_and_missing_normals_are_generated() {
    let asset = Model::parse(&triangle()).unwrap();
    assert_eq!(asset.center, Vec3::new(5., 4., 0.));
    assert_eq!(asset.vertices[2].normal, [0., 0., 1.]);
    assert!(asset.clips.is_empty() && asset.images.is_empty());
    assert_eq!(asset.indices, [0, 1, 2]);
}

#[test]
fn invalid_binary_and_oversized_accessors_fail_before_render() {
    let bytes = triangle();
    for len in [0, 4, 12, 32, bytes.len() - 3] {
        assert!(Model::parse(&bytes[..len]).is_err());
    }
    let mut bad = bytes;
    let loc = bad.windows(9).position(|w| w == b"\"count\":3").unwrap();
    bad[loc + 8] = b'8';
    assert!(Model::parse(&bad).is_err());
}

#[test]
fn blender_weights_and_clip_blends_move_vertices() {
    let model = Model::parse(&Model::read(Path::new(ARMS)).unwrap()).unwrap();
    assert_eq!(model.images[0].dimensions(), (256, 256));
    assert_eq!(model.joint_count, 15);
    assert_eq!(model.clips.len(), 5);
    assert!(model.vertices.iter().any(|v| v.weights[1] > 0.));
    assert!(
        model
            .vertices
            .iter()
            .all(|v| (v.weights.iter().sum::<f32>() - 1.).abs() < 1e-5)
    );
    let idle = model.looped(model.clip("Idle").unwrap(), 0.);
    let walk = model.looped(model.clip("walk").unwrap(), 0.25);
    let a = model.palette(idle, None);
    let b = model.palette(walk, None);
    let start = model.palette(walk, Some((idle, 0.)));
    let middle = model.palette(walk, Some((idle, 0.5)));
    for (i, m) in start.iter().enumerate() {
        assert!(m.abs_diff_eq(a[i], 0.0001));
    }
    assert!(a.iter().zip(&b).any(|(x, y)| !x.abs_diff_eq(*y, 0.02)));
    assert!(middle.iter().zip(&b).any(|(x, y)| !x.abs_diff_eq(*y, 0.01)));
    let end = model.looped(walk.clip, 1.25);
    assert!((end.seconds - walk.seconds).abs() < 0.0001);
}

#[test]
fn game_chooses_actions_and_blends_on_transitions() {
    let doc = Document::load(Path::new("scenes/movement.json")).unwrap();
    let scene = doc.scene();
    let rig = &scene.objects[scene.index("field.arms").unwrap()];
    assert!(
        rig.first_person()
            && rig.collider().is_none()
            && rig.ray([0., 0., 1.], [0., 0., -1.]).is_none()
    );
    let asset = rig.model.as_ref().unwrap().asset.as_ref().unwrap();
    let mut play = Play::below(scene, scene.camera).unwrap();
    let idle = PlayerInput::default();
    let walk = PlayerInput {
        movement: [0., 1.],
        ..idle
    };
    for (input, label) in [
        (idle, "Idle"),
        (walk, "Walk"),
        (
            PlayerInput {
                sprint: true,
                ..walk
            },
            "Sprint",
        ),
        (
            PlayerInput {
                crouch: true,
                ..walk
            },
            "CrouchWalk",
        ),
        (PlayerInput { jump: true, ..walk }, "Jump"),
    ] {
        play.step(1. / 60., input);
        assert_eq!(asset.clips[play.locomotion.current.clip].name, label);
        if label != "Idle" {
            assert!(play.locomotion.fade.is_some());
        }
        for _ in 0..16 {
            play.step(
                1. / 60.,
                PlayerInput {
                    jump: false,
                    ..input
                },
            );
        }
        assert!(play.locomotion.fade.is_none());
    }
    for _ in 0..60 {
        play.step(1. / 60., idle);
    }
    assert_eq!(asset.clips[play.locomotion.current.clip].name, "Idle");
}

#[test]
fn portable_import_undo_reload_and_conflict_protection() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("test.json");
    fs::write(&path, r#"{"version":1,"name":"Studio","objects":[]}"#).unwrap();
    let mut doc = Document::load(&path).unwrap();
    let add = |doc: &mut Document, id: &str, arms| {
        doc.import_glb(Path::new(ARMS), id.into(), [0.; 3], arms, Some("Walk"))
    };
    add(&mut doc, "hands", true).unwrap();
    assert!(add(&mut doc, "extra", true).is_err());
    add(&mut doc, "world", false).unwrap();
    doc.history(false).unwrap();
    assert_eq!(doc.scene().objects.len(), 1);
    doc.history(true).unwrap();
    doc.save().unwrap();
    let loaded = Document::load(&path).unwrap();
    let models: Vec<_> = loaded
        .scene()
        .objects
        .iter()
        .map(|o| o.model.as_ref().unwrap())
        .collect();
    assert!(Arc::ptr_eq(
        models[0].asset.as_ref().unwrap(),
        models[1].asset.as_ref().unwrap()
    ));
    assert_eq!(models[0].file, "models/field_arms.glb");
    let other = temp.path().join("field_arms.glb");
    fs::write(&other, triangle()).unwrap();
    assert!(
        doc.import_glb(&other, "third".into(), [0.; 3], false, None)
            .is_err()
    );
    assert!(!doc.dirty());
    assert_eq!(
        fs::read(temp.path().join(&models[0].file)).unwrap(),
        fs::read(ARMS).unwrap()
    );
    fs::remove_file(temp.path().join(&models[0].file)).unwrap();
    assert!(Document::load(&path).is_err());
}
