//! Headless AI matches, to judge how well and how differently they play.
//!
//! `cargo run --release -p salient-sim --example ai_match -- [options]`
//!
//! - `--seeds N` matches (default 6), from `--first S` (default 1)
//! - `--size small|medium|large|mixed` (default mixed)
//! - `--difficulty easy|normal|hard|brutal|mixed` (default normal); mixed deals all
//!   four out within each match
//! - `--minutes M` to give up after (default 60)
//! - `--human lazy|competent` puts a scripted player in as nation 1
//! - `--log N` prints the story of one match from nation N's point of view
//! - `--images DIR` writes owner maps at `--at 5,10,20` minutes and at the end
//! - `--threads T`
//! - `--homeland H` overrides how hard a homeland is to take

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use salient_sim::ai::{Difficulty, Director, Personality};
use salient_sim::balance::TICKS_PER_SECOND;
use salient_sim::map::{Map, MapConfig, Setting};
use salient_sim::{BuildingKind as K, Command, Event, MatchConfig, NationId, Target, World, check};
use salient_sim::{StrikeKind, UnitKind, Verdict};

const SECOND: u64 = TICKS_PER_SECOND as u64;
const MARKS: [u64; 4] = [6, 10, 20, 30];
const SIZES: [(&str, u32, u32, usize); 3] = [
    ("small", 640, 400, 12),
    ("medium", 960, 600, 22),
    ("large", 1280, 800, 32),
];

#[derive(Clone, Copy, PartialEq)]
enum Script {
    Lazy,
    Competent,
    /// An ordinary AI in the human's seat, treated by the others as the
    /// human: tells a weak script from an unfair game.
    Proxy,
    /// The same with the sharpest AI's head: a strong player.
    Expert,
}

#[derive(Clone)]
struct Options {
    seeds: u64,
    first: u64,
    size: String,
    difficulty: String,
    minutes: u64,
    threads: usize,
    human: Option<Script>,
    log: Option<NationId>,
    images: Option<PathBuf>,
    at: Vec<u64>,
    homeland: f32,
}

fn options() -> Options {
    let mut o = Options {
        seeds: 6,
        first: 1,
        size: "mixed".into(),
        difficulty: "normal".into(),
        minutes: 60,
        threads: std::thread::available_parallelism()
            .map_or(4, |n| n.get().saturating_sub(2).max(1)),
        human: None,
        log: None,
        images: None,
        at: vec![5, 10, 20],
        homeland: MatchConfig::default().homeland_hold,
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args.next().unwrap_or_default();
        let number = || value.parse::<u64>().expect("a number");
        match flag.as_str() {
            "--seeds" => o.seeds = number(),
            "--first" => o.first = number(),
            "--size" => o.size = value.clone(),
            "--difficulty" => o.difficulty = value.clone(),
            "--minutes" => o.minutes = number(),
            "--threads" => o.threads = number() as usize,
            "--log" => o.log = Some(number() as NationId),
            "--homeland" => o.homeland = value.parse().expect("a number"),
            "--images" => o.images = Some(value.clone().into()),
            "--at" => o.at = value.split(',').filter_map(|m| m.parse().ok()).collect(),
            "--human" => {
                o.human = Some(match value.as_str() {
                    "lazy" => Script::Lazy,
                    "competent" => Script::Competent,
                    "proxy" => Script::Proxy,
                    "expert" => Script::Expert,
                    other => panic!("unknown script {other}"),
                });
            }
            other => panic!("unknown option {other}"),
        }
    }
    o
}

#[derive(Default, Clone, Copy)]
struct Deeds {
    /// Cells taken from a nation, and those of them within a tank's radius of
    /// the taker's own tank.
    conquered: u64,
    by_tanks: u64,
    /// The same counting only takers that had a tank at all.
    tanked_conquest: u64,
    tanks_lost: u32,
    warships_lost: u32,
    boats_sunk: u32,
    traders_sunk: u32,
    landings: u32,
    /// Landings with one of the lander's warships near.
    escorted: u32,
}

#[derive(Default)]
struct Report {
    /// Nations down to half their peak land by minute 15, and those of them
    /// back to 80% of it later.
    halved: u32,
    came_back: u32,
    /// Missiles bound for the human's seat and the minutes it lived, then the
    /// same summed over everyone else.
    at_human: (u32, f64),
    at_others: (u32, f64),
    title: String,
    seconds: u64,
    decided: bool,
    nations: usize,
    living: [usize; 4],
    winner: Option<Personality>,
    winner_difficulty: &'static str,
    winner_share: f32,
    lead_changes: u32,
    wars: u32,
    eliminations_in_war: u32,
    settled: u32,
    cancelled: u32,
    ended: u32,
    fruitless: u32,
    alliances: u32,
    betrayals: u32,
    built: [u32; K::ALL.len()],
    cap_samples: u32,
    idle_samples: u32,
    samples: u32,
    boats: u32,
    islands: usize,
    islands_taken: usize,
    refused: u32,
    commands: u32,
    /// Orders in each whole minute each living AI nation saw out.
    minutes_of_orders: Vec<u32>,
    /// Ticks from an invasion's start to the invaded nation's first order
    /// that answers it.
    answers: Vec<u32>,
    seizures: u32,
    /// Cells seized from the script, out of the most it ever held.
    seized_from_script: u32,
    script_peak: u32,
    /// A digest of every order and when it was given.
    hash: u64,
    think_total: Duration,
    think_worst: Duration,
    /// Nanoseconds of every think call.
    thinks: Vec<u32>,
    /// Per difficulty: nations dealt, alive at minute 20, land held at the end.
    by_difficulty: [(u32, u32, f64); 4],
    /// Seconds from the script's offers to their answers, summed and counted,
    /// and the calm offers of the first ten minutes: (taken, answered).
    waited: (u64, u32),
    early_calm: (u32, u32),
    /// Eliminations, those with three or more attacking at once at some time
    /// in the last two minutes, and those within two minutes of holding half
    /// their peak army.
    fallen: u32,
    mobbed: u32,
    sudden: u32,
    /// What tanks and warships did.
    deeds: Deeds,
    /// Wars started in each of the first fifteen minutes, and how many of them
    /// had a particular reason.
    early: [u32; 15],
    casus: u32,
    /// Offers by the scripted player, [to the calm, to the attacked, for
    /// peace with an invader]: (taken, answered).
    treaty: [(u32, u32); 3],
    /// What every AI would say to each neighbour, sampled the same way.
    standing: [(u32, u32); 2],
    /// Answers that went against what the query had just said, and against
    /// what it said when the offer was made.
    surprises: u32,
    drifted: u32,
    offered_to_script: u32,
    /// Scripted player: minute eliminated (or none), share at the end, won.
    human: Option<(Option<u64>, f32, bool)>,
    other: std::collections::BTreeMap<&'static str, u32>,
    log: String,
}

fn main() {
    let o = options();
    let jobs: Vec<u64> = (o.first..o.first + o.seeds).collect();
    let next = AtomicUsize::new(0);
    let reports = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..o.threads.min(jobs.len()) {
            scope.spawn(|| {
                while let Some(&seed) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let report = run(&o, seed);
                    println!("{}", line(&report));
                    reports.lock().unwrap().push((seed, report));
                }
            });
        }
    });
    let mut reports = reports.into_inner().unwrap();
    reports.sort_by_key(|r| r.0);
    for (_, r) in &reports {
        if !r.log.is_empty() {
            println!("\n=== {} ===\n{}", r.title, r.log);
        }
    }
    total(&reports.into_iter().map(|r| r.1).collect::<Vec<_>>());
}

