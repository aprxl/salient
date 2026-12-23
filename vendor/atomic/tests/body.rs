use atomic::{
    document::Document,
    model::Pose,
    simulation::{Play, PlayerInput},
};
use glam::{Mat4, Vec3};
use std::path::Path;

fn lab(feet: [f32; 3]) -> Play {
    let doc = Document::load(Path::new("scenes/movement.json")).unwrap();
    Play::at(doc.scene(), feet, 0.).unwrap()
}
fn advance(play: &mut Play, ticks: usize) {
    for _ in 0..ticks {
        play.step(1. / 60., PlayerInput::default());
    }
}

#[test]
fn body_shares_one_skin_and_uses_real_world_depth() {
    let p = lab([0., 0., 12.]);
    let rig = p.scene.objects.iter().find(|o| o.first_person()).unwrap();
    let link = rig.model.as_ref().unwrap();
    assert!(link.is_body());
    let model = link.asset.as_ref().unwrap();
    assert_eq!(model.joint_count, 45);
    assert!(model.batches.iter().any(|b| b.hide_from_owner));
    assert!(model.batches.iter().any(|b| !b.hide_from_owner));
    assert!(model.size.y > 1.75 && model.size.y < 1.85);
    for name in [
        "Idle",
        "Crouch",
        "CrouchWalk",
        "Walk",
        "Sprint",
        "Jump",
        "Punch",
        "Reach",
    ] {
        assert!(model.clip(name).is_some());
    }
}

#[test]
fn punch_overlays_locomotion_once_and_leaves_feet_alone() {
    let mut p = lab([0., 0., 12.]);
    let mut control = lab([0., 0., 12.]);
    let input = PlayerInput {
        movement: [0., 1.],
        ..Default::default()
    };
    assert!(p.punch());
    assert!(!p.punch());
    for _ in 0..14 {
        p.step(1. / 60., input);
        control.step(1. / 60., input);
    }
    let body = p.body_pose(Mat4::IDENTITY);
    let asset = p
        .scene
        .objects
        .iter()
        .find(|o| o.first_person())
        .unwrap()
        .model
        .as_ref()
        .unwrap()
        .asset
        .as_ref()
        .unwrap();
    assert_eq!(asset.clips[body.gesture.unwrap().sample.clip].name, "Punch");
    assert_eq!(asset.clips[p.locomotion.current.clip].name, "Walk");
    assert_eq!(p.player.feet, control.player.feet);
    let base = asset.palette(p.locomotion.current, p.locomotion.fade);
    let mut scratch = Pose::default();
    let pose = asset.evaluate_body(p.locomotion.current, p.locomotion.fade, body, &mut scratch);
    let changed = base
        .iter()
        .zip(pose)
        .filter(|(a, b)| !a.abs_diff_eq(**b, 0.0001))
        .count();
    assert!((10..=17).contains(&changed), "{changed} joints changed");
    advance(&mut p, 18);
    assert!(p.body_pose(Mat4::IDENTITY).gesture.is_none());
    assert!(p.punch());
    p.reset();
    assert!(p.body_pose(Mat4::IDENTITY).gesture.is_none());
}

#[test]
fn reach_commits_once_at_contact_and_cancels_when_turning_away() {
    let mut p = lab([5.3, 0., -13.45]);
    let index = p.door().unwrap();
    p.interact().unwrap();
    advance(&mut p, 15);
    assert!(!p.scene.objects[index].open);
    assert!(
        p.body_pose(Mat4::IDENTITY)
            .gesture
            .unwrap()
            .contact
            .is_some()
    );
    assert!(!p.punch());
    advance(&mut p, 3);
    assert!(p.scene.objects[index].open);
    advance(&mut p, 30);
    assert_eq!(p.revision, 1);
    let mut p = lab([5.3, 0., -13.45]);
    p.interact().unwrap();
    p.step(
        1. / 60.,
        PlayerInput {
            look: [1.6, 0.],
            ..Default::default()
        },
    );
    advance(&mut p, 42);
    assert_eq!(p.revision, 0);
}

#[test]
fn district_gets_a_runtime_only_body() {
    let doc = Document::load(Path::new("scenes/district07.json")).unwrap();
    let p = Play::below(doc.scene(), doc.scene().camera).unwrap();
    assert!(
        p.scene
            .objects
            .iter()
            .any(|o| o.model.as_ref().is_some_and(|m| m.is_body()))
    );
    assert!(!doc.scene().objects.iter().any(|o| o.first_person()));
    assert!(!doc.dirty());
}

