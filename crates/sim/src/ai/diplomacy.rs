//! Alliances, betrayals and trade bans.

use crate::balance::{RENEW_WINDOW_TICKS, TICKS_PER_SECOND};
use crate::command::Command;
use crate::state::{NationId, Target, World};
use crate::systems::queries::Verdict;

use super::board::Board;
use super::war::{self, Threat};
use super::{Ctx, Mind, Stance};

const SECOND: u64 = TICKS_PER_SECOND as u64;
/// Ticks between one nation's offer to the human and the next from anyone.
const HUMAN_SPACING: u64 = 270 * SECOND;

/// How a nation feels about an offer of alliance, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stand {
    pub accepts: bool,
    /// One short sentence in the nation's own voice.
    pub reason: String,
}

fn yes(reason: impl Into<String>) -> Stand {
    Stand {
        accepts: true,
        reason: reason.into(),
    }
}

fn no(reason: impl Into<String>) -> Stand {
    Stand {
        accepts: false,
        reason: reason.into(),
    }
}

/// The most alliances worth holding with `living` nations left, `seconds`
/// into the match. Late on there is nobody left to spare.
fn room(living: usize, seconds: f32) -> u8 {
    let room = match living {
        0..=3 => 0,
        4..=5 => 1,
        6..=9 => 2,
        _ => 3,
    };
    if seconds > 1500.0 {
        room.min(if living > 6 { 2 } else { 1 })
    } else {
        room
    }
}

/// What weighs on a nation just now.
struct Plight {
    invaded: bool,
    /// Its land has shrunk of late.
    losing: bool,
    /// The strongest army next door that is not an ally.
    neighbour: (f32, NationId),
    /// Someone is running away with the match, and it is not us.
    gang: bool,
    /// Alliances it means to hold.
    limit: u8,
}

fn plight(world: &World, board: &Board, me: &Mind) -> Plight {
    let mine = board.get(me.id);
    let neighbour = world
        .neighbours(me.id)
        .filter(|n| n.nation != 0 && !world.allied(me.id, n.nation))
        .map(|n| (board.get(n.nation).troops, n.nation))
        .fold((0.0, 0), |a, b| if b.0 > a.0 { b } else { a });
    let gang = me.skill.coalition
        && board.leader_share > 0.45
        && me.id != board.leader
        && board.living > 3;
    Plight {
        invaded: mine.attacked_by != 0,
        losing: mine.land < me.land_then[0] / 10 * 9,
        neighbour,
        gang,
        limit: room(board.living, board.seconds) + u8::from(gang),
    }
}

/// Whether `me`, on the attack against `other`, will take peace: yes when
/// the war is costing more than it brings, never merely because it was asked.
fn peace_from_the_attacker(
    world: &World,
    board: &Board,
    me: &Mind,
    other: NationId,
    pressed: bool,
) -> Stand {
    let (mine, theirs) = (board.get(me.id), board.get(other));
    if pressed {
        return yes("One war at a time");
    }
    if mine.attacking.count_ones() >= 2 {
        return yes("We are stretched too thin");
    }
    if mine.troops < mine.max_troops * 0.45 {
        return yes("Our army needs to recover");
    }
    if theirs.troops > mine.troops * 1.1 {
        return yes("You are stronger than we thought");
    }
    let order = world
        .attacks()
        .iter()
        .find(|a| a.attacker == me.id && a.target == Target::Nation(other));
    if let Some(order) = order {
        if world.tick().saturating_sub(order.started) < 25 * SECOND {
            return no("We have only just begun");
        }
        if let Some(front) = world.front_report(me.id, other) {
            if front.verdict == Verdict::Stalled || front.ratio < 1.35 {
                return yes("This war is going nowhere");
            }
            if front.attacker_losses > front.defender_losses * 1.1 {
                return yes("The price is too high");
            }
        }
    }
    no("Our war with you is going well")
}

/// Whether one of our own strikes is about to fall on `other`'s ground.
fn missiles_bound(world: &World, me: NationId, other: NationId) -> bool {
    world.strikes().iter().any(|s| {
        s.owner == me && (s.victim == Some(other) || world.owner()[s.cell as usize] == other)
    })
}

/// The one judgement of an offer from `other`: it decides what the nation
/// does, and is what the interface is told beforehand.
pub(super) fn assess(world: &World, board: &Board, me: &Mind, other: NationId) -> Stand {
    judge(world, board, me, other, 0)
}