fn clock(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn line(r: &Report) -> String {
    let mut text = format!(
        "{:26} {:>6}{} alive {}/{}/{}/{} of {} | lead changes {} | {} wins with {:.0}%",
        r.title,
        clock(r.seconds),
        if r.decided { "" } else { "+" },
        r.living[0],
        r.living[1],
        r.living[2],
        r.living[3],
        r.nations,
        r.lead_changes,
        r.winner.map_or("nobody", Personality::name),
        100.0 * r.winner_share
    );
    let _ = write!(text, " | orders {} {:016x}", r.commands, r.hash);
    if let Some((out, share, won)) = r.human {
        let fate = match (won, out) {
            (true, _) => "WON".to_string(),
            (_, Some(at)) => format!("out at {}", clock(at)),
            _ => format!("alive with {:.0}%", 100.0 * share),
        };
        let _ = write!(text, " | script {fate}");
    }
    text
}

fn total(reports: &[Report]) {
    let n = reports.len().max(1) as f64;
    let sum = |f: fn(&Report) -> f64| reports.iter().map(f).sum::<f64>();
    let mut lengths: Vec<u64> = reports.iter().map(|r| r.seconds).collect();
    lengths.sort_unstable();
    let within = |a: u64, b: u64| {
        reports
            .iter()
            .filter(|r| r.decided && r.seconds >= a * 60 && r.seconds <= b * 60)
            .count()
    };
    println!("\n--- {} matches ---", reports.len());
    println!(
        "length: median {}, shortest {}, longest {}; decided {}; in 30-45 min {}; under 30 {}; over 45 {}",
        clock(lengths[lengths.len() / 2]),
        clock(lengths[0]),
        clock(lengths[lengths.len() - 1]),
        reports.iter().filter(|r| r.decided).count(),
        within(30, 45),
        within(0, 30),
        reports.len() - within(0, 45)
    );
    for (name, ..) in SIZES {
        let mut of: Vec<(u64, bool)> = reports
            .iter()
            .filter(|r| r.title.contains(name))
            .map(|r| (r.seconds, r.decided))
            .collect();
        of.sort_unstable();
        if !of.is_empty() {
            println!(
                "  {name}: median {}, decided {} of {}",
                clock(of[of.len() / 2].0),
                of.iter().filter(|m| m.1).count(),
                of.len()
            );
        }
    }
    for (i, mark) in MARKS.iter().enumerate() {
        let share: f64 = reports
            .iter()
            .map(|r| r.living[i] as f64 / r.nations as f64)
            .sum::<f64>()
            / n;
        println!("alive at {mark:2} min: {:.0}%", 100.0 * share);
    }
    let mut wins = String::new();
    for p in Personality::ALL {
        let _ = write!(
            wins,
            " {} {}",
            p.name(),
            reports.iter().filter(|r| r.winner == Some(p)).count()
        );
    }
    println!("winners:{wins}");
    println!(
        "per match: lead changes {:.1}, wars {:.0} (settled {:.0}, cancelled {:.0}, ran out of border {:.0}), eliminations {:.1}",
        sum(|r| r.lead_changes.into()) / n,
        sum(|r| r.wars.into()) / n,
        sum(|r| r.settled.into()) / n,
        sum(|r| r.cancelled.into()) / n,
        sum(|r| r.ended.into()) / n,
        sum(|r| r.eliminations_in_war.into()) / n,
    );
    println!(
        "stalemates (wars ending having taken under 50 cells): {:.0}%",
        100.0 * sum(|r| r.fruitless.into()) / sum(|r| r.wars.into()).max(1.0)
    );
    println!(
        "alliances {:.1}, betrayals {:.1} per match",
        sum(|r| r.alliances.into()) / n,
        sum(|r| r.betrayals.into()) / n
    );
    let built: Vec<String> = K::ALL
        .iter()
        .enumerate()
        .map(|(i, k)| {
            format!(
                "{} {:.0}",
                k.name(),
                reports.iter().map(|r| f64::from(r.built[i])).sum::<f64>() / n
            )
        })
        .collect();
    println!("orders to build or upgrade per match: {}", built.join(", "));
    println!(
        "time at the storage cap {:.1}%, idle nations {:.1}%",
        100.0 * sum(|r| r.cap_samples.into()) / sum(|r| r.samples.into()).max(1.0),
        100.0 * sum(|r| r.idle_samples.into()) / sum(|r| r.samples.into()).max(1.0)
    );
    println!(
        "boats {:.1} per match; islands taken {:.0} of {:.0}",
        sum(|r| r.boats.into()) / n,
        sum(|r| r.islands_taken as f64),
        sum(|r| r.islands as f64)
    );
    let mut other = std::collections::BTreeMap::new();
    for r in reports {
        for (k, v) in &r.other {
            *other.entry(*k).or_insert(0.0) += f64::from(*v) / n;
        }
    }
    let other: Vec<String> = other.iter().map(|(k, v)| format!("{k} {v:.1}")).collect();
    println!("per match: {}", other.join(", "));
    let spread = |mut v: Vec<u32>| -> (f64, u32, u32, u32) {
        v.sort_unstable();
        let at = |q: f64| {
            v.get((v.len().saturating_sub(1) as f64 * q) as usize)
                .copied()
                .unwrap_or(0)
        };
        let mean = v.iter().map(|&x| f64::from(x)).sum::<f64>() / v.len().max(1) as f64;
        (mean, at(0.5), at(0.99), at(1.0))
    };
    let (mean, _, high, worst) = spread(
        reports
            .iter()
            .flat_map(|r| r.minutes_of_orders.iter().copied())
            .collect(),
    );
    let total = |f: fn(&Report) -> u32| reports.iter().map(|r| f64::from(f(r))).sum::<f64>();
    println!(
        "seizures per match {:.1}; the script lost {:.1}% of its peak land to them",
        total(|r| r.seizures) / reports.len().max(1) as f64,
        100.0 * total(|r| r.seized_from_script) / total(|r| r.script_peak).max(1.0)
    );
    println!("orders per nation per minute: mean {mean:.1}, 99th percentile {high}, worst {worst}");
    let (mean, median, high, _) = spread(
        reports
            .iter()
            .flat_map(|r| r.answers.iter().copied())
            .collect(),
    );
    println!(
        "first answer to an invasion: median {:.1} s, mean {:.1} s, 99th percentile {:.1} s",
        f64::from(median) / 10.0,
        mean / 10.0,
        f64::from(high) / 10.0
    );
    println!(
        "comebacks: {} of {} nations halved by minute 15 got back to 80% of their peak ({:.1}%)",
        reports.iter().map(|r| r.came_back).sum::<u32>(),
        reports.iter().map(|r| r.halved).sum::<u32>(),
        100.0 * sum(|r| f64::from(r.came_back)) / sum(|r| f64::from(r.halved)).max(1.0),
    );
    println!(
        "missiles received per minute alive: seat 1 {:.3}, any other nation {:.3}",
        sum(|r| f64::from(r.at_human.0)) / sum(|r| r.at_human.1).max(1.0),
        sum(|r| f64::from(r.at_others.0)) / sum(|r| r.at_others.1).max(1.0),
    );
    println!(
        "commands {:.0} per match, refused {}",
        sum(|r| r.commands.into()) / n,
        sum(|r| r.refused.into())
    );
    let mut thinks: Vec<u32> = reports
        .iter()
        .flat_map(|r| r.thinks.iter().copied())
        .collect();
    thinks.sort_unstable();
    if !thinks.is_empty() {
        println!(
            "think per tick: mean {:?}, p99.9 {:?}, worst {:?} (matches in parallel)",
            reports.iter().map(|r| r.think_total).sum::<Duration>() / thinks.len() as u32,
            Duration::from_nanos(thinks[thinks.len() * 999 / 1000].into()),
            reports
                .iter()
                .map(|r| r.think_worst)
                .max()
                .unwrap_or_default()
        );
    }
    let mixed: [(u32, u32, f64); 4] = std::array::from_fn(|d| {
        reports.iter().fold((0, 0, 0.0), |a, r| {
            let b = r.by_difficulty[d];
            (a.0 + b.0, a.1 + b.1, a.2 + b.2)
        })
    });
    if mixed.iter().filter(|d| d.0 > 0).count() > 1 {
        for (name, d) in ["easy", "normal", "hard", "brutal"].iter().zip(mixed) {
            println!(
                "{name:6}: {:.0}% alive at 20 min, {:.1}% of the land per match, {} wins",
                100.0 * f64::from(d.1) / f64::from(d.0.max(1)),
                100.0 * d.2 / n,
                reports
                    .iter()
                    .filter(|r| r.winner_difficulty == *name)
                    .count()
            );
        }
    }
    let early: Vec<String> = (0..15)
        .map(|m| {
            let wars: u32 = reports.iter().map(|r| r.early[m]).sum();
            format!("{:.1}", f64::from(wars) / n)
        })
        .collect();
    let all: u32 = reports.iter().flat_map(|r| r.early).sum();
    println!(
        "wars started per match in minutes 1 to 15: {} | with an exception reason {:.0}%",
        early.join(" "),
        100.0 * sum(|r| f64::from(r.casus)) / f64::from(all.max(1))
    );
    let deed = |f: fn(&Deeds) -> f64| reports.iter().map(|r| f(&r.deeds)).sum::<f64>() / n;
    println!(
        "units per match: {:.1}% of conquest within a tank's radius ({:.1}% of what tank owners took); lost {:.0} tanks, {:.0} warships; sunk {:.0} boats, {:.0} traders; {:.0} of {:.0} landings escorted",
        100.0 * deed(|d| d.by_tanks as f64) / deed(|d| d.conquered as f64).max(1.0),
        100.0 * deed(|d| d.by_tanks as f64) / deed(|d| d.tanked_conquest as f64).max(1.0),
        deed(|d| f64::from(d.tanks_lost)),
        deed(|d| f64::from(d.warships_lost)),
        deed(|d| f64::from(d.boats_sunk)),
        deed(|d| f64::from(d.traders_sunk)),
        deed(|d| f64::from(d.escorted)),
        deed(|d| f64::from(d.landings)),
    );
    println!(
        "eliminations: {:.0}% had three or more attackers in their last two minutes, {:.0}% fell within two minutes of holding half their peak army",
        100.0 * sum(|r| f64::from(r.mobbed)) / sum(|r| f64::from(r.fallen)).max(1.0),
        100.0 * sum(|r| f64::from(r.sudden)) / sum(|r| f64::from(r.fallen)).max(1.0),
    );
    if reports.iter().any(|r| r.human.is_some()) {
        println!(
            "script's offers answered after {:.1} s on average; calm, first ten minutes: {} of {} taken",
            sum(|r| r.waited.0 as f64) / sum(|r| f64::from(r.waited.1)).max(1.0),
            reports.iter().map(|r| r.early_calm.0).sum::<u32>(),
            reports.iter().map(|r| r.early_calm.1).sum::<u32>(),
        );
    }
    let pair = |f: fn(&Report) -> (u32, u32)| {
        let (yes, all) = reports
            .iter()
            .map(f)
            .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        format!(
            "{:.0}% of {all}",
            100.0 * f64::from(yes) / f64::from(all.max(1))
        )
    };
    println!(
        "treaty standing toward a neighbour: calm {} would accept, under attack {}",
        pair(|r| r.standing[0]),
        pair(|r| r.standing[1])
    );
    if reports.iter().any(|r| r.human.is_some()) {
        println!(
            "script's offers taken: calm {}, under attack {}, peace with its invader {}; against the forecast on the day {}, on the same state {}; offers to the script per match {:.1}",
            pair(|r| r.treaty[0]),
            pair(|r| r.treaty[1]),
            pair(|r| r.treaty[2]),
            reports.iter().map(|r| r.drifted).sum::<u32>(),
            reports.iter().map(|r| r.surprises).sum::<u32>(),
            sum(|r| f64::from(r.offered_to_script)) / n
        );
        let fates: Vec<_> = reports.iter().filter_map(|r| r.human).collect();
        let alive = |at: u64| {
            fates
                .iter()
                .filter(|f| f.0.is_none_or(|o| o > at * 60))
                .count()
        };
        println!(
            "script: won {}, alive at 10 min {}, at 20 min {}, of {}",
            fates.iter().filter(|f| f.2).count(),
            alive(10),
            alive(20),
            fates.len()
        );
    }
}

fn run(o: &Options, seed: u64) -> Report {
    let size = match o.size.as_str() {
        "small" => SIZES[0],
        "medium" => SIZES[1],
        "large" => SIZES[2],
        _ => SIZES[(seed % 3) as usize],
    };
    let setting = [Setting::Taiga, Setting::Desert, Setting::Tundra][(seed / 3 % 3) as usize];
    let map = Map::generate(&MapConfig {
        width: size.1,
        height: size.2,
        seed,
        setting,
        nations: size.3,
    });
    let mut world = World::new(
        map,
        MatchConfig {
            seed,
            homeland_hold: o.homeland,
            ..MatchConfig::default()
        },
    );
    let level = |name: &str| match name {
        "easy" => Difficulty::Easy,
        "hard" => Difficulty::Hard,
        "brutal" => Difficulty::Brutal,
        _ => Difficulty::Normal,
    };
    let names = ["easy", "normal", "hard", "brutal"];
    let human: Option<NationId> = o.human.map(|_| 1);
    let mut director = Director::new(seed, level(&o.difficulty), &world, human);
    let count = world.nations().len();
    let mut dealt = vec![o.difficulty.as_str(); count];
    if o.difficulty == "mixed" {
        for (i, d) in dealt.iter_mut().enumerate() {
            *d = names[(i + seed as usize) % names.len()];
            director.set_difficulty(i as NationId + 1, level(d));
        }
    }

    // One strong player among ordinary ones, as a stand-in for a good human.
    if o.difficulty == "champion" {
        dealt[0] = "hard";
        director.set_difficulty(1, Difficulty::Hard);
    }

    let mut r = Report {
        title: format!("seed {seed:3} {} {setting:?}", size.0),
        nations: count,
        ..Report::default()
    };
    let choosing = director.think(&world);
    for &(id, command) in &choosing {
        r.refused += u32::from(check(&world, id, &command).is_err());
    }
    world.step(&choosing);
    // A person picks a roomy start; a newcomer takes what is offered.
    if matches!(
        o.human,
        Some(Script::Competent | Script::Proxy | Script::Expert)
    ) {
        let map = world.map();
        let room = |&[x, y]: &[u32; 2]| {
            let mut dry = 0;
            for dy in (-40i64..=40).step_by(8) {
                for dx in (-40i64..=40).step_by(8) {
                    let (x, y) = (i64::from(x) + dx, i64::from(y) + dy);
                    if x >= 0
                        && y >= 0
                        && x < i64::from(map.width)
                        && y < i64::from(map.height)
                        && !map.terrain[map.index(x as u32, y as u32)].is_water()
                    {
                        dry += 1;
                    }
                }
            }
            dry
        };
        let best = (0..map.spawns.len()).max_by_key(|&s| room(&map.spawns[s]));
        if let Some(best) = best {
            let pick = Command::PickSpawn(best);
            if check(&world, 1, &pick).is_ok() {
                world.step(&[(1, pick)]);
            }
        }
    }
    world.begin();

    let islands = islands(world.map());
    r.islands = islands.len();
    let mut taken = vec![false; islands.len()];
    let mut script = Scripted::default();
    let mut proxy = Director::new(
        seed ^ 0x5eed,
        if o.human == Some(Script::Expert) {
            Difficulty::Hard
        } else {
            Difficulty::Normal
        },
        &world,
        None,
    );
    let mut before = world.owner().to_vec();
    // The script's open offers: (to, under attack, forecast).
    let mut asked: Vec<(NationId, usize, bool, u64)> = Vec::new();
    // Per nation: last second with three attackers, and with half its peak.
    let mut crowd = vec![0u64; count];
    let mut peak = vec![0.0f32; count];
    let mut strong = vec![0u64; count];
    let mut land_peak = vec![0u32; count];
    // The peak a nation fell from, and whether it has climbed back.
    let mut fallen_from: Vec<Option<(u32, bool)>> = vec![None; count];
    let mut courted = vec![0u64; count + 1];
    let under_fire = |world: &World, id: NationId| {
        world
            .attacks()
            .iter()
            .any(|a| a.target == Target::Nation(id))
            || world.landings().iter().any(|l| l.target == Some(id))
    };
    let mut leader: NationId = 0;
    let mut wars: Vec<(NationId, NationId, u32)> = Vec::new();
    let mut out_at: Vec<Option<u64>> = vec![None; count];
    let limit = o.minutes * 60 * SECOND;
    let mut this_minute = vec![0u32; count];
    // Invasions not yet answered: (invader, invaded, since).
    let mut unanswered: Vec<(NationId, NationId, u64)> = Vec::new();
    for tick in 1..=limit {
        let started = Instant::now();
        let mut commands = director.think(&world);
        let spent = started.elapsed();
        r.think_total += spent;
        r.think_worst = r.think_worst.max(spent);
        r.thinks
            .push(spent.as_nanos().min(u128::from(u32::MAX)) as u32);
        for (id, command) in &commands {
            this_minute[usize::from(*id) - 1] += 1;
            unanswered.retain(|&(by, to, since)| {
                let answers = to == *id
                    && match *command {
                        Command::SetCommitment(_) | Command::CancelAttack { .. } => true,
                        Command::Attack { target } => target == by,
                        Command::OfferAlliance { to } => to == by,
                        Command::Build { kind, .. } => kind == K::Outpost,
                        Command::Strike { .. } | Command::MoveUnit { .. } => true,
                        _ => false,
                    };
                if answers {
                    r.answers.push((tick - since) as u32);
                }
                !answers
            });
            r.commands += 1;
            for byte in format!("{tick} {id} {command:?};").bytes() {
                r.hash = (r.hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
            if let Err(why) = check(&world, *id, command) {
                r.refused += 1;
                let _ = writeln!(r.log, "REFUSED {id} {command:?}: {why}");
            }
            match command {
                Command::Build { kind, .. } => {
                    r.built[K::ALL.iter().position(|k| k == kind).unwrap()] += 1;
                }
                Command::Upgrade { id } => {
                    if let Some(b) = world.building(*id) {
                        r.built[K::ALL.iter().position(|&k| k == b.kind).unwrap()] += 1;
                    }
                }
                _ => {}
            }
        }
        if let (Some(kind), Some(id)) = (o.human, human)
            && (matches!(kind, Script::Proxy | Script::Expert) || tick % SECOND == 0)
            && world.nation(id).is_some_and(|n| n.alive)
        {
            if matches!(kind, Script::Proxy | Script::Expert) {
                commands.extend(proxy.think(&world).into_iter().filter(|c| c.0 == id));
            } else {
                commands.extend(script.play(&world, id, kind).into_iter().map(|c| (id, c)));
            }
        }
        // A sensible person's offers: to neighbours and invaders, now and then.
        if let Some(id) = human
            && o.human == Some(Script::Competent)
            && tick % (10 * SECOND) == 5
            && world.nation(id).is_some_and(|n| n.alive)
        {
            let allies = world
                .nations()
                .iter()
                .filter(|n| world.allied(id, n.id))
                .count();
            let choice = world.neighbours(id).map(|n| n.nation).find(|&t| {
                t != 0
                    && courted[usize::from(t)] <= tick
                    && (allies < 2 || under_fire(&world, id))
                    && !world.allied(id, t)
                    && !world.is_attacking(id, Target::Nation(t))
                    && check(&world, id, &Command::OfferAlliance { to: t }).is_ok()
            });
            if let Some(to) = choice {
                courted[usize::from(to)] = tick + 90 * SECOND;
                if let Some(stand) = director.treaty_stand(&world, to, id) {
                    let case = if world.is_attacking(to, Target::Nation(id)) {
                        2
                    } else {
                        usize::from(under_fire(&world, to))
                    };
                    // An earlier one that lapsed unanswered is forgotten.
                    asked.retain(|a| a.0 != to);
                    asked.push((to, case, stand.accepts, tick));
                    commands.push((id, Command::OfferAlliance { to }));
                }
            }
        }
        if o.human.is_none() && tick % (60 * SECOND) == 0 {
            for n in world.nations().iter().filter(|n| n.alive) {
                for x in world.neighbours(n.id).filter(|x| x.nation != 0) {
                    if let Some(stand) = director.treaty_stand(&world, n.id, x.nation) {
                        let s = &mut r.standing[usize::from(under_fire(&world, n.id))];
                        s.0 += u32::from(stand.accepts);
                        s.1 += 1;
                    }
                }
            }
        }
        // The answer given must be the answer the query gives on the same
        // state.
        for &(id, command) in &commands {
            let (from, took) = match command {
                Command::AcceptAlliance { from } => (from, true),
                Command::RejectAlliance { from } => (from, false),
                _ => continue,
            };
            if Some(from) == human
                && director
                    .treaty_stand(&world, id, from)
                    .is_some_and(|s| s.accepts != took)
            {
                r.surprises += 1;
            }
        }
        for &(_, command) in &commands {
            if let Command::Build {
                kind: K::FlakTower, ..
            } = command
            {
                *r.other.entry("flak towers built").or_insert(0) += 1;
            }
        }
        world.step(&commands);
        let second = tick / SECOND;

        if let Some(watch) = o.log {
            for (id, command) in &commands {
                if *id == watch
                    && !matches!(command, Command::Build { .. } | Command::Upgrade { .. })
                {
                    let why = director.intent(watch).map_or("", |i| &i.reason);
                    let _ = writeln!(r.log, "{:>6} order {command:?} [{why}]", clock(second));
                }
            }
        }
        for event in world.events() {
            if let Some(watch) = o.log {
                story(&mut r.log, &world, *event, watch, second);
            }
            match *event {
                Event::SeizeEnded { target, cells, .. } => {
                    r.seizures += 1;
                    if human == Some(target) {
                        r.seized_from_script += cells;
                    }
                }
                Event::WarStarted { attacker, defender } => {
                    if human != Some(defender) {
                        unanswered.push((attacker, defender, tick));
                    }
                    r.wars += 1;
                    if second < 900 {
                        r.early[(second / 60) as usize] += 1;
                        let casus = director.intent(attacker).and_then(|i| i.exception);
                        r.casus += u32::from(casus.is_some());
                    }
                    wars.retain(|w| (w.0, w.1) != (attacker, defender));
                    wars.push((attacker, defender, 0));
                }
                Event::AttackSettled {
                    attacker,
                    target: Target::Nation(t),
                } => {
                    r.settled += 1;
                    finish(&mut r, &mut wars, attacker, t);
                }
                Event::AttackCancelled {
                    attacker,
                    target: Target::Nation(t),
                } => {
                    r.cancelled += 1;
                    finish(&mut r, &mut wars, attacker, t);
                }
                Event::AttackEnded {
                    attacker,
                    target: Target::Nation(t),
                } => {
                    r.ended += 1;
                    finish(&mut r, &mut wars, attacker, t);
                }
                Event::NationEliminated { nation, by, .. } => {
                    let i = usize::from(nation) - 1;
                    r.fallen += 1;
                    r.mobbed += u32::from(crowd[i] != 0 && second < crowd[i] + 120);
                    r.sudden += u32::from(second < strong[i] + 120);
                    out_at[usize::from(nation) - 1] = Some(second);
                    r.eliminations_in_war += u32::from(by.is_some());
                }
                Event::AllianceOffered { to, .. } if Some(to) == human => {
                    r.offered_to_script += 1;
                }
                Event::AllianceRejected { by, from } if Some(from) == human => {
                    answer(&mut r, &mut asked, by, false, tick);
                }
                Event::AllianceFormed { a, b } if Some(a) == human => {
                    r.alliances += 1;
                    answer(&mut r, &mut asked, b, true, tick);
                }
                Event::AllianceFormed { .. } => r.alliances += 1,
                Event::AllianceBroken { .. } => r.betrayals += 1,
                Event::BoatLaunched { .. } => r.boats += 1,
                Event::StrikeLaunched { kind, against, .. } => {
                    if format!("{kind:?}") == "Missile"
                        && let Some(victim) = against
                    {
                        // Seat 1 is the one a person would sit in.
                        if victim == 1 {
                            r.at_human.0 += 1;
                        } else {
                            r.at_others.0 += 1;
                        }
                    }
                    let name: &'static str = match format!("{kind:?}").as_str() {
                        "Missile" => "missiles",
                        "Nuke" => "nukes",
                        _ => "MIRVs",
                    };
                    *r.other.entry(name).or_insert(0) += 1;
                }
                Event::StrikeIntercepted { kind, .. } => {
                    let name = if kind == salient_sim::StrikeKind::Nuke {
                        "nukes stopped"
                    } else {
                        "missiles stopped"
                    };
                    *r.other.entry(name).or_insert(0) += 1;
                }
                Event::UnitDestroyed { kind, .. } => {
                    if format!("{kind:?}") == "Tank" {
                        r.deeds.tanks_lost += 1;
                    } else {
                        r.deeds.warships_lost += 1;
                    }
                }
                Event::BoatLost { .. } => r.deeds.boats_sunk += 1,
                Event::TraderSunk { .. } => r.deeds.traders_sunk += 1,
                Event::Landed { nation, cell, .. } => {
                    r.deeds.landings += 1;
                    let width = world.map().width;
                    let at = [(cell % width) as f32, (cell / width) as f32];
                    r.deeds.escorted += u32::from(world.units().iter().any(|u| {
                        u.owner == nation
                            && format!("{:?}", u.kind) == "Warship"
                            && (u.position[0] - at[0]).hypot(u.position[1] - at[1]) < 30.0
                    }));
                }
                Event::UnitBought { kind, .. } => {
                    let name = if format!("{kind:?}") == "Tank" {
                        "tanks bought"
                    } else {
                        "warships bought"
                    };
                    *r.other.entry(name).or_insert(0) += 1;
                }
                _ => {}
            }
        }
        for war in &mut wars {
            if let Some(a) = world
                .attacks()
                .iter()
                .find(|a| a.attacker == war.0 && a.target == Target::Nation(war.1))
            {
                war.2 = a.captured;
            }
        }

        // Ground that changed hands between nations, and whose tank was by.
        if tick % (2 * SECOND) == 0 {
            let owner = world.owner();
            if before.len() == owner.len() {
                let width = world.map().width;
                let tanks: Vec<(NationId, [f32; 2])> = world
                    .units()
                    .iter()
                    .filter(|u| format!("{:?}", u.kind) == "Tank")
                    .map(|u| (u.owner, u.position))
                    .collect();
                for (cell, (&was, &now)) in before.iter().zip(owner).enumerate() {
                    if was == now || was == 0 || now == 0 {
                        continue;
                    }
                    r.deeds.conquered += 1;
                    r.deeds.tanked_conquest += u64::from(tanks.iter().any(|t| t.0 == now));
                    let at = [(cell as u32 % width) as f32, (cell as u32 / width) as f32];
                    let near = tanks
                        .iter()
                        .any(|&(o, p)| o == now && (p[0] - at[0]).hypot(p[1] - at[1]) <= 18.0);
                    r.deeds.by_tanks += u64::from(near);
                }
            }
            before.clear();
            before.extend_from_slice(owner);
        }
        // A minute nobody answered in is a minute it was not answered.
        unanswered.retain(|w| tick - w.2 < 60 * SECOND);
        if tick % (60 * SECOND) == 0 {
            for n in world.nations() {
                let i = usize::from(n.id) - 1;
                if n.alive && human != Some(n.id) {
                    r.minutes_of_orders.push(this_minute[i]);
                }
                this_minute[i] = 0;
            }
        }
        if let Some(n) = human.and_then(|h| world.nation(h)) {
            r.script_peak = r.script_peak.max(n.land);
        }
        if tick % SECOND == 0 {
            for n in world.nations().iter().filter(|n| n.alive) {
                let i = usize::from(n.id) - 1;
                if n.id == 1 {
                    r.at_human.1 += 1.0 / 60.0;
                } else {
                    r.at_others.1 += 1.0 / 60.0;
                }
                land_peak[i] = land_peak[i].max(n.land);
                match &mut fallen_from[i] {
                    None if second <= 900 && n.land * 2 <= land_peak[i] => {
                        fallen_from[i] = Some((land_peak[i], false));
                        r.halved += 1;
                    }
                    Some((peak, back @ false)) if n.land * 5 >= *peak * 4 => {
                        *back = true;
                        r.came_back += 1;
                    }
                    _ => {}
                }
            }
        }
        if tick % (2 * SECOND) == 0 {
            for n in world.nations().iter().filter(|n| n.alive) {
                let i = usize::from(n.id) - 1;
                let on = world
                    .attacks()
                    .iter()
                    .filter(|a| a.target == Target::Nation(n.id))
                    .count();
                if on >= 3 {
                    crowd[i] = second;
                }
                peak[i] = peak[i].max(n.troops);
                if n.troops >= peak[i] * 0.5 {
                    strong[i] = second;
                }
            }
        }
        if tick % (10 * SECOND) == 0 {
            let top = world
                .nations()
                .iter()
                .filter(|n| n.alive)
                .max_by_key(|n| n.land)
                .expect("someone");
            // A new leader must be clearly ahead to count.
            let held = world.nation(leader).map_or(0, |n| n.land);
            if top.id != leader && f64::from(top.land) > f64::from(held) * 1.08 {
                r.lead_changes += u32::from(leader != 0);
                leader = top.id;
            }
            for n in world.nations().iter().filter(|n| n.alive) {
                r.samples += 1;
                let capped = n.gold >= n.storage() - 1.0;
                r.cap_samples += u32::from(capped);
                let busy = world
                    .attacks()
                    .iter()
                    .any(|a| a.attacker == n.id || a.target == Target::Nation(n.id))
                    || world.neighbours(n.id).any(|x| x.nation == 0)
                    || world.boats().iter().any(|b| b.owner == n.id)
                    || world
                        .buildings()
                        .iter()
                        .any(|b| b.owner == n.id && b.ready_at.is_some());
                r.idle_samples += u32::from(!busy && capped);
            }
            for (i, cells) in islands.iter().enumerate() {
                taken[i] |= cells.iter().any(|&c| world.owner()[c as usize] != 0);
            }
        }
        for (i, mark) in MARKS.iter().enumerate() {
            if tick == mark * 60 * SECOND {
                r.living[i] = world.nations().iter().filter(|n| n.alive).count();
                if *mark == 20 {
                    for n in world.nations().iter().filter(|n| n.alive) {
                        let d = names
                            .iter()
                            .position(|&x| x == dealt[usize::from(n.id) - 1]);
                        r.by_difficulty[d.unwrap_or(1)].1 += 1;
                    }
                }
            }
        }
        if let Some(dir) = &o.images
            && tick % (60 * SECOND) == 0
            && o.at.contains(&(second / 60))
        {
            image(
                &world,
                &dir.join(format!("seed{seed}_{:02}m.png", second / 60)),
            );
        }
        r.seconds = second;
        if o.log.is_some() && tick % (300 * SECOND) == 0 {
            standings(&mut r.log, &world, &director, second);
        }
        if world.winner().is_some() {
            r.decided = true;
            break;
        }
    }
    if let Some(dir) = &o.images {
        image(&world, &dir.join(format!("seed{seed}_end.png")));
    }
    r.islands_taken = taken.iter().filter(|&&t| t).count();
    // A finished match keeps its final count at later marks.
    let at_end = world.nations().iter().filter(|n| n.alive).count();
    for (i, mark) in MARKS.iter().enumerate() {
        if r.seconds < mark * 60 {
            r.living[i] = at_end;
            if *mark == 20 {
                for n in world.nations().iter().filter(|n| n.alive) {
                    let d = names
                        .iter()
                        .position(|&x| x == dealt[usize::from(n.id) - 1]);
                    r.by_difficulty[d.unwrap_or(1)].1 += 1;
                }
            }
        }
    }
    let land = world.map().land_cells as f32;
    let best = world
        .winner()
        .or_else(|| world.nations().iter().max_by_key(|n| n.land).map(|n| n.id));
    for n in world.nations() {
        let d = names
            .iter()
            .position(|&x| x == dealt[usize::from(n.id) - 1]);
        let d = &mut r.by_difficulty[d.unwrap_or(1)];
        d.0 += 1;
        d.2 += f64::from(n.land as f32 / land);
    }
    if let (Some(winner), true) = (best, r.decided) {
        r.winner = director.personality(winner);
        r.winner_difficulty = names
            .iter()
            .find(|&&x| x == dealt[usize::from(winner) - 1])
            .copied()
            .unwrap_or("normal");
        r.winner_share = world.nation(winner).map_or(0.0, |n| n.land as f32 / land);
    }
    if let Some(id) = human {
        r.human = Some((
            out_at[usize::from(id) - 1],
            world.nation(id).map_or(0.0, |n| n.land as f32 / land),
            world.winner() == Some(id),
        ));
    }
    r
}

fn answer(
    r: &mut Report,
    asked: &mut Vec<(NationId, usize, bool, u64)>,
    by: NationId,
    took: bool,
    tick: u64,
) {
    if let Some(at) = asked.iter().position(|a| a.0 == by) {
        let (_, case, forecast, when) = asked.swap_remove(at);
        r.waited.0 += (tick - when) / SECOND;
        r.waited.1 += 1;
        if case == 0 && tick < 600 * SECOND {
            r.early_calm.0 += u32::from(took);
            r.early_calm.1 += 1;
        }
        let t = &mut r.treaty[case];
        t.0 += u32::from(took);
        t.1 += 1;
        r.drifted += u32::from(took != forecast);
    }
}

fn finish(r: &mut Report, wars: &mut Vec<(NationId, NationId, u32)>, a: NationId, t: NationId) {
    if let Some(at) = wars.iter().position(|w| (w.0, w.1) == (a, t)) {
        let war = wars.swap_remove(at);
        r.fruitless += u32::from(war.2 < 50);
    }
}

/// The five largest nations.
fn standings(log: &mut String, world: &World, director: &Director, second: u64) {
    let mut living: Vec<_> = world.nations().iter().filter(|n| n.alive).collect();
    living.sort_by_key(|n| std::cmp::Reverse(n.land));
    let _ = writeln!(
        log,
        "{:>6} standings ({} alive)",
        clock(second),
        living.len()
    );
    for n in living.iter().take(5) {
        let count = |k: K| {
            world
                .buildings()
                .iter()
                .filter(|b| b.owner == n.id && b.kind == k)
                .count()
        };
        let allies = living
            .iter()
            .filter(|a| world.allied(n.id, a.id))
            .map(|a| a.name)
            .collect::<Vec<_>>()
            .join("+");
        let _ = writeln!(
            log,
            "         {:14} {:4.1}% troops {:>7.0}/{:<7.0} gold {:>6.0}/{:<6.0} +{:<4.0} silos {} outposts {} allies [{allies}] slider {} | {}",
            n.name,
            100.0 * n.land as f32 / world.map().land_cells as f32,
            n.troops,
            n.max_troops(),
            n.gold,
            n.storage(),
            n.income(),
            count(K::Silo),
            count(K::Outpost),
            n.commitment,
            director.intent(n.id).map_or("", |i| &i.reason)
        );
    }
}

/// One line of the story of nation `watch`.
fn story(log: &mut String, world: &World, event: Event, watch: NationId, second: u64) {
    let name = |id: NationId| world.nation(id).map_or("nobody", |n| n.name);
    let involved = |a: NationId, b: NationId| a == watch || b == watch;
    let text = match event {
        Event::WarStarted { attacker, defender } if involved(attacker, defender) => {
            format!("{} attacks {}", name(attacker), name(defender))
        }
        Event::AttackSettled {
            attacker,
            target: Target::Nation(t),
        } if involved(attacker, t) => format!("{}'s attack on {} stalls", name(attacker), name(t)),
        Event::AttackCancelled {
            attacker,
            target: Target::Nation(t),
        } if involved(attacker, t) => format!("{} breaks off against {}", name(attacker), name(t)),
        Event::AllianceFormed { a, b } if involved(a, b) => {
            format!("{} and {} ally", name(a), name(b))
        }
        Event::AllianceEnded { a, b } if involved(a, b) => {
            format!("alliance of {} and {} ends", name(a), name(b))
        }
        Event::AllianceBroken { by, other } => format!("{} betrays {}", name(by), name(other)),
        Event::NationEliminated { nation, by, .. } => {
            format!(
                "{} is eliminated by {}",
                name(nation),
                name(by.unwrap_or(0))
            )
        }
        Event::Landed {
            nation,
            against: Some(v),
            ..
        } if involved(nation, v) => format!("{} lands in {}", name(nation), name(v)),
        Event::StrikeLaunched {
            kind,
            by,
            against: Some(v),
            ..
        } if format!("{kind:?}") == "Mirv" => format!("MIRV from {} at {}", name(by), name(v)),
        Event::LeaderAlert { nation } => format!("ALERT: {} is running away", name(nation)),
        Event::Victory { nation } => format!("{} wins", name(nation)),
        _ => return,
    };
    let me = world.stats(watch).expect("nation");
    let _ = writeln!(
        log,
        "{:>6} {text}  (us: {:.0}% land, {:.0}/{:.0} troops, slider {})",
        clock(second),
        100.0 * me.land_share,
        me.troops,
        me.max_troops,
        me.commitment
    );
}

/// The cells of each landmass nobody starts on.
fn islands(map: &Map) -> Vec<Vec<u32>> {
    let width = map.width as usize;
    let mut seen = vec![false; map.terrain.len()];
    let mut found = Vec::new();
    for start in 0..map.terrain.len() {
        if seen[start] || map.terrain[start].is_water() {
            continue;
        }
        let mut cells = vec![start as u32];
        seen[start] = true;
        let mut at = 0;
        while at < cells.len() {
            let i = cells[at] as usize;
            at += 1;
            let x = i % width;
            let around = [
                (x > 0).then(|| i - 1),
                (x + 1 < width).then(|| i + 1),
                i.checked_sub(width),
                (i + width < seen.len()).then(|| i + width),
            ];
            for n in around.into_iter().flatten() {
                if !seen[n] && !map.terrain[n].is_water() {
                    seen[n] = true;
                    cells.push(n as u32);
                }
            }
        }
        let settled = map
            .spawns
            .iter()
            .any(|&[x, y]| cells.contains(&(map.index(x, y) as u32)));
        if !settled && cells.len() >= 80 {
            found.push(cells);
        }
    }
    found
}

/// A scripted stand-in for a person.
/// What a player who knows the game buys next: the most worth for the gold,
/// saving for it when it is not yet in hand.
fn shop(world: &World, id: NationId) -> Option<Command> {
    let n = world.nation(id)?;
    let minutes = world.tick() / SECOND / 60;
    let under_attack = world
        .attacks()
        .iter()
        .any(|a| a.target == Target::Nation(id));
    let of = |kind: K| {
        world
            .buildings()
            .iter()
            .filter(move |b| b.owner == id && b.kind == kind)
    };
    let mut best: Option<(f64, f64, Command)> = None;
    for (kind, weight) in [
        (K::Factory, 1.0),
        (K::City, 0.95),
        (K::Market, 0.75),
        (K::Port, 0.4),
        (K::Base, 0.3),
        (K::Hospital, 0.2),
        (
            K::Bank,
            if n.gold > n.storage() * 0.8 {
                0.7
            } else {
                0.12
            },
        ),
        (
            K::Outpost,
            if under_attack && of(K::Outpost).count() < 9 {
                1.2
            } else if minutes >= 8 && of(K::Outpost).count() < 3 {
                0.4
            } else {
                0.0
            },
        ),
        (
            K::Silo,
            if minutes >= 9 && of(K::Silo).count() < 3 {
                1.4
            } else {
                0.0
            },
        ),
    ] {
        if weight <= 0.0 {
            continue;
        }
        // Three of a kind for the cluster, then the cheapest upgrade.
        let upgrade = (of(kind).count() >= 3 && kind != K::Outpost)
            .then(|| {
                of(kind)
                    .filter(|b| b.ready_at.is_none())
                    .filter_map(|b| Some((world.upgrade_cost(b.id)?, b.id)))
                    .min_by(|a, b| a.0.total_cmp(&b.0))
            })
            .flatten();
        let (price, command) = match upgrade {
            Some((price, building)) => (price, Command::Upgrade { id: building }),
            None => {
                let width = world.map().width;
                let centre = n.centre[1] as u32 * width + n.centre[0] as u32;
                let near = of(kind).next().map_or(centre, |b| b.cell);
                let border = world.border_cells(id);
                let cell = if kind == K::Port {
                    border
                        .iter()
                        .copied()
                        .find(|&c| world.check_site(id, kind, c).is_ok())
                } else {
                    world.placement_near(id, kind, near, 14).or_else(|| {
                        let from = *border.get((minutes as usize * 97) % border.len().max(1))?;
                        world.placement_near(id, kind, from, 14)
                    })
                };
                let Some(cell) = cell else {
                    continue;
                };
                (world.build_cost(id, kind), Command::Build { kind, cell })
            }
        };
        let worth = weight / price.max(1.0);
        if price <= n.storage() && best.is_none_or(|b| worth > b.0) {
            best = Some((worth, price, command));
        }
    }
    best.filter(|b| b.1 <= n.gold).map(|b| b.2)
}

/// The competent player's weapons: missiles to open a front, tanks to lead it.
fn arms(world: &World, id: NationId) -> Vec<Command> {
    let mut orders = Vec::new();
    let out = world.attacks().iter().find_map(|a| match a.target {
        Target::Nation(t) if a.attacker == id => Some(t),
        _ => None,
    });
    let invader = world.attacks().iter().find_map(|a| match a.target {
        Target::Nation(t) if t == id => Some(a.attacker),
        _ => None,
    });
    let Some(foe) = out.or(invader) else {
        return orders;
    };
    let target = |kinds: &[K]| {
        world
            .buildings()
            .iter()
            .filter(|b| b.owner == foe && kinds.contains(&b.kind))
            .max_by_key(|b| b.level)
            .map(|b| b.cell)
    };
    if (world.tick() / SECOND).is_multiple_of(10)
        && let Some(cell) = target(&[K::Outpost, K::City, K::Base])
        && world
            .strike_quote(id, StrikeKind::Missile, Some(cell))
            .betrays
            .is_none()
    {
        orders.push(Command::Strike {
            kind: StrikeKind::Missile,
            cell,
        });
    }
    let offer = world.unit_offer(id, UnitKind::Tank);
    if let (None, Some(at)) = (offer.refusal, offer.yard)
        && offer.owned < 3
    {
        orders.push(Command::BuyUnit {
            kind: UnitKind::Tank,
            at,
        });
    }
    if let Some(cell) = target(&[K::City, K::Base, K::Factory]) {
        let idle = world.units().iter().find(|u| {
            u.owner == id && u.kind == UnitKind::Tank && (u.objective != Some(foe) || !u.moving())
        });
        if let Some(tank) = idle {
            orders.push(Command::MoveUnit { id: tank.id, cell });
        }
    }
    orders
}

#[derive(Default)]
struct Scripted {
    next: usize,
}

impl Scripted {
    fn play(&mut self, world: &World, id: NationId, kind: Script) -> Vec<Command> {
        let mut orders = Vec::new();
        let Some(n) = world.nation(id) else {
            return orders;
        };
        let second = world.tick() / SECOND;
        let lazy = kind == Script::Lazy;
        // A newcomer answers offers slowly or not at all; a regular takes them.
        for other in 1..=world.nations().len() as NationId {
            if !lazy
                && world
                    .relation(id, other)
                    .offer
                    .is_some_and(|o| o.0 == other)
            {
                orders.push(Command::AcceptAlliance { from: other });
                break;
            }
        }
        if lazy && second.is_multiple_of(20) {
            let order = [K::Factory, K::City, K::Factory, K::Base, K::City];
            orders.extend(self.build(world, id, &order, lazy));
        }
        if !lazy && second.is_multiple_of(3) {
            orders.extend(shop(world, id));
        }
        let attacked: Vec<NationId> = world
            .attacks()
            .iter()
            .filter(|a| a.target == Target::Nation(id))
            .map(|a| a.attacker)
            .collect();
        let attacking = world.attacks().iter().any(|a| a.attacker == id);
        if !lazy {
            // Defend hard, attack harder.
            let want = if attacked.len() > 1 {
                85
            } else if !attacked.is_empty() {
                75
            } else if attacking {
                65
            } else {
                55
            };
            if n.commitment != want {
                orders.push(Command::SetCommitment(want));
            }
        }
        let every = if lazy { 45 } else { 5 };
        let fronts = world.attacks().iter().filter(|a| a.attacker == id).count();
        let fill = n.troops / n.max_troops();
        if lazy {
            if second > 90
                && second.is_multiple_of(every)
                && fronts == 0
                && fill > 0.6
                && attacked.is_empty()
            {
                let weakest = world
                    .neighbours(id)
                    .filter(|x| x.nation != 0 && !world.allied(id, x.nation))
                    .filter_map(|x| world.nation(x.nation))
                    .min_by(|a, b| a.troops.total_cmp(&b.troops));
                if let Some(t) = weakest
                    && n.troops > t.troops * 2.5
                {
                    orders.push(Command::Attack { target: t.id });
                }
            }
        } else if second.is_multiple_of(every) {
            // Reads the dossier: gives up what has stalled, and attacks where
            // the odds are good, above all someone already busy.
            for a in world.attacks().iter().filter(|a| a.attacker == id) {
                if let Target::Nation(t) = a.target
                    && world.tick() > a.started + 30 * SECOND
                    && world
                        .front_report(id, t)
                        .is_some_and(|r| r.verdict == Verdict::Stalled)
                {
                    orders.push(Command::CancelAttack { target: t });
                }
            }
            // Settles and builds first, and looks over its shoulder before it
            // marches.
            let watched = |t: NationId| {
                world.neighbours(id).any(|x| {
                    x.nation != 0
                        && x.nation != t
                        && !world.allied(id, x.nation)
                        && world
                            .nation(x.nation)
                            .is_some_and(|o| o.troops > n.troops * 1.3)
                })
            };
            // A post where someone is coming in.
            if let Some(&by) = attacked.first()
                && let Some(&near) = world.border_cells(id).iter().step_by(9).find(|&&c| {
                    let o = world.owner();
                    let c = c as usize;
                    o.get(c + 4) == Some(&by) || c >= 4 && o.get(c - 4) == Some(&by)
                })
                && let Some(cell) = world.placement_near(id, K::Outpost, near, 14)
            {
                orders.push(Command::Build {
                    kind: K::Outpost,
                    cell,
                });
            }
            if second > 210 && fronts < 2 && fill > 0.5 && attacked.is_empty() {
                let busy = |t: NationId| {
                    world
                        .attacks()
                        .iter()
                        .any(|a| a.target == Target::Nation(t) || a.attacker == t)
                };
                let best = world
                    .neighbours(id)
                    .filter(|x| {
                        x.nation != 0
                            && !world.allied(id, x.nation)
                            && !world.is_attacking(id, Target::Nation(x.nation))
                    })
                    .filter_map(|x| {
                        let report = world.front_report(id, x.nation)?;
                        let chance = report.ratio * if busy(x.nation) { 1.3 } else { 1.0 };
                        Some((chance, x.nation))
                    })
                    .max_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((chance, target)) = best
                    && chance > if fronts == 0 { 1.15 } else { 1.4 }
                    // With a full army, waiting costs more than a risk.
                    && (!watched(target) || fill > 0.9)
                {
                    orders.push(Command::Attack { target });
                }
            }
            orders.extend(arms(world, id));
        }
        if !lazy && second.is_multiple_of(10) && world.boat_capacity(id).0 > 0 && fill > 0.5 {
            let owner = world.owner();
            let land = world.map();
            let cell = (0..owner.len() as u32).step_by(37).find(|&c| {
                owner[c as usize] == 0
                    && !land.terrain[c as usize].is_water()
                    && check(
                        world,
                        id,
                        &Command::LaunchBoat {
                            cell: c,
                            percent: Some(25),
                        },
                    )
                    .is_ok()
            });
            orders.extend(cell.map(|cell| Command::LaunchBoat {
                cell,
                percent: Some(25),
            }));
        }
        orders.retain(|c| check(world, id, c).is_ok());
        orders
    }

    fn build(&mut self, world: &World, id: NationId, order: &[K], lazy: bool) -> Option<Command> {
        let n = world.nation(id)?;
        let wish = order[self.next % order.len()];
        let owned: Vec<_> = world
            .buildings()
            .iter()
            .filter(|b| b.owner == id && b.kind == wish)
            .collect();
        if owned.len() >= 3 {
            let up = owned
                .iter()
                .filter(|b| b.ready_at.is_none())
                .filter_map(|b| Some((world.upgrade_cost(b.id)?, b.id)))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((price, building)) = up {
                if n.gold >= price {
                    self.next += 1;
                    return Some(Command::Upgrade { id: building });
                }
                return None;
            }
        }
        if n.gold < world.build_cost(id, wish) {
            if world.build_cost(id, wish) > n.storage() {
                self.next += 1;
            }
            return None;
        }
        let width = world.map().width;
        let centre = n.centre[1] as u32 * width + n.centre[0] as u32;
        let near = owned.first().map_or(centre, |b| b.cell);
        let border = world.border_cells(id);
        let cell = if wish == K::Port {
            border
                .iter()
                .copied()
                .find(|&c| world.check_site(id, wish, c).is_ok())
        } else {
            world
                .placement_near(id, wish, near, if lazy { 30 } else { 12 })
                .or_else(|| {
                    let from = *border.get((self.next * 97) % border.len().max(1))?;
                    world.placement_near(id, wish, from, 12)
                })
        };
        self.next += 1;
        cell.map(|cell| Command::Build { kind: wish, cell })
    }
}

fn colour(id: NationId) -> [u8; 3] {
    let hue = (f32::from(id) * 0.618_034).fract() * 6.0;
    let (v, s) = if id.is_multiple_of(2) {
        (0.95, 0.75)
    } else {
        (0.72, 0.9)
    };
    let c = v * s;
    let x = c * (1.0 - (hue % 2.0 - 1.0).abs());
    let (r, g, b) = match hue as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r, g, b].map(|p| ((p + v - c) * 255.0) as u8)
}

/// The owner grid at half size: water blue, free land grey, waste black,
/// buildings white, boats white dots.
fn image(world: &World, path: &Path) {
    let map = world.map();
    let (width, height) = (map.width as usize, map.height as usize);
    let (w, h) = (width / 2, height / 2);
    let mut pixels = vec![0u8; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let i = y * 2 * width + x * 2;
            let owner = world.owner()[i];
            let mut rgb = if map.terrain[i].is_water() {
                [28, 52, 84]
            } else if world.waste()[i] != salient_sim::Waste::None {
                [20, 16, 12]
            } else if owner == 0 {
                [168, 164, 150]
            } else {
                colour(owner)
            };
            // Darken frontiers so that neighbours of like colour stay apart.
            let right = world.owner()[(i + 2).min(i - i % width + width - 1)];
            let below = world.owner()[(i + 2 * width).min(width * height - 1)];
            if owner != 0 && (right != owner || below != owner) {
                rgb = rgb.map(|p| p / 3);
            }
            pixels[(y * w + x) * 3..][..3].copy_from_slice(&rgb);
        }
    }
    let mut dot = |cell: u32, rgb: [u8; 3]| {
        let (cx, cy) = (cell as usize % width / 2, cell as usize / width / 2);
        for y in cy.saturating_sub(1)..(cy + 2).min(h) {
            for x in cx.saturating_sub(1)..(cx + 2).min(w) {
                pixels[(y * w + x) * 3..][..3].copy_from_slice(&rgb);
            }
        }
    };
    for b in world.buildings() {
        dot(b.cell, [255, 255, 255]);
    }
    for boat in world.boats() {
        dot(
            boat.position[1] as u32 * map.width + boat.position[0] as u32,
            [255, 255, 0],
        );
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(why) = std::fs::write(path, png(w as u32, h as u32, &pixels)) {
        eprintln!("{}: {why}", path.display());
    }
}

/// An uncompressed PNG.
fn png(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    fn crc(data: &[u8]) -> u32 {
        !data.iter().fold(!0u32, |mut c, &b| {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
            }
            c
        })
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend(kind);
        out.extend(data);
        let sum = crc(&out[start..]);
        out.extend(sum.to_be_bytes());
    }
    let mut raw = Vec::new();
    for row in rgb.chunks(width as usize * 3) {
        raw.push(0);
        raw.extend(row);
    }
    let mut data = vec![0x78, 0x01];
    let blocks = raw.chunks(65535).count();
    for (i, block) in raw.chunks(65535).enumerate() {
        data.push(u8::from(i + 1 == blocks));
        let len = block.len() as u16;
        data.extend(len.to_le_bytes());
        data.extend((!len).to_le_bytes());
        data.extend(block);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), &x| {
        let a = (a + u32::from(x)) % 65521;
        (a, (b + a) % 65521)
    });
    data.extend((b << 16 | a).to_be_bytes());
    let mut header = Vec::new();
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    let mut out = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10];
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &data);
    chunk(&mut out, b"IEND", &[]);
    out
}
