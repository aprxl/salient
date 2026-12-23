//! Defending, choosing targets, running attacks and setting the slider.

use super::profile::Skill;
use crate::Pocket;
use crate::balance::{
    COMEBACK_BONUS, COMEBACK_FROM, COMEBACK_FULL, MIN_FRONT_WEIGHT, STALL_RATIO, SURROUND_BONUS,
    TICKS_PER_SECOND, outpost_hold, outpost_odds,
};
use crate::command::Command;
use crate::state::{NationId, Target, World};
use crate::systems::buildings::BuildingKind;
use crate::systems::queries::Verdict;
use crate::systems::strikes::StrikeKind;

use super::board::Board;
use super::profile::Personality;
use super::{Ctx, Mind, Stance};

const SECOND: u64 = TICKS_PER_SECOND as u64;
/// Commitment kept at peace.
const PEACE_COMMIT: u8 = 55;
/// Commitment of a nation that is giving ground.
/// Cells a pocket must have to be worth going to war for.
const SEIZE_WORTH: u32 = 60;
const HOPELESS_COMMIT: f32 = 60.0;
/// Seconds over which the appetite for war returns after the opening.
const RAMP: f32 = 300.0;
/// Seconds into a match after which anyone may join any war.
const CROWDS_UNTIL: f32 = 780.0;
/// Ticks a war must have run before a third party joins it.
const JOIN_AFTER: u64 = 30 * SECOND;
/// The least between two wars on one nation, where the level limits it.
const SPACING: u64 = 50 * TICKS_PER_SECOND as u64;
/// Seconds after which the closing stage lifts that limit.
const PILING_UNTIL: f32 = 1080.0;
/// Wars a nation of full appetite starts a minute, before lateness.
const WARS_PER_MINUTE: f32 = 1.3;

/// The invasion a nation is facing.
#[derive(Clone, Copy)]
pub(super) struct Threat {
    pub by: NationId,
    /// Even everything it has would not hold.
    pub hopeless: bool,
    /// Commitment the defence calls for.
    pub commit: u8,
}

/// The troops a nation would have in the fight at `commit` (0 to 1).
fn pool(troops: f32, baseline: Option<f32>, commit: f32) -> f32 {
    let base = baseline.unwrap_or(troops);
    (troops - (1.0 - commit) * base).max(0.0)
}

fn comeback(defender: u32, attacker: u32) -> f32 {
    let ratio = attacker.max(1) as f32 / defender.max(1) as f32;
    let ramp = (ratio - COMEBACK_FROM) / (COMEBACK_FULL - COMEBACK_FROM);
    1.0 + COMEBACK_BONUS * ramp.clamp(0.0, 1.0)
}

/// The expected strength ratio of an attack on `target` at `commit` percent.
pub(super) fn odds(ctx: &Ctx, me: &Mind, target: NationId, commit: u8) -> f32 {
    let world = ctx.world;
    let (Some(mine), Some(theirs)) = (world.nation(me.id), world.nation(target)) else {
        return 0.0;
    };
    let edges = world.border_length(me.id, target) as f32;
    let weight = edges + MIN_FRONT_WEIGHT;
    let (my_seen, their_seen) = (ctx.board.get(me.id), ctx.board.get(target));
    let already = my_seen.attacking >> target & 1 == 1 || my_seen.attacked_by >> target & 1 == 1;
    let others = |fronts: f32| {
        if already {
            (fronts - weight).max(0.0)
        } else {
            fronts
        }
    };

    let strength = pool(mine.troops, mine.baseline, f32::from(commit) / 100.0) * weight
        / (others(my_seen.fronts) + weight)
        * if world.surrounded_by(target) == Some(me.id) {
            1.0 + SURROUND_BONUS
        } else {
            1.0
        };

    // Assume they will meet an invasion with at least this much.
    let answer = if me.skill.punishes { 0.6 } else { 0.55 };
    let their_commit = (f32::from(theirs.commitment) / 100.0).max(answer);
    let troops = ctx.guess(me, target, theirs.troops);
    let resist = pool(troops, theirs.baseline, their_commit) * weight
        / (others(their_seen.fronts) + weight)
        * comeback(theirs.land, mine.land)
        * (1.0 + 0.12 * f32::from(their_seen.outposts.min(5)));
    strength / resist.max(1.0)
}