/// [`assess`], knowing of `extra` alliances agreed to since the board was drawn.
fn judge(world: &World, board: &Board, me: &Mind, other: NationId, extra: u8) -> Stand {
    let (mine, theirs) = (board.get(me.id), board.get(other));
    let p = plight(world, board, me);
    let pressed = p.invaded || p.losing;
    let attacks_us = mine.attacked_by >> other & 1 != 0;
    let we_attack = mine.attacking >> other & 1 != 0;
    let badly = p.losing
        || theirs.troops > mine.troops * 0.9
        || mine.troops < mine.max_troops * 0.4
        || mine.attacked_by.count_ones() >= 2;
    if board.living <= 2 {
        return no("Only one of us can win now");
    }
    // Offers that cross are agreements.
    let relation = world.relation(me.id, other);
    if relation.offer.is_some_and(|(by, _)| by == me.id) {
        return yes("We asked first");
    }
    if me.parted[usize::from(other)] > world.tick() {
        return no("We need somewhere left to grow");
    }
    if !relation.allied() && missiles_bound(world, me.id, other) {
        return no("Our missiles are already on their way");
    }
    if attacks_us {
        return if badly {
            yes("We want this war to end")
        } else {
            no("We are winning this war")
        };
    }
    if we_attack {
        return peace_from_the_attacker(world, board, me, other, pressed);
    }
    if me.skill.coalition && board.leader_share > 0.45 && other == board.leader {
        return no("You are too close to ruling the world");
    }
    if !pressed {
        if world.relation(me.id, other).betrayals_by(other, me.id) > 0 {
            return no("You broke faith with us before");
        }
        if me.grudge[usize::from(other)] > 1.2 {
            return no("We have not forgotten what you did");
        }
        if world.is_traitor(other) {
            return no("Your word is worth little just now");
        }
    }
    // Keep a way out: with every other side friendly there is nowhere to go.
    if !pressed && !world.allied(me.id, other) && last_way_out(world, me.id, other) {
        return no("We need somewhere left to grow");
    }
    // An offer of our own still out may yet be taken up.
    let pending = (1..=world.nations().len() as NationId).any(|o| {
        o != other
            && !world.allied(me.id, o)
            && world
                .relation(me.id, o)
                .offer
                .is_some_and(|(by, _)| by == me.id)
    });
    let extra = extra + u8::from(pending);
    // Under fire one more friend than usual is welcome.
    let cap = p.limit + u8::from(pressed && p.limit > 0);
    if !world.allied(me.id, other) && mine.allies + extra >= cap {
        return no(if p.limit == 0 {
            "Too few nations are left for friends"
        } else {
            "We have all the allies we can keep"
        });
    }
    if pressed {
        return yes("We need every friend we can get");
    }
    if p.gang {
        let name = world.nation(board.leader).map_or("the leader", |n| n.name);
        return yes(format!("Together against {name}"));
    }
    if p.neighbour.0 > mine.troops * 1.2 {
        return yes(if p.neighbour.1 == other {
            "Better your friend than your prey"
        } else {
            "Our neighbours worry us"
        });
    }
    // In calm times: is this a friend worth having?
    let strength = theirs.troops / mine.troops.max(1.0);
    let border = world.border_length(me.id, other) > 0;
    let tiny = theirs.land * 3 < mine.land;
    let prey = border && strength < 0.6 && me.traits.aggression > 1.0;
    let mut score = 0.35 * me.traits.diplomacy - 0.2 + (strength - 0.7).clamp(-0.5, 0.6) * 0.5;
    if !border {
        score -= 0.15;
    }
    score -= me.grudge[usize::from(other)] * 0.4;
    if tiny {
        score -= 0.3;
    }
    // Nothing presses, and we have the better army: why tie our hands?
    // (A much stronger neighbour was dealt with above.)
    let secure = strength < 1.15;
    if secure {
        // Early on nobody has shown what they are worth.
        score -= if board.seconds < 600.0 { 0.26 } else { 0.14 };
    }
    if prey {
        score -= 0.25;
    }
    if score > 0.0 {
        yes("A quiet border suits us")
    } else if prey {
        no("We have our eye on your land")
    } else if tiny {
        no("You have little to offer us")
    } else if secure {
        no("We are strong enough on our own")
    } else if !border {
        no("We are too far apart to matter to each other")
    } else {
        no("We would rather keep a free hand")
    }
}

/// Whether `other` is the only neighbour of `me` still to be had.
fn last_way_out(world: &World, me: NationId, other: NationId) -> bool {
    let mut borders = false;
    for n in world.neighbours(me) {
        if n.nation == other {
            borders = true;
        } else if n.nation == 0 || !world.allied(me, n.nation) {
            return false;
        }
    }
    borders
}

