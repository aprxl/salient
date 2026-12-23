use atomic::{
    document::Document,
    scene::Vec3,
    simulation::{Play, PlayerInput},
};
use std::path::Path;

fn spawn(at: Vec3) -> Play {
    let doc = Document::load(Path::new("scenes/movement.json")).unwrap();
    Play::at(doc.scene(), at, 0.).unwrap()
}
fn forward() -> PlayerInput {
    PlayerInput {
        movement: [0., 1.],
        ..Default::default()
    }
}
fn frames(play: &mut Play, count: usize, input: PlayerInput) {
    for _ in 0..count {
        play.step(1. / 60., input);
    }
}

#[test]
fn accelerates_brakes_and_reverses_without_snapping() {
    let mut p = spawn([0., 0., 12.]);
    p.step(1. / 60., forward());
    assert!((0.1..1.).contains(&p.player.speed()));
    frames(&mut p, 8, forward());
    assert!((p.player.speed() - 3.1).abs() < 0.001);
    let z = p.player.feet[2];
    let backward = PlayerInput {
        movement: [0., -1.],
        ..Default::default()
    };
    p.step(1. / 60., backward);
    assert!(p.player.feet[2] < z);
    frames(&mut p, 16, backward);
    assert!(p.player.feet[2] > z);
    frames(&mut p, 10, Default::default());
    assert_eq!(p.player.speed(), 0.);
}

#[test]
fn sprint_takes_half_a_second_from_rest_or_a_walk() {
    for hz in [30, 60, 120, 144] {
        for buildup in [0, 20] {
            let mut p = spawn([0., 0., 12.]);
            frames(&mut p, buildup, forward());
            let input = PlayerInput {
                sprint: true,
                ..forward()
            };
            for _ in 0..hz / 2 - 1 {
                p.step(1. / hz as f32, input);
            }
            assert!(p.player.speed() < 5.39);
            p.step(1. / hz as f32, input);
            assert!((p.player.speed() - 5.4).abs() < 0.0001);
        }
    }
}

#[test]
fn sprint_jump_coasts_until_landing_after_releasing_keys() {
    let sprint = PlayerInput {
        sprint: true,
        ..forward()
    };
    for hz in [30, 60, 120, 144] {
        let dt = 1. / hz as f32;
        for held in [PlayerInput::default(), forward(), sprint] {
            let mut p = spawn([0., 0., 12.]);
            frames(&mut p, 40, sprint);
            let speed = p.player.speed();
            let start = p.player.feet[2];
            for tick in 0..hz {
                p.step(
                    dt,
                    PlayerInput {
                        jump: tick == 0,
                        ..held
                    },
                );
                if p.player.grounded() {
                    assert!(tick > hz / 3);
                    break;
                }
                assert!((p.player.speed() - speed).abs() < 0.0001);
                let expected = speed * dt * (tick + 1) as f32;
                assert!((start - p.player.feet[2] - expected).abs() < 0.001);
            }
            assert!(p.player.grounded());
            frames(&mut p, 12, PlayerInput::default());
            assert_eq!(p.player.speed(), 0.);
        }
    }
}

#[test]
fn steering_an_airborne_sprint_preserves_horizontal_speed() {
    let mut p = spawn([0., 0., 12.]);
    frames(
        &mut p,
        40,
        PlayerInput {
            sprint: true,
            ..forward()
        },
    );
    let start = p.player.feet;
    for tick in 0..16 {
        p.step(
            1. / 60.,
            PlayerInput {
                jump: tick == 0,
                movement: [1., 0.],
                ..Default::default()
            },
        );
        assert!((p.player.speed() - 5.4).abs() < 0.0001);
    }
    assert!(p.player.feet[0] > start[0] && p.player.feet[2] < start[2]);
}

#[test]
fn jump_height_double_jump_and_landing_are_consistent() {
    for hz in [30, 60, 120, 144] {
        let mut p = spawn([0., 0., 8.]);
        let mut peak = 0.0_f32;
        for i in 0..hz {
            p.step(
                1. / hz as f32,
                PlayerInput {
                    jump: i == 0 || i == hz / 5,
                    ..Default::default()
                },
            );
            peak = peak.max(p.player.feet[1]);
        }
        assert!((peak - 0.75).abs() < 0.004, "{peak}");
        assert!(p.player.grounded());
        assert_eq!(p.player.feet[1], 0.);
    }
}