/// Reacts to an invasion: slider, counter-attack and dropping other wars.
pub(super) fn defend(ctx: &mut Ctx, me: &mut Mind) -> Option<Threat> {
    let world = ctx.world;
    let nation = world.nation(me.id)?;
    let tick = world.tick();
    let mut strength = 0.0;
    let mut weight = 0.0;
    let mut worst: (NationId, f32) = (0, 0.0);
    let mut note = |by: NationId, force: f32, front: f32| {
        strength += force;
        weight += front;
        if force > worst.1 {
            worst = (by, force);
        }
    };
    for attack in world.attacks() {
        if attack.target != Target::Nation(me.id)
            || !me.perceives(attack.attacker, attack.started, tick)
        {
            continue;
        }
        let edges = world.border_length(me.id, attack.attacker) as f32;
        let force = attack.attacker_strength.max(1.0);
        note(
            attack.attacker,
            ctx.guess(me, attack.attacker, force),
            edges + MIN_FRONT_WEIGHT,
        );
    }
    for landing in world.landings() {
        if landing.target == Some(me.id) && me.perceives(landing.nation, landing.landed, tick) {
            note(
                landing.nation,
                landing.troops,
                landing.front as f32 + MIN_FRONT_WEIGHT,
            );
        }
    }
    let by = worst.0;
    if by == 0 {
        return None;
    }
    me.failing[usize::from(by)] = 0;
    let other = world.nation(by)?;
    let total = ctx.board.get(me.id).fronts.max(weight);
    // Enough that they cannot advance, with a little to spare.
    let need = strength / (STALL_RATIO * 0.9) * total
        / weight.max(1.0)
        / comeback(nation.land, other.land);
    let base = nation.baseline.unwrap_or(nation.troops).max(1.0);
    let wanted = 1.0 - (nation.troops - need) / base;
    let hopeless = need > nation.troops * 1.8 && other.troops > nation.troops * 1.5;
    let highest = f32::from(me.skill.max_commit + 5);
    let mut commit = if hopeless && me.skill.punishes {
        // Sell ground for time and keep an army to come back with.
        HOPELESS_COMMIT
    } else {
        (wanted * 100.0 + 8.0).clamp(45.0, highest)
    };
    if !me.skill.punishes {
        // A novice creeps up on the answer.
        commit = commit.min(f32::from(nation.commitment) + 7.0);
    }
    // Do not dither: a nation that has given up stays so for a while, and
    // the slider comes down gently.
    if hopeless {
        me.hopeless_until = tick + 20 * SECOND;
    }
    let hopeless = hopeless || (tick < me.hopeless_until && wanted > 1.0);
    if hopeless && me.skill.punishes {
        commit = HOPELESS_COMMIT;
    } else {
        commit = commit.max(f32::from(nation.commitment).min(highest) - 4.0);
    }
    let commit = commit.round() as u8;
    let threat = Threat {
        by,
        hopeless,
        commit,
    };

    // Other wars can wait when this one needs everything.
    if wanted > 1.0 || hopeless || ctx.board.get(me.id).attacked_by.count_ones() >= 2 {
        for attack in world.attacks() {
            if attack.attacker == me.id
                && let Target::Nation(t) = attack.target
                && ctx.board.get(me.id).attacked_by >> t & 1 == 0
                // A war about to be won is worth seeing through.
                && (hopeless
                    || world.front_report(me.id, t).is_none_or(|r| {
                        !matches!(r.verdict, Verdict::Winning | Verdict::Overrunning)
                    }))
            {
                ctx.order(me.id, Command::CancelAttack { target: t });
            }
        }
    }
    // Attack back when the invader's own lines are thin.
    if !hopeless
        && !world.is_attacking(me.id, Target::Nation(by))
        && world.border_length(me.id, by) > 0
        && !world.allied(me.id, by)
        && odds(ctx, me, by, commit) >= me.skill.need
        && ctx.order(me.id, Command::Attack { target: by })
    {
        me.say(Stance::Attacking, Some(by), || {
            format!("Striking back at {}: its lines are thin", other.name)
        });
        me.intent.exception = Some("retaliation");
    } else if hopeless {
        me.say(Stance::Retreating, Some(by), || {
            format!("Giving ground to {}: saving the army for later", other.name)
        });
    } else {
        me.say(Stance::Defending, Some(by), || {
            format!("Holding the line against {}", other.name)
        });
    }
    Some(threat)
}