pub(super) fn think(ctx: &mut Ctx, me: &mut Mind, threat: Option<Threat>) {
    let world = ctx.world;
    let tick = world.tick();
    let living = ctx.board.living;
    let allies = ctx.board.get(me.id).allies;
    let p = plight(world, ctx.board, me);
    let pressed = p.invaded || p.losing;
    let count = world.nations().len() as NationId;

    let mut agreed = 0;
    for other in 1..=count {
        if other == me.id || !ctx.board.get(other).alive {
            continue;
        }
        let relation = world.relation(me.id, other);
        if let Some((by, _)) = relation.offer
            && by == other
        {
            if tick < me.answer_at[usize::from(other)] {
                continue;
            }
            let stand = judge(world, ctx.board, me, other, agreed);
            if stand.accepts {
                if ctx.order(me.id, Command::AcceptAlliance { from: other }) {
                    agreed += u8::from(!relation.allied());
                    if pressed {
                        // A truce asked for is honoured for a while.
                        me.truce[usize::from(other)] = tick + 120 * SECOND;
                    }
                }
            } else {
                ctx.order(me.id, Command::RejectAlliance { from: other });
            }
            me.answered[usize::from(other)] = Some(stand);
            continue;
        }
        if let Some(until) = relation.allied_until {
            if relation.leaving.is_some() {
                continue;
            }
            let bound = me.truce[usize::from(other)] > tick;
            let leader = ctx.board.leader_share > 0.45 && other == ctx.board.leader;
            if living <= 3 || (leader && me.skill.coalition && !bound) {
                ctx.order(me.id, Command::LeaveAlliance { with: other });
                continue;
            }
            if until <= tick + RENEW_WINDOW_TICKS
                && allies <= p.limit
                && me.courted[usize::from(other)] <= tick
                && (ctx.human != Some(other) || tick >= *ctx.human_quiet)
                && assess(world, ctx.board, me, other).accepts
            {
                if ctx.human == Some(other) {
                    *ctx.human_quiet = tick + HUMAN_SPACING;
                }
                me.courted[usize::from(other)] = tick + 25 * SECOND;
                ctx.order(me.id, Command::OfferAlliance { to: other });
            }
        }
    }
    if me.skill.betrays && threat.is_none() && ctx.board.seconds > 480.0 {
        betray(ctx, me);
    }
    if threat.is_none() {
        boxed_in(ctx, me);
    }
    // Look for friends every few thoughts, or at once when pressed.
    if (pressed || me.thoughts.is_multiple_of(6)) && ctx.board.seconds > 45.0 {
        court(ctx, me, &p);
    }
    if me.thoughts.is_multiple_of(8) {
        embargoes(ctx, me);
    }
}

/// Offers an alliance, or peace, to whoever it would most like to hear from.
fn court(ctx: &mut Ctx, me: &mut Mind, p: &Plight) {
    let world = ctx.world;
    let tick = world.tick();
    let mine = ctx.board.get(me.id);
    let pressed = p.invaded || p.losing;
    let worried = pressed || p.gang || p.neighbour.0 > mine.troops * 1.4;
    if tick < me.next_offer || !worried && me.rng.next_f32() > 0.08 * me.traits.diplomacy {
        return;
    }
    let count = world.nations().len() as NationId;
    // One offer at a time, or they could all say yes at once; beset on
    // several sides it cannot afford to wait.
    if mine.attacked_by.count_ones() < 2
        && (1..=count).any(|o| {
            world
                .relation(me.id, o)
                .offer
                .is_some_and(|(by, _)| by == me.id)
        })
    {
        return;
    }
    let mut best: Option<(f32, NationId)> = None;
    for other in 1..=count {
        if other == me.id
            || !ctx.board.get(other).alive
            || world.allied(me.id, other)
            || me.courted[usize::from(other)] > tick
        {
            continue;
        }
        let invader = mine.attacked_by >> other & 1 != 0;
        let border = world.border_length(me.id, other) > 0;
        if !invader && !border && !p.gang {
            continue;
        }
        // Past its limit it only sues for peace.
        let limit = if pressed { p.limit } else { p.limit.min(2) };
        if !invader && mine.allies >= limit {
            continue;
        }
        // A person is asked only when it matters, and seldom.
        if ctx.human == Some(other)
            && (tick < *ctx.human_quiet
                || !(invader
                    || pressed
                    || p.gang
                    || ctx.board.get(other).troops > mine.troops * 0.6))
        {
            continue;
        }
        if !assess(world, ctx.board, me, other).accepts {
            continue;
        }
        let mut score = ctx.board.get(other).troops / mine.troops.max(1.0);
        if invader {
            score += 2.0;
        }
        if !border {
            score *= 0.5;
        }
        if best.is_none_or(|b| score > b.0) {
            best = Some((score, other));
        }
    }
    if let Some((_, other)) = best {
        let wait = if pressed { 45 } else { 90 };
        me.courted[usize::from(other)] = tick + wait * SECOND;
        if ctx.order(me.id, Command::OfferAlliance { to: other }) {
            // With enemies on several sides it tries the next door sooner.
            let beset = mine.attacked_by.count_ones() >= 2;
            me.next_offer = tick
                + match (beset, pressed) {
                    (true, _) => 10,
                    (false, true) => 30,
                    _ => 60,
                } * SECOND;
            if ctx.human == Some(other) {
                *ctx.human_quiet = tick + HUMAN_SPACING;
                me.courted[usize::from(other)] = tick + 2 * HUMAN_SPACING;
            }
        }
    }
}