#[test]
fn jump_from_rest_lands_on_sofa_but_walking_does_not() {
    let mut p = spawn([-3.85, 0., 5.85]);
    frames(&mut p, 30, forward());
    assert!(p.player.feet[2] > 5.61);
    p.reset();
    p.step(
        1. / 60.,
        PlayerInput {
            jump: true,
            ..forward()
        },
    );
    frames(&mut p, 32, forward());
    assert!(
        (p.player.feet[1] - 0.46).abs() < 0.001,
        "{:?}",
        p.player.feet
    );
    assert!(p.player.grounded());
}

#[test]
fn crouch_animates_and_ceiling_prevents_standing_or_jumping_through() {
    let mut p = spawn([3.9, 0., 7.]);
    let crouch = PlayerInput {
        crouch: true,
        sprint: true,
        ..forward()
    };
    frames(&mut p, 6, crouch);
    assert!((1.54..1.56).contains(&p.player.height()));
    frames(&mut p, 6, crouch);
    assert!(p.player.height() > 1.18);
    frames(&mut p, 3, crouch);
    assert!((p.player.height() - 1.13).abs() < 0.001);
    frames(&mut p, 61, crouch);
    assert!(!p.player.sprinting());
    assert!(p.player.feet[2] < 5.5);
    for i in 0..35 {
        p.step(
            1. / 60.,
            PlayerInput {
                jump: i == 2,
                ..Default::default()
            },
        );
        assert!(p.player.feet[1] + p.player.height() <= 1.281);
        assert!(p.player.crouching());
    }
    frames(&mut p, 120, forward());
    assert!(p.player.feet[2] < 3.2);
    assert!(!p.player.crouching());
}

#[test]
fn lean_both_sides_is_eased_and_excludes_sprint() {
    for side in [-1., 1.] {
        let mut p = spawn([0., 0., 10.]);
        let running = PlayerInput {
            sprint: true,
            ..forward()
        };
        frames(&mut p, 40, running);
        let leaning = PlayerInput {
            lean: side,
            ..running
        };
        frames(&mut p, 4, leaning);
        assert!(!p.player.sprinting());
        assert!(p.player.speed() <= 3.101);
        assert!((1.0..9.).contains(&(p.player.camera().roll.to_degrees() * side)));
        frames(&mut p, 15, leaning);
        let c = p.player.camera();
        assert!((c.roll.to_degrees() - 10. * side).abs() < 0.001);
        assert!((c.position[0] * side - 0.15).abs() < 0.004);
        assert!(c.basis().0[1] * side < 0.);
        frames(&mut p, 20, running);
        assert!(p.player.sprinting());
        assert_eq!(p.player.camera().roll, 0.);
        frames(
            &mut p,
            2,
            PlayerInput {
                crouch: true,
                ..running
            },
        );
        assert!(!p.player.sprinting());
    }
}

#[test]
fn lean_eye_stays_inside_wall() {
    let mut p = spawn([13.58, 0., 10.]);
    p.player
        .settings
        .set(atomic::controller::Setting::LeanReach, 0.5)
        .unwrap();
    frames(
        &mut p,
        20,
        PlayerInput {
            lean: 1.,
            ..Default::default()
        },
    );
    assert!(p.player.camera().position[0] < 13.82);
}

#[test]
fn tiny_bob_tracks_speed_and_stops_in_air_and_at_rest() {
    let mut peaks = vec![];
    for input in [
        PlayerInput {
            crouch: true,
            ..forward()
        },
        forward(),
        PlayerInput {
            sprint: true,
            ..forward()
        },
    ] {
        let mut p = spawn([0., 0., 12.]);
        frames(&mut p, 40, input);
        let mut peak = 0.0_f32;
        for _ in 0..60 {
            p.step(1. / 60., input);
            peak = peak.max((p.player.camera().position[1] - p.player.height() + 0.16).abs());
        }
        peaks.push(peak);
        p.step(
            1. / 60.,
            PlayerInput {
                jump: true,
                ..input
            },
        );
        frames(&mut p, 12, input);
        assert!(!p.player.grounded());
        assert!(
            (p.player.camera().position[1] - p.player.feet[1] - p.player.height() + 0.16).abs()
                < 0.0001
        );
        frames(&mut p, 60, PlayerInput::default());
        let c = p.player.camera();
        frames(&mut p, 15, PlayerInput::default());
        assert_eq!(p.player.camera(), c);
    }
    assert!(
        (0.0018..0.002).contains(&peaks[0])
            && (0.0076..0.0079).contains(&peaks[1])
            && (0.0128..0.0131).contains(&peaks[2]),
        "{peaks:?}"
    );
}