/// Whether it has a missile ready to send ahead of an attack.
fn armed(world: &World, me: &Mind) -> bool {
    me.skill.strikes && {
        let quote = world.strike_quote(me.id, StrikeKind::Missile, None);
        quote.ready > 0 && world.nation(me.id).is_some_and(|n| n.gold >= quote.price)
    }
}

/// What posts that slow an advance by `hold` take off the attacker's odds,
/// going by the table of levels.
fn odds_off(hold: f32) -> f32 {
    outpost_odds(1) + (hold - outpost_hold(1))
}

/// Runs the attacks under way, starts new ones and sets the slider.
pub(super) fn campaign(ctx: &mut Ctx, me: &mut Mind, threat: Option<Threat>) {
    let world = ctx.world;
    let Some(nation) = world.nation(me.id) else {
        return;
    };
    let tick = world.tick();
    if nation.land > 0 && me.last_progress == 0 {
        me.last_progress = tick;
    }
    let mut running = 0;
    // A front held up by an outpost, to be dealt with once all are looked at.
    let mut walled: Option<NationId> = None;
    let mut commit = threat.map_or(0, |t| t.commit);
    for attack in world.attacks() {
        if attack.attacker != me.id {
            continue;
        }
        let Target::Nation(t) = attack.target else {
            continue;
        };
        running += 1;
        let i = usize::from(t);
        let age = tick.saturating_sub(attack.started);
        let countering = threat.is_some_and(|x| x.by == t);
        if attack.rate > 2.0 {
            me.last_progress = tick;
        }
        let report = (age > 12 * SECOND)
            .then(|| world.front_report(me.id, t))
            .flatten();
        let weak = age > 20 * SECOND
            && report
                .as_ref()
                .is_some_and(|r| r.verdict == Verdict::Stalled);
        // An outpost over the line with odds that would otherwise win is a
        // problem with answers, not a lost war.
        let post = report.is_some_and(|r| {
            r.modifiers.iter().any(|m| {
                m.name == "Outpost" && m.share > 0.2 && r.ratio < STALL_RATIO * odds_off(m.value)
            })
        });
        if post {
            walled = Some(t);
            me.war_commit = me.skill.max_commit;
        }
        me.failing[i] = if weak && !countering {
            me.failing[i].saturating_add(1)
        } else {
            0
        };
        let spent = age > 3 * SECOND && nation.committed() < nation.troops * 0.05;
        // With a way round an outpost it waits much longer.
        // A tank on its way in deserves the time to get there.
        let tank = world
            .units()
            .iter()
            .any(|u| u.owner == me.id && u.objective == Some(t));
        let patience = if post && me.skill.punishes {
            30
        } else if tank {
            12
        } else if me.skill.punishes {
            3
        } else {
            7
        };
        // Try pushing harder before giving up.
        if weak && me.war_commit < me.skill.max_commit {
            me.war_commit = (me.war_commit + 8).min(me.skill.max_commit);
        }
        if (me.failing[i] >= patience || (spent && !countering))
            && ctx.order(me.id, Command::CancelAttack { target: t })
        {
            me.shun[i] = tick + 90 * SECOND;
            me.failing[i] = 0;
            running -= 1;
            continue;
        }
        commit = commit.max(me.war_commit);
    }

    if let Some(t) = walled
        && !super::strategic::break_outpost(ctx, me, t)
    {
        // Nothing to answer it with: let the ordinary patience run out.
        me.failing[usize::from(t)] = me.failing[usize::from(t)].saturating_add(1);
        if me.failing[usize::from(t)] >= 8 {
            ctx.order(me.id, Command::CancelAttack { target: t });
            me.shun[usize::from(t)] = tick + 90 * SECOND;
        }
    }
    if running == 0 && threat.is_none() {
        me.war_commit = 0;
    }
    // No new wars while someone is at the gates, or just after: they tend to
    // come back, and a war opened in the lull would be dropped at once.
    if threat.is_some_and(|t| t.commit > 55 || t.hopeless) {
        me.calm_until = tick + 8 * SECOND;
    }
    if tick >= me.calm_until
        && let Some(chosen) = open(ctx, me, running)
    {
        me.war_commit = chosen;
        commit = commit.max(chosen);
    }

    clear_waste(ctx, me, threat.is_some());
    if running == 0
        && threat.is_none()
        && matches!(
            me.intent.stance,
            Stance::Attacking | Stance::Defending | Stance::Retreating
        )
    {
        me.say(Stance::Building, None, || "Building up at peace".into());
    }

    if commit == 0 {
        commit = match me.personality {
            Personality::Defender => PEACE_COMMIT + 10,
            _ => PEACE_COMMIT,
        };
    }
    let change = nation.commitment.abs_diff(commit);
    if change >= 3
        && me.slider_due(tick, change)
        && ctx.order(me.id, Command::SetCommitment(commit))
    {
        me.last_slider = tick;
    }
}

