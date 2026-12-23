//! Command-line arguments.

use crate::{
    bench, capture,
    scenario::{Focus, Scenario},
};
use salient_sim::map::Setting;
use std::{ffi::OsString, path::PathBuf};

pub const USAGE: &str = "\
Usage: salient                       play
       salient --capture <png> [view options]
       salient --capture <png> --screen NAME [view and screen options]
       salient --bench [view options]

View options:
  --seed N                 map seed (1944)
  --setting NAME           taiga, desert or tundra
  --size NAME              small, medium or large, or WxH cells
  --nations N              up to 60
  --zoom Z                 far, mid, near, or 0 (near) to 1 (whole map)
  --focus F                x,y in cells, or player, front, waste, strike,
                           mirv, city, coast, mountain
  --time SECONDS           demo clock (6)
  --out WxH                output pixels (1360x800)
  --samples N              MSAA, 1 or 4
  --scale F                world render scale, 0.25 to 1
  --adapter A              integrated, discrete or part of a name
  --no-ui                  leave out the interface overlay
  --frames N               a contact sheet of N moments, --step seconds apart
  --step SECONDS           time between them (0.15)
  --zoom-to Z              move the zoom to Z over the sheet

Screen options (--time is then seconds of match played, up to 3600):
  --screen NAME            start, loading, ground, match, report or replay
  --show A,B,...           rich, attacked, spent, offer, build, menu, mirv,
                           betray, defeat, finish, aim, inbound, incoming, army,
                           battle, melee, drag, point, bound, pocket, seizing, ownpocket, seized, post, blast, skirmish, refused, warask, pressed, flak, tower, invade, invade3, landing, salvo, split, silos, silosite, onset, splitting
  --select WHAT            own, nation, building, ground, boat, unit, tank, group, ship, firing, flak, silo, outpost or cluster
  --pointer x,y            the mouse, in interface units
  --dpi F                  display scale factor (1)";

pub enum Command {
    Help,
    Capture(PathBuf, Scenario),
    Bench(Scenario),
}

fn pair(value: &str, separator: char) -> Option<[f32; 2]> {
    let (a, b) = value.split_once(separator)?;
    Some([a.parse().ok()?, b.parse().ok()?])
}

pub fn parse(args: &[OsString]) -> Result<Command, String> {
    let mut scenario = Scenario::default();
    let (mut path, mut bench, mut nations) = (None, false, None);
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let flag = flag.to_str().ok_or(USAGE)?;
        match flag {
            "--help" | "-h" => return Ok(Command::Help),
            "--bench" => bench = true,
            "--no-ui" => scenario.ui = false,
            "--capture" => path = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            _ => {
                let value = args
                    .next()
                    .and_then(|v| v.to_str())
                    .ok_or_else(|| format!("{flag} needs a value\n{USAGE}"))?;
                let bad = || format!("bad value {value:?} for {flag}\n{USAGE}");
                match flag {
                    "--seed" => scenario.seed = value.parse().map_err(|_| bad())?,
                    "--setting" => {
                        scenario.setting = match value {
                            "taiga" => Setting::Taiga,
                            "desert" => Setting::Desert,
                            "tundra" => Setting::Tundra,
                            _ => return Err(bad()),
                        }
                    }
                    "--size" => {
                        let (size, count) = match value {
                            "small" => ([640, 400], 12),
                            "medium" => ([960, 600], 22),
                            "large" => ([1280, 800], 32),
                            _ => {
                                let [w, h] = pair(value, 'x').ok_or_else(bad)?;
                                if !(64. ..=4096.).contains(&w) || !(64. ..=4096.).contains(&h) {
                                    return Err(bad());
                                }
                                ([w as u32, h as u32], 32)
                            }
                        };
                        scenario.map = size;
                        scenario.nations = count;
                    }
                    "--nations" => nations = Some(value.parse().map_err(|_| bad())?),
                    "--zoom" => {
                        scenario.zoom = match value {
                            "far" => 1.,
                            "mid" => 0.5,
                            "near" => 0.12,
                            _ => value.parse().map_err(|_| bad())?,
                        }
                    }
                    "--focus" => {
                        scenario.focus = pair(value, ',')
                            .map_or_else(|| Focus::Named(value.to_string()), Focus::Cell)
                    }
                    "--frames" => {
                        scenario.frames = value.parse().map_err(|_| bad())?;
                        if !(1..=64).contains(&scenario.frames) {
                            return Err(bad());
                        }
                    }
                    "--step" => scenario.step = value.parse().map_err(|_| bad())?,
                    "--zoom-to" => {
                        scenario.zoom_to = Some(match value {
                            "far" => 1.,
                            "mid" => 0.5,
                            "near" => 0.12,
                            _ => value.parse().map_err(|_| bad())?,
                        });
                    }
                    "--time" => {
                        scenario.time = value.parse().map_err(|_| bad())?;
                        if !(0. ..=3600.).contains(&scenario.time) {
                            return Err(bad());
                        }
                    }
                    "--out" => {
                        let [w, h] = pair(value, 'x').ok_or_else(bad)?;
                        if !(16. ..=8192.).contains(&w) || !(16. ..=8192.).contains(&h) {
                            return Err(bad());
                        }
                        scenario.out = [w as u32, h as u32];
                    }
                    "--samples" => {
                        scenario.samples = match value {
                            "1" => 1,
                            "4" => 4,
                            _ => return Err(bad()),
                        }
                    }
                    "--scale" => {
                        scenario.scale = value.parse().map_err(|_| bad())?;
                        if !(0.25..=1.).contains(&scenario.scale) {
                            return Err(bad());
                        }
                    }
                    "--adapter" => scenario.adapter = Some(value.to_string()),
                    "--screen" => {
                        const SCREENS: [&str; 6] =
                            ["start", "loading", "ground", "match", "report", "replay"];
                        if !SCREENS.contains(&value) {
                            return Err(bad());
                        }
                        scenario.screen = Some(value.to_string());
                    }
                    "--show" => scenario.show = value.split(',').map(str::to_string).collect(),
                    "--select" => scenario.select = Some(value.to_string()),
                    "--pointer" => scenario.pointer = Some(pair(value, ',').ok_or_else(bad)?),
                    "--dpi" => {
                        scenario.dpi = value.parse().map_err(|_| bad())?;
                        if !(0.5..=4.).contains(&scenario.dpi) {
                            return Err(bad());
                        }
                    }
                    _ => return Err(format!("unknown option {flag}\n{USAGE}")),
                }
            }
        }
    }
    if let Some(n) = nations {
        scenario.nations = usize::min(n, 60);
    }
    Ok(match path {
        Some(path) => Command::Capture(path, scenario),
        None if bench => Command::Bench(scenario),
        None => return Err(USAGE.to_string()),
    })
}

pub fn run(args: &[OsString]) -> Result<(), String> {
    if args.is_empty() {
        return crate::app::run();
    }
    match parse(args)? {
        Command::Help => {
            println!("{USAGE}");
            Ok(())
        }
        Command::Capture(path, scenario) => capture::run(&path, &scenario),
        Command::Bench(scenario) => bench::run(&scenario),
    }
}