#[test]
fn rotated_ramps_match_picking_and_support_the_player() {
    for (x, height) in [(-8.3, 1.462), (8.3, 0.868)] {
        let mut p = spawn([x, 0., -7.]);
        let hit = p.scene.cast([x, 5., -10.9], [0., -1., 0.]).unwrap();
        assert!(hit.normal[1] > 0.9 && hit.normal[2] > 0.);
        frames(&mut p, 132, forward());
        assert!(
            (p.player.feet[1] - height).abs() < 0.01,
            "{:?}",
            p.player.feet
        );
        assert!(p.player.grounded());
        frames(
            &mut p,
            138,
            PlayerInput {
                movement: [0., -1.],
                ..Default::default()
            },
        );
        assert!(p.player.feet[1] < 0.01);
    }
}

#[test]
fn live_speed_acceleration_and_braking_do_not_respawn_the_player() {
    use atomic::controller::Setting::*;
    let mut p = spawn([0., 0., 12.]);
    p.player.settings.set(Acceleration, 5.).unwrap();
    frames(&mut p, 6, forward());
    assert!((p.player.speed() - 0.5).abs() < 0.001);
    p.player.settings.set(Braking, 2.).unwrap();
    frames(&mut p, 6, PlayerInput::default());
    assert!((p.player.speed() - 0.3).abs() < 0.001);
    for (key, value) in [
        (SprintSpeed, 7.),
        (WalkSpeed, 4.),
        (Acceleration, 60.),
        (SprintRamp, 0.25),
    ] {
        p.player.settings.set(key, value).unwrap();
    }
    frames(&mut p, 12, forward());
    assert!((p.player.speed() - 4.).abs() < 0.001);
    let sprint = PlayerInput {
        sprint: true,
        ..forward()
    };
    frames(&mut p, 15, sprint);
    assert!((p.player.speed() - 7.).abs() < 0.001);
    p.player.settings.set(SprintRamp, 0.05).unwrap();
    frames(&mut p, 1, sprint);
    assert!((p.player.speed() - 7.).abs() < 0.001);
    assert!(p.player.feet[2] < 10.);
}

#[test]
fn live_jump_and_air_control_take_effect_on_the_same_play_session() {
    use atomic::controller::Setting::*;
    let mut p = spawn([0., 0., 10.]);
    for (key, value) in [(JumpHeight, 1.), (Gravity, 8.), (AirControl, 0.)] {
        p.player.settings.set(key, value).unwrap();
    }
    p.step(
        1. / 60.,
        PlayerInput {
            jump: true,
            ..Default::default()
        },
    );
    frames(&mut p, 29, forward());
    assert!((p.player.feet[1] - 1.).abs() < 0.001);
    assert_eq!(p.player.speed(), 0.);
    p.player.settings.set(AirControl, 3.).unwrap();
    frames(&mut p, 6, forward());
    assert!((p.player.speed() - 0.3).abs() < 0.001);
    frames(&mut p, 30, PlayerInput::default());
    p.player.settings.set(JumpHeight, 0.).unwrap();
    p.step(
        1. / 60.,
        PlayerInput {
            jump: true,
            ..Default::default()
        },
    );
    assert!(p.player.grounded());
}

#[test]
fn live_stance_and_camera_values_drive_the_eye() {
    use atomic::controller::Setting::*;
    let mut p = spawn([0., 0., 10.]);
    for (key, value) in [
        (CrouchTime, 0.5),
        (LeanTime, 0.5),
        (LeanAngle, 20.),
        (LeanReach, 0.4),
        (CrouchSpeed, 2.),
        (BobStrength, 0.),
    ] {
        p.player.settings.set(key, value).unwrap();
    }
    let input = PlayerInput {
        crouch: true,
        lean: 1.,
        ..forward()
    };
    frames(&mut p, 15, input);
    let eye = p.player.camera();
    assert!((eye.roll.to_degrees() - 10.).abs() < 0.01);
    assert!((eye.position[0] - 0.2).abs() < 0.001);
    assert!((p.player.height() - 1.455).abs() < 0.001);
    frames(&mut p, 20, input);
    assert!((p.player.speed() - 2.).abs() < 0.001);
    assert!((p.player.camera().position[0] - 0.4).abs() < 0.001);
    p.reset();
    p.player.settings.set(BobStrength, 160.).unwrap();
    let mut slower = spawn([0., 0., 10.]);
    slower.player.settings.set(BobStrength, 160.).unwrap();
    slower.player.settings.set(BobCadence, 50.).unwrap();
    frames(&mut p, 12, forward());
    frames(&mut slower, 12, forward());
    assert_eq!(p.player.feet, slower.player.feet);
    assert!((p.player.camera().position[0] - slower.player.camera().position[0]).abs() > 0.0005);
}