fn clear_waste(ctx: &mut Ctx, me: &Mind, busy: bool) {
    let world = ctx.world;
    let Some(nation) = world.nation(me.id) else {
        return;
    };
    if !busy
        && world.waste_border(me.id) > 0
        && !world.is_attacking(me.id, Target::Waste)
        && nation.troops > nation.max_troops() * 0.5
    {
        ctx.order(me.id, Command::ClearWaste);
    }
}

/// How eager a nation is for a fight that stalemate and time have not yet
/// settled: 1 is patient, lower is bolder.
fn boldness(ctx: &Ctx, me: &Mind) -> f32 {
    // Even a novice loses patience in the end, so that matches finish.
    if !me.skill.punishes {
        return 1.0 - ((ctx.board.seconds - 900.0) / 900.0).clamp(0.0, 0.9);
    }
    let idle = ctx.world.tick().saturating_sub(me.last_progress) as f32 / SECOND as f32;
    let restless = ((idle - 150.0) / 500.0).clamp(0.0, 0.5);
    let late = ((ctx.board.seconds - 1200.0) / 1200.0).clamp(0.0, 0.5);
    1.0 - restless - late
}

/// How ready a nation is to start a war of its own: 0 through its quiet
/// opening, then rising smoothly to 1.
fn appetite(ctx: &Ctx, me: &Mind, boxed: bool) -> f32 {
    let mut quiet = me.quiet;
    if !me.skill.punishes {
        quiet += 90.0;
    }
    if boxed {
        quiet -= 90.0;
    }
    let x = ((ctx.board.seconds - quiet) / RAMP).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The chance that a nation acts on its appetite in this thought. Late in a
/// match nobody waits for long.
pub(super) fn urge(ctx: &Ctx, me: &Mind, boxed: bool) -> f32 {
    let late = 1.0 + ((ctx.board.seconds - 1200.0) / 300.0).max(0.0);
    let per_minute =
        WARS_PER_MINUTE * me.skill.vigour * appetite(ctx, me, boxed) * late * me.traits.aggression;
    per_minute * me.skill.interval as f32 / (60 * SECOND) as f32
}

/// What the ground and the tanks on it do to an attack, from the
/// simulation's own account of the front: a factor on the odds.
fn footing(world: &World, me: NationId, target: NationId, softens: bool) -> f32 {
    let Some(report) = world.front_report(me, target) else {
        return 1.0;
    };
    let part = |name: &str| {
        report
            .modifiers
            .iter()
            .find(|m| m.name == name)
            .map_or(0.0, |m| (m.value - 1.0) * m.share)
    };
    // The stronger of the two holds, never both. They slow an advance rather
    // than add defenders, so they count for less than their face.
    let post = report
        .modifiers
        .iter()
        .find(|m| m.name == "Outpost")
        .map_or(0.0, |m| (odds_off(m.value) - 1.0) * m.share)
        // Missiles to hand knock posts down before the troops arrive.
        * if softens { 0.4 } else { 1.0 };
    let held = (0.15 * part("Homeland")).max(post);
    let attack = (1.0 + 0.5 * part("Tank spearhead")) * (1.0 + part("Momentum"));
    attack / ((1.0 + held) * (1.0 + 0.5 * part("Tank guard")))
}

/// Whether enough are already on `t`: two nations fighting one is plenty
/// until late in the match, nobody joins a war only just begun, and early on
/// it is one at a time.
///
/// A level with a limit of its own holds to it until the closing stage, and
/// lets a while pass between one war on a nation and the next.
pub(super) fn crowded(
    world: &World,
    board: &Board,
    skill: &Skill,
    warred: &[u64],
    t: NationId,
    wronged: bool,
) -> bool {
    let attackers = board.get(t).attacked_by.count_ones();
    if let Some(most) = skill.max_attackers {
        let lately = |since: u64| world.tick() < since + SPACING;
        let since = warred[usize::from(t)];
        return board.seconds < PILING_UNTIL
            && (attackers >= most
                || since > 0 && lately(since)
                || world
                    .attacks()
                    .iter()
                    .any(|a| a.target == Target::Nation(t) && lately(a.started)));
    }
    if board.seconds >= CROWDS_UNTIL || attackers == 0 {
        return false;
    }
    let fresh = world.attacks().iter().any(|a| {
        a.target == Target::Nation(t) && world.tick().saturating_sub(a.started) < JOIN_AFTER
    });
    attackers >= 2 || !wronged && (fresh || board.seconds < 420.0)
}

/// Takes a neighbour's pocket when it is worth the war it starts.
pub(super) fn seize(ctx: &mut Ctx, me: &mut Mind, threat: Option<Threat>) {
    let world = ctx.world;
    let tick = world.tick();
    if threat.is_some()
        || tick < me.next_seize
        || ctx.board.seconds < 90.0
        || world.seizures().iter().any(|s| s.attacker == me.id)
    {
        return;
    }
    let Some(nation) = world.nation(me.id) else {
        return;
    };
    // The early calm holds for this as for any war.
    let eager = appetite(ctx, me, false) >= 0.25;
    let mut best: Option<(u32, Pocket)> = None;
    for &p in ctx.pockets {
        let o = usize::from(p.owner);
        let size = p.cells.min(p.open);
        if p.owner == me.id
            || !p.touches(me.id)
            || size < SEIZE_WORTH
            || best.is_some_and(|b| b.0 >= size)
            || tick < ctx.nibbled[o]
            || me.shun[o] > tick
            || !eager && me.grudge[o] < 0.25
            || world.allied(me.id, p.owner)
            || world.is_attacking(me.id, Target::Nation(p.owner))
            || me.skill.max_attackers.is_some()
                && crowded(world, ctx.board, &me.skill, ctx.warred, p.owner, false)
        {
            continue;
        }
        let theirs = ctx.board.get(p.owner);
        // Not worth waking someone much stronger with time to answer.
        if !theirs.alive
            || theirs.attacked_by == 0
                && ctx.guess(me, p.owner, theirs.troops) > nation.troops * 1.5
        {
            continue;
        }
        if world
            .seize_estimate(me.id, p.cell)
            .is_some_and(|e| e.troops < nation.troops * 0.1)
        {
            best = Some((size, p));
        }
    }
    let Some((_, pocket)) = best else {
        return;
    };
    if ctx.order(me.id, Command::Seize { cell: pocket.cell }) {
        // A person's attention goes to such things now and then.
        let pause = me.skill.attention.map_or(60, |a| a.seize_every);
        me.next_seize = tick + (pause as f32 * SECOND as f32 / me.traits.aggression) as u64;
        ctx.nibbled[usize::from(pocket.owner)] = tick + 90 * SECOND;
    }
}

/// Picks a new target, if any is worth it, and opens the war.
fn open(ctx: &mut Ctx, me: &mut Mind, running: usize) -> Option<u8> {
    let world = ctx.world;
    let nation = world.nation(me.id)?;
    let tick = world.tick();
    let fill = nation.troops / nation.max_troops().max(1.0);
    let fronts = me.skill.fronts;
    let bold = boldness(ctx, me);
    let seconds = ctx.board.seconds;
    if running >= fronts || (running > 0 && seconds < 600.0) || seconds < 90.0 || fill < 0.3 * bold
    {
        return None;
    }
    let free = world
        .neighbours(me.id)
        .find(|n| n.nation == 0)
        .map_or(0, |n| n.border);
    let mine = ctx.board.get(me.id);
    // The opening is for settling; the wish to fight comes on gradually and
    // is acted on only now and then.
    let boxed = free == 0;
    let eagerness = appetite(ctx, me, boxed);
    let settling = eagerness < 0.25 || (free > 40 && ctx.board.seconds < me.quiet + 90.0);
    let urge = urge(ctx, me, boxed);
    let roll = me.rng.next_f32();
    let mut need = STALL_RATIO + (me.skill.need - STALL_RATIO) * bold / me.traits.aggression;
    need *= 1.0 + 0.3 * (1.0 - eagerness);
    // Free land is cheaper than anyone else's.
    if free > 60 {
        need *= 1.25;
    }
    if running > 0 {
        need *= 1.2;
    }

    // The strongest and second strongest armies next door.
    let mut danger: [(f32, NationId); 2] = [(0.0, 0); 2];
    for n in world.neighbours(me.id) {
        if n.nation == 0 || world.allied(me.id, n.nation) {
            continue;
        }
        let troops = ctx.guess(me, n.nation, ctx.board.get(n.nation).troops);
        if troops > danger[0].0 {
            danger = [(troops, n.nation), danger[0]];
        } else if troops > danger[1].0 {
            danger[1] = (troops, n.nation);
        }
    }

    let mut best: Option<(f32, NationId, u8, f32)> = None;
    let mut casus = None;
    for n in world.neighbours(me.id) {
        let t = n.nation;
        if t == 0
            || world.allied(me.id, t)
            || me.shun[usize::from(t)] > tick
            || world.is_attacking(me.id, Target::Nation(t))
        {
            continue;
        }
        let theirs = ctx.board.get(t);
        if !theirs.alive {
            continue;
        }
        let gang = me.skill.coalition && t == ctx.board.leader && ctx.board.leader_share > 0.45;
        let exception = if !settling {
            None
        } else if me.grudge[usize::from(t)] >= 0.25 {
            Some("retaliation")
        } else if boxed && fill > 0.85 && seconds > 0.6 * me.quiet {
            Some("boxed in")
        } else if me.traits.opportunism > 1.2 && theirs.troops < theirs.max_troops * 0.35 {
            Some("exposed neighbour")
        } else {
            None
        };
        let retaliation = me.grudge[usize::from(t)] >= 0.25;
        // Opportunity: the busy and the weak are tempting; a stronger
        // neighbour looking on is a reason to wait.
        let tempting = theirs.attacked_by != 0
            || theirs.land * 3 < mine.land
            || theirs.troops < theirs.max_troops * 0.35;
        let watcher = if danger[0].1 == t {
            danger[1].0
        } else {
            danger[0].0
        };
        // One already fighting off an invader is left to it, where the level
        // holds back from piling on.
        let piling = me.skill.max_attackers.is_some()
            && ctx.board.seconds < PILING_UNTIL
            && theirs.attacked_by != 0;
        let mut chance = urge * if tempting { 2.0 } else { 1.0 };
        if piling && !gang {
            chance *= 0.2;
        }
        if watcher > nation.troops * 1.1 && !gang {
            chance *= 0.35;
        }
        if gang {
            chance *= 4.0;
        }
        if retaliation {
            chance = (chance * 3.0).max(0.08);
        }
        if exception.is_some() {
            chance = chance.max(0.05);
        }
        if roll >= chance || (settling && exception.is_none() && !gang) {
            continue;
        }
        // No piling on while the match is young.
        if !gang && crowded(world, ctx.board, &me.skill, ctx.warred, t, retaliation) {
            continue;
        }
        let need = if gang && theirs.attacked_by != 0 {
            STALL_RATIO * 0.9
        } else if gang {
            (need * 0.75).max(STALL_RATIO * 0.9)
        } else if exception.is_some() {
            need.max(1.6)
        } else {
            need
        };
        // Keep a garrison against whoever else is next door.
        let other = if danger[0].1 == t {
            danger[1].0
        } else {
            danger[0].0
        };
        let guard = (0.1 * me.traits.caution * bold * other).min(nation.troops * 0.45);
        // Caution wears off as a match drags on.
        let limit = (f32::from(me.skill.max_commit) + 30.0 * (1.0 - bold)
            - 20.0 * (1.0 - eagerness))
            .min(95.0);
        let highest = ((1.0 - guard / nation.troops.max(1.0)) * 100.0).min(limit) as u8;
        let mut commit = 55.min(highest).max(30);
        // Not worth looking closer at what is hopeless at any commitment.
        if odds(ctx, me, t, highest) * 1.5 < need {
            continue;
        }
        let need = need / footing(world, me.id, t, armed(world, me)).max(0.3);
        let mut ratio = odds(ctx, me, t, commit);
        while ratio < need * 1.15 && commit < highest {
            commit = (commit + 10).min(highest);
            ratio = odds(ctx, me, t, commit);
        }
        if ratio < need {
            continue;
        }
        let value = (theirs.land as f32).sqrt() + 4.0 * theirs.levels as f32 + 8.0;
        let size = (theirs.land as f32).max(400.0).sqrt();
        let mut score = (ratio / need).min(2.5) * value / (size + 40.0);
        // A long front is a fast one.
        score *= 0.6 + (n.border as f32 / 120.0).min(1.0);
        let fill = theirs.troops / theirs.max_troops.max(1.0);
        if piling && !gang {
            score *= 0.4;
        } else if theirs.attacked_by != 0 {
            score *= 1.0 + 0.6 * me.traits.opportunism;
        }
        if me.skill.punishes && (fill < 0.35 || theirs.attacking != 0) {
            score *= 1.0 + 0.5 * me.traits.opportunism;
        }
        if theirs.land * 3 < mine.land {
            score *= 1.6;
        }
        score *= 1.0 + me.grudge[usize::from(t)].min(3.0) * 0.3;
        if world.is_traitor(t) {
            score *= 1.3;
        }
        if gang {
            score *= 2.5;
        }
        // Two nations fighting one is enough unless it is the leader.
        if !gang && theirs.attacked_by.count_ones() >= 3 {
            score *= 0.5;
        }
        if best.is_none_or(|b| score > b.0) {
            best = Some((score, t, commit, ratio));
            casus = exception;
        }
    }
    let (_, target, commit, ratio) = best?;
    if !ctx.order(me.id, Command::Attack { target }) {
        return None;
    }
    // The guns open the front, and a post in the way goes first.
    me.next_strike = 0;
    if me.skill.strikes {
        super::strategic::break_outpost(ctx, me, target);
    }
    me.last_progress = me.last_progress.max(tick.saturating_sub(60 * SECOND));
    let theirs = ctx.board.get(target);
    let name = world.nation(target)?.name;
    let why = if let Some(casus) = casus {
        match casus {
            "retaliation" => "answering its attack",
            "boxed in" => "there is no land left to settle",
            _ => "it is badly exposed",
        }
    } else if me.skill.coalition && target == ctx.board.leader && ctx.board.leader_share > 0.45 {
        "it is running away with the war"
    } else if theirs.attacked_by != 0 {
        "it is busy elsewhere"
    } else if theirs.troops < theirs.max_troops * 0.35 {
        "its army is spent"
    } else if me.grudge[usize::from(target)] > 1.0 {
        "old scores to settle"
    } else if theirs.land * 3 < mine.land {
        "finishing off a weak neighbour"
    } else if ratio > 3.0 {
        "it is far weaker"
    } else if theirs.count(BuildingKind::Factory) + theirs.count(BuildingKind::City) > 6 {
        "its industry is worth having"
    } else {
        "we have the stronger army"
    };
    me.intent = super::Intent {
        stance: Stance::Attacking,
        target: Some(target),
        reason: format!("Attacking {name}: {why}"),
        exception: casus,
    };
    Some(commit)
}