#[test]
fn normal_movement_keeps_the_level_view_clear() {
    let mut p = lab([0., 0., 12.]);
    let rig = p
        .scene
        .objects
        .iter()
        .find(|o| o.first_person())
        .unwrap()
        .clone();
    let model = rig.model.as_ref().unwrap().asset.clone().unwrap();
    let mut scratch = Pose::default();
    let visible_ids: std::collections::BTreeSet<_> = model
        .batches
        .iter()
        .filter(|b| !b.hide_from_owner)
        .flat_map(|b| {
            model.indices[b.indices.start as usize..b.indices.end as usize]
                .iter()
                .copied()
        })
        .collect();
    let mut offenders = vec![];
    for frame in 0..192 {
        let moving = (6..94).contains(&frame) || (111..151).contains(&frame);
        p.step(
            1. / 60.,
            PlayerInput {
                movement: [0., f32::from(moving)],
                sprint: (30..61).contains(&frame),
                jump: frame == 54,
                crouch: (85..143).contains(&frame),
                lean: if frame > 157 { 1. } else { 0. },
                ..Default::default()
            },
        );
        let placement = Mat4::from_translation(p.player.feet.into());
        let bones = model.evaluate_body(
            p.locomotion.current,
            p.locomotion.fade,
            p.body_pose(placement),
            &mut scratch,
        );
        let camera = p.player.camera();
        let mut count = 0;
        for &idx in &visible_ids {
            let v = model.vertices[idx as usize];
            let mut point = Vec3::ZERO;
            for k in 0..4 {
                if v.weights[k] > 0. {
                    point += bones[v.joints[k] as usize].transform_point3(v.position.into())
                        * v.weights[k];
                }
            }
            if let Some([x, y]) = camera.project(
                placement.transform_point3(point).into(),
                [0., 0., 1920., 1080.],
            ) && (0.0..1920.).contains(&x)
                && (0.0..1080.).contains(&y)
            {
                count += 1;
            }
        }
        if count > 0 {
            offenders.push((frame, count));
        }
    }
    assert!(
        offenders.is_empty(),
        "body entered the level view in frames {offenders:?}"
    );
}

#[test]
fn items_share_the_wrist_and_only_one_is_raised_at_a_time() {
    use atomic::equipment::Item;
    let mut play = lab([0., 0., 12.]);
    let objects = play.scene.objects.clone();
    let rig = objects.iter().find(|o| o.first_person()).unwrap();
    let model = rig.model.as_ref().unwrap().asset.as_ref().unwrap();
    let mut pose = Pose::default();
    let carry = |play: &Play| play.body_pose(Mat4::IDENTITY).carry;
    for item in Item::ALL {
        let asset = item.asset().unwrap();
        assert_eq!(asset.images.len(), 1);
        assert!(asset.clips.is_empty() && asset.joint_count == 0);
        play.equip(Some(item)).unwrap();
        assert!(!play.punch());
        advance(&mut play, 5);
        let partial = carry(&play).unwrap();
        assert!((0.01..0.99).contains(&partial.weight));
        assert_eq!(partial.item, Item::Crowbar);
        advance(&mut play, 24);
        assert_eq!(carry(&play).unwrap().item, item);
        assert_eq!(carry(&play).unwrap().weight, 1.);
        let hand = |play: &Play, scratch: &mut Pose| {
            model.evaluate_body(
                play.locomotion.current,
                play.locomotion.fade,
                play.body_pose(Mat4::IDENTITY),
                scratch,
            );
            model.right_hand(scratch).unwrap() * item.grip()
        };
        let level = hand(&play, &mut pose);
        play.step(
            1. / 60.,
            PlayerInput {
                look: [0., 0.4],
                ..Default::default()
            },
        );
        let raised = hand(&play, &mut pose);
        assert!(raised.is_finite() && raised.w_axis.y > level.w_axis.y + 0.1);
        play.player.pitch = 0.;
    }
    play.equip(None).unwrap();
    assert!(!play.punch());
    advance(&mut play, 12);
    assert!(carry(&play).is_none());
    assert!(play.punch());
    assert_eq!(play.scene.objects, objects);
}

#[test]
fn a_door_reach_lowers_then_restores_the_selected_item() {
    use atomic::equipment::Item;
    let mut p = lab([5.3, 0., -13.45]);
    let index = p.door().unwrap();
    p.equip(Some(Item::Crowbar)).unwrap();
    advance(&mut p, 16);
    p.interact().unwrap();
    advance(&mut p, 14);
    let pose = p.body_pose(Mat4::IDENTITY);
    assert!(pose.carry.is_none() && pose.gesture.is_some());
    assert!(!p.scene.objects[index].open);
    p.equip(Some(Item::Pistol)).unwrap();
    advance(&mut p, 58);
    assert_eq!(p.revision, 1);
    assert!(p.scene.objects[index].open);
    let pose = p.body_pose(Mat4::IDENTITY);
    assert_eq!(pose.carry.unwrap().item, Item::Pistol);
    assert!(pose.gesture.is_none());
    p.reset();
    assert!(p.equipped().is_none());
}