/// With nothing but friends around and no free land, someone has to go.
fn boxed_in(ctx: &mut Ctx, me: &mut Mind) {
    let world = ctx.world;
    if !me.thoughts.is_multiple_of(10) || ctx.board.seconds < 600.0 {
        return;
    }
    let mut weakest: Option<(f32, NationId)> = None;
    for n in world.neighbours(me.id) {
        if n.nation == 0 || !world.allied(me.id, n.nation) {
            return;
        }
        let troops = ctx.board.get(n.nation).troops;
        if weakest.is_none_or(|w| troops < w.0) {
            weakest = Some((troops, n.nation));
        }
    }
    if let Some((_, with)) = weakest
        && ctx.order(me.id, Command::LeaveAlliance { with })
    {
        me.parted[usize::from(with)] = world.tick() + 300 * SECOND;
        me.courted[usize::from(with)] = world.tick() + 300 * SECOND;
        let name = world.nation(with).map_or("", |n| n.name);
        me.say(Stance::Preparing, Some(with), || {
            format!("Leaving {name}: nowhere else left to grow")
        });
    }
}

/// Turns on an ally that has left itself open: rare, and never without cause.
fn betray(ctx: &mut Ctx, me: &mut Mind) {
    let world = ctx.world;
    if !me.thoughts.is_multiple_of(5) || world.is_traitor(me.id) {
        return;
    }
    let mine = ctx.board.get(me.id);
    let Some(nation) = world.nation(me.id) else {
        return;
    };
    if nation.troops < nation.max_troops() * 0.6 || mine.at_war() {
        return;
    }
    for n in world.neighbours(me.id) {
        let t = n.nation;
        if t == 0 || !world.allied(me.id, t) {
            continue;
        }
        let theirs = ctx.board.get(t);
        let open = theirs.troops < mine.troops * 0.5 && theirs.land > mine.land / 4;
        if open
            && me.rng.next_f32() < 0.02 * me.traits.treachery
            && war::odds(ctx, me, t, me.skill.max_commit) > 2.3
        {
            ctx.order(me.id, Command::SetCommitment(me.skill.max_commit));
            if ctx.order(me.id, Command::Attack { target: t }) {
                me.war_commit = me.skill.max_commit;
                let name = world.nation(t).map_or("", |n| n.name);
                me.intent = super::Intent {
                    stance: Stance::Attacking,
                    target: Some(t),
                    reason: format!("Betraying {name}: it has left itself defenceless"),
                    exception: None,
                };
            }
            return;
        }
    }
}

/// Bans trade with invaders, traitors and a runaway leader, and lifts the ban
/// when the quarrel has faded.
fn embargoes(ctx: &mut Ctx, me: &mut Mind) {
    let world = ctx.world;
    let count = world.nations().len() as NationId;
    for other in 1..=count {
        if other == me.id || !ctx.board.get(other).alive {
            continue;
        }
        let banned = world.relation(me.id, other).embargo_by(me.id, other);
        let grudge = me.grudge[usize::from(other)];
        let rival = !world.allied(me.id, other)
            && (grudge > 1.0
                || world.is_traitor(other)
                || (me.skill.coalition
                    && other == ctx.board.leader
                    && ctx.board.leader_share > 0.45));
        if rival && !banned {
            ctx.order(me.id, Command::Embargo { target: other });
        } else if banned && !rival && (grudge < 0.3 || world.allied(me.id, other)) {
            ctx.order(me.id, Command::LiftEmbargo { target: other });
        }
    }
}
