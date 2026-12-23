use serde_json::Value;
use std::{path::Path, process::Command};

fn atomic(dir: &Path, args: &[&str], success: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_atomic"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        output.status.success(),
        success,
        "{args:?} {}",
        String::from_utf8_lossy(&output.stderr)
    );
    if success {
        serde_json::from_slice(&output.stdout).unwrap()
    } else {
        assert!(!output.stderr.is_empty());
        Value::Null
    }
}

#[test]
fn cli_round_trip_never_opens_a_window() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let run = |args: &[&str]| atomic(dir, args, true);
    run(&["new", "my.json", "--name", "My scene"]);
    run(&[
        "--scene",
        "my.json",
        "add",
        "gate",
        "--kind",
        "door",
        "--size",
        "1,2,0.12",
        "--position",
        "-1,1,2",
    ]);
    atomic(dir, &["new", "my.json"], false);
    assert_eq!(run(&["validate", "--scene", "my.json"])["objects"], 1);
    let list = run(&["--scene", "my.json", "list", "--group", "Objects"]);
    assert_eq!(list[0]["id"], "gate");
    assert_eq!(list[0]["open"], false);
    run(&[
        "--scene",
        "my.json",
        "set",
        "gate",
        "--open",
        "true",
        "--position",
        "3,2,-1",
        "--rotation",
        "5,45,-30",
    ]);
    let path = dir.join("my.json");
    let saved = std::fs::read(&path).unwrap();
    atomic(
        dir,
        &["--scene", "my.json", "set", "gate", "--size", "-1,1,2"],
        false,
    );
    atomic(
        dir,
        &["--scene", "my.json", "add", "gate", "--position", "0,0,0"],
        false,
    );
    assert_eq!(saved, std::fs::read(&path).unwrap());
    let gate = run(&["--scene", "my.json", "inspect", "gate"]);
    assert_eq!(gate["open"], true);
    assert_eq!(gate["position"][2], -1.);
    assert_eq!(gate["rotation"], serde_json::json!([5., 45., -30.]));
    run(&["--scene", "my.json", "remove", "gate"]);
    assert_eq!(run(&["--scene", "my.json", "validate"])["objects"], 0);
}

#[test]
fn cli_walk_is_isolated() {
    let temp = tempfile::tempdir().unwrap();
    let district = concat!(env!("CARGO_MANIFEST_DIR"), "/scenes/district07.json");
    let result = atomic(
        temp.path(),
        &[
            "--scene",
            district,
            "walk",
            "--feet",
            "0,0,-12",
            "--ticks",
            "110",
            "--interact",
        ],
        true,
    );
    assert!(result["feet"][2].as_f64().unwrap() < -17.);
    let result = atomic(
        temp.path(),
        &[
            "--scene", district, "walk", "--feet", "0,0,-12", "--ticks", "110",
        ],
        true,
    );
    assert!(result["feet"][2].as_f64().unwrap() > -14.);
}
#[test]
fn cli_import_and_named_clip_round_trip() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let arms = concat!(env!("CARGO_MANIFEST_DIR"), "/scenes/models/field_arms.glb");
    let run = |args: &[&str]| atomic(dir, args, true);
    let info = run(&["model", arms]);
    assert_eq!(info["joints"], 15);
    run(&["new", "import.json"]);
    let imported = run(&[
        "--scene",
        "import.json",
        "import",
        arms,
        "--id",
        "sleeves",
        "--clip",
        "Walk",
        "--first-person",
    ]);
    assert_eq!(imported["model"]["first_person"], true);
    let path = dir.join("import.json");
    let before = std::fs::read(&path).unwrap();
    atomic(
        dir,
        &[
            "--scene",
            "import.json",
            "set",
            "sleeves",
            "--clip",
            "unknown",
        ],
        false,
    );
    assert_eq!(before, std::fs::read(&path).unwrap());
    run(&["--scene", "import.json", "set", "sleeves", "--clip", "Idle"]);
    let result = run(&["--scene", "import.json", "inspect", "sleeves"]);
    let clip = result["model"]["clip"].as_u64().unwrap() as usize;
    assert_eq!(info["clips"][clip]["name"], "Idle");
}

#[test]
#[ignore = "requires a graphics adapter"]
fn captures_the_viewer_and_both_items_without_a_window() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let shot = |args: &[&str]| {
        let mut cmd = vec!["capture", "shot.png", "--width", "960", "--height", "680"];
        cmd.extend_from_slice(args);
        let info = atomic(dir, &cmd, true);
        assert_eq!(info["width"], 960);
        image::open(dir.join("shot.png")).unwrap().into_rgb8()
    };
    let bar = shot(&["--play", "--item", "crowbar"]);
    let pistol = shot(&["--play", "--item", "pistol"]);
    assert_eq!(bar.get_pixel(10, 10), pistol.get_pixel(10, 10));
    assert!(
        bar.pixels()
            .zip(pistol.pixels())
            .filter(|(a, b)| a != b)
            .count()
            > 8000
    );
    let viewer = shot(&[
        "--viewer",
        "field_body",
        "--editor",
        "--clip",
        "Walk",
        "--time",
        "0.3",
    ]);
    assert_ne!(bar.get_pixel(10, 10), viewer.get_pixel(10, 10));
    atomic(dir, &["capture", "bad.png", "--item", "pistol"], false);
    atomic(
        dir,
        &[
            "capture", "bad.png", "--viewer", "crowbar", "--clip", "Walk",
        ],
        false,
    );
    assert!(!dir.join("bad.png").exists());
}
