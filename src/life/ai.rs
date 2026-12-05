//! Deciding and doing. Each creature with a mind, when it is its turn to
//! act, may reconsider its goal and then takes one step toward it.
//!
//! Reconsidering goes in order of urgency:
//!
//! 1. Danger: standing in fire (get out), or a threat in sight: someone it
//!    has a grudge against, a predator, something it is wary of. It fights
//!    if its nerve (courage, aggression, anger, health) is up to the danger
//!    (the threat's strength over its own), or if it is cornered; otherwise
//!    it flees.
//! 2. Hunting: hungry meat-eaters go after prey they can see.
//! 3. Needs: thirst, hunger and tiredness, scored by how pressing they are.
//! 4. The routine for this hour (work, wander, stay, sleep).
//! 5. Idling and wandering near home.
//!
//! Urgent things (1 and 2) are checked every few ticks; the rest when the
//! current goal is finished or every few dozen ticks. A creature keeps its
//! goal if the new choice is the same kind of thing, so it doesn't keep
//! changing its mind about where to wander.
//!
//! Work comes first of all: a creature with a `Mind::job` has it worked every
//! tick (`job::run`, called at the top of `act`, player's creature included)
//! and, being at work, stands still: it is not planned for and does not walk,
//! though it still looks out for danger every few ticks, and any goal other
//! than standing about (fight, flight, a noise to look into) breaks the job off.
//! Eating, drinking and going to bed are such jobs too (`chore.rs`): arriving at
//! the food, the water or the bed starts one whose length comes from the size
//! of the meal, the drink, the tiredness, and the effect comes as it goes.
//!
//! Hearing ([`react`], run by the scene after each tick for every creature
//! with a mind): a loud enough noise wakes a sleeper (a dog sooner than a
//! person; the footsteps of its own faction don't), and a scream or a blast
//! makes it turn that way and, unless it is fleeing or fighting, walk a few
//! steps toward it to look. This is a small stand-in for the stimuli of
//! NPC_MINDS step 3.

use super::chore::{self, Chore};
use super::job::{self, Job, Target};
use super::mind::{Control, Goal, Task};
use super::path;
use super::stimulus::{self, Response, StimKind};
use super::{Life, LifeEvent};
use crate::clock::Clock;
use crate::geom::{Pos, DIRS8};
use crate::movement::{self, Step};
use crate::sim::light;
use crate::sound::{Heard, Sound, SoundKind};
use crate::things::{ThingId, Things};
use crate::world::World;
use std::collections::HashSet;
use std::mem::discriminant;

/// How far creatures notice each other, in cells.
pub const SIGHT: i32 = 12;
/// Ticks between checks for danger.
const URGENT_EVERY: u64 = 6;
/// Ticks between a creature at work looking up from it (to look out for
/// danger and what goes on round it). A blow or a need too pressing is seen
/// by `job::run` every tick, whatever this is; the rest can wait a little, and
/// a meal or a lie-down that goes on for minutes is cheaper for it.
const LOOK_UP_EVERY: u64 = 2 * URGENT_EVERY;
/// Ticks between full reconsiderations.
const PLAN_EVERY: u64 = 60;
/// Up to this many creatures, `look_around` simply checks each of them.
const SCAN_UP_TO: usize = 64;
/// How far creatures look for food and water.
const FORAGE: usize = 3000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Progress {
    Continue,
    Done,
    Failed,
}

/// Another creature in sight.
#[derive(Clone, Copy, Debug)]
struct Seen {
    idx: usize,
    id: ThingId,
    pos: Pos,
    dist: i32,
}

/// Can `a` see `b`? Same level, nothing opaque on the line between.
pub fn sees(world: &World, things: &Things, a: Pos, b: Pos) -> bool {
    if a.z != b.z {
        return a.dist2d(b) <= 1 && (a.z - b.z).abs() <= 1;
    }
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let n = dx.abs().max(dy.abs());
    for s in 1..n {
        let x = a.x + (dx * s + if dx >= 0 { n / 2 } else { -(n / 2) }) / n;
        let y = a.y + (dy * s + if dy >= 0 { n / 2 } else { -(n / 2) }) / n;
        let p = Pos::new(x, y, a.z);
        match world.index(p) {
            Some(i) if !world.opaque_idx(i) && !things.blocks_sight(p) => {}
            _ => return false,
        }
    }
    true
}

/// Does `viewer` notice a creature or a happening at `at`? It needs a line of
/// sight, and either to be right beside it or the spot to be lit enough for
/// its species. `daylight` is `Clock::daylight().brightness()`.
pub fn notices(life: &Life, world: &World, things: &Things, daylight: f32, viewer: ThingId, at: Pos) -> bool {
    let (Some(c), Some(t)) = (life.get(viewer), things.get(viewer)) else { return false };
    let from = t.pos();
    c.caps.sight > 0.0 && sees(world, things, from, at) && visible(world, things, daylight, life.species_of(c).min_light, from, at)
}

/// The light half of noticing.
fn visible(world: &World, things: &Things, daylight: f32, need: f32, from: Pos, at: Pos) -> bool {
    (from.dist2d(at) <= 1 && (from.z - at.z).abs() <= 1) || light::lit_to(world, things, daylight, at, need)
}

/// How dangerous a creature is in a fight: size, its best blow, and how fit it is.
fn strength(life: &Life, idx: usize) -> f32 {
    let c = &life.creatures[idx];
    let sp = life.species_of(c);
    let blow = c.weapon.as_ref().map(|w| w.force).into_iter().chain(sp.attacks.iter().map(|a| a.force)).fold(1.0, f32::max);
    sp.mass.cbrt() * blow * (0.3 + 0.7 * c.caps.moving) * c.caps.conscious.clamp(0.1, 1.0)
}

/// Is it time to sleep, by its routine or (without one) by its nature?
fn bedtime(life: &Life, idx: usize, hour: f32) -> bool {
    let c = &life.creatures[idx];
    match c.mind.routine.now(hour) {
        Some(t) => matches!(t, Task::Sleep { .. }),
        None if life.species_of(c).nocturnal => (8.0..17.0).contains(&hour),
        None => !(6.0..22.0).contains(&hour),
    }
}

/// Most steps one creature takes in a single tick, however long the tick.
const MAX_STEPS_PER_TICK: u32 = 16;

/// A sleeper wakes at a sound this many dB above the faintest it can hear
/// (its species' `hearing`): with a quiet background a person needs a sound
/// 2 dB over the background, a dog one 8 dB under it.
pub const WAKE_OVER: f32 = 12.0;
/// How many cells a creature walks toward a scream or a blast to look.
pub const LOOK_STEPS: i32 = 4;
/// Game seconds a creature woken by a noise lies awake listening before it
/// may go back to sleep.
const LISTEN_SECS: f64 = 20.0;

/// Game seconds spent standing over what it came to see, watching from where
/// it stands, and getting away.
const LINGER_SECS: f64 = 20.0;
const WATCH_SECS: f64 = 10.0;
const RETREAT_SECS: f64 = 20.0;

/// What creature `i`, at `pos`, does about the sounds it heard this tick
/// (`heard`, from `sound::hear` over `sounds`). Its own noises are ignored.
#[allow(clippy::too_many_arguments)]
pub fn react(life: &mut Life, i: usize, world: &World, things: &Things, sounds: &[Sound], heard: &[Heard], pos: Pos, clock: &Clock) {
    let c = &life.creatures[i];
    if !c.alive || c.out || c.mind.control != Control::Ai {
        return;
    }
    let (me, hearing, faction, asleep) = (c.thing, life.species_of(c).hearing, c.mind.faction, c.mind.asleep);
    // A sleeper is used to its own household moving about: their footsteps
    // don't wake it (a stranger's do).
    let familiar = |s: &Sound| asleep && s.kind == SoundKind::Footstep && s.source.and_then(|w| life.get(w)).is_some_and(|o| o.mind.faction == faction);
    // The loudest sound, and the loudest alarming one.
    let (mut loudest, mut alarm): (Option<&Heard>, Option<&Heard>) = (None, None);
    for h in heard {
        let s = &sounds[h.sound];
        if s.source == Some(me) || familiar(s) {
            continue;
        }
        if loudest.map_or(true, |l| h.db_over > l.db_over) {
            loudest = Some(h);
        }
        if matches!(s.kind, SoundKind::Scream | SoundKind::Blast) && alarm.map_or(true, |a| h.db_over > a.db_over) {
            alarm = Some(h);
        }
    }
    let Some(loudest) = loudest else { return };
    let tick = clock.tick;
    let toward = |h: &Heard| Pos::new(pos.x + h.from.0, pos.y + h.from.1, pos.z + h.from.2);
    let m = &mut life.creatures[i].mind;
    if asleep {
        if loudest.db_over - hearing < WAKE_OVER {
            return;
        }
        m.asleep = false;
        m.next_think = 0;
        // Lie awake listening for a while rather than drop straight off again.
        let listen = (LISTEN_SECS / clock.secs_per_tick).ceil().max(1.0) as u64;
        m.goal = Goal::Idle(tick + listen);
        m.next_plan = tick + listen;
        m.path.clear();
        m.heard = Some(toward(loudest));
        life.events.push(LifeEvent::Woke(me));
    }
    let Some(a) = alarm else { return };
    let m = &mut life.creatures[i].mind;
    m.heard = Some(toward(a));
    if matches!(m.goal, Goal::Flee(_) | Goal::Escape | Goal::Attack(_) | Goal::Investigate(_) | Goal::Retreat { .. }) {
        return;
    }
    // A few cells along the way it came from, as far as one can stand.
    let (fx, fy) = (a.from.0 as f32, a.from.1 as f32);
    let len = fx.hypot(fy);
    if len < 1.5 {
        return; // right here: nowhere to go
    }
    let n = LOOK_STEPS.min(len.round() as i32 - 1);
    let spot = (1..=n).rev().map(|k| pos.offset((fx * k as f32 / len).round() as i32, (fy * k as f32 / len).round() as i32, 0)).find(|&q| {
        movement::can_occupy(world, things, q) && !path::hazard(world, q)
    });
    if let Some(q) = spot {
        if m.goal != Goal::Look(q) {
            m.goal = Goal::Look(q);
            m.path.clear();
            m.stuck = 0;
        }
        // Give it time to get there before the next full rethink.
        m.next_plan = tick + PLAN_EVERY;
    }
}

pub(super) fn act(life: &mut Life, i: usize, world: &mut World, things: &mut Things, clock: &Clock, hour: f32) {
    let tick = clock.tick;
    if !life.creatures[i].alive {
        return;
    }
    // Work goes on every tick, whoever is in charge of the creature and
    // however far apart its own turns are; this may also break it off (struck,
    // a need too pressing ...). `&mut World` coerces to the `&World` it takes.
    job::run(life, i, world, things, clock);
    {
        let c = &life.creatures[i];
        if c.out || c.mind.control != Control::Ai {
            return;
        }
    }
    let me = life.creatures[i].thing;
    let Some(pos) = things.get(me).map(|t| t.pos()) else { return };

    // Asleep: wake when disturbed, when hunger or thirst gnaw, or when
    // rested and it is no longer time for bed.
    if life.creatures[i].mind.asleep {
        let bed = bedtime(life, i, hour);
        let c = &mut life.creatures[i];
        let n = &c.needs;
        // (Hunger and thirst only wake it if it might find something.)
        let hungry = n.hunger > 0.85 && tick >= c.mind.no_food_until;
        let thirsty = n.thirst > 0.85 && tick >= c.mind.no_water_until;
        let hot = path::hazard(world, pos) || n.temp > 38.5;
        let wake = c.mind.alarmed || hungry || thirsty || hot || (!bed && n.fatigue < 0.35);
        if !wake {
            return;
        }
        c.mind.asleep = false;
        c.mind.next_think = 0;
        life.events.push(LifeEvent::Woke(me));
    }
    if tick < life.creatures[i].mind.next_act {
        return;
    }

    let seen = look_around(life, i, world, things, pos, clock.daylight().brightness());
    // Keep track of where the ones we resent are.
    for s in &seen {
        if let Some(g) = life.creatures[i].mind.grudges.iter_mut().find(|g| g.who == s.id) {
            g.seen = s.pos;
        }
    }

    let m = &life.creatures[i].mind;
    let replan = m.alarmed || tick >= m.next_think;
    let mut full = tick >= m.next_plan;
    if replan {
        life.creatures[i].mind.next_think = tick + URGENT_EVERY;
        life.creatures[i].mind.alarmed = false;
        match urgent(life, i, world, things, pos, &seen) {
            Some(g) => set_goal(life, i, g, false),
            // The danger has passed.
            None if matches!(life.creatures[i].mind.goal, Goal::Flee(_) | Goal::Escape | Goal::Attack(_)) => {
                let g = plan(life, i, world, things, pos, &seen, tick, hour);
                set_goal(life, i, g, true);
            }
            None => {}
        }
        // With no danger of its own, it has attention for what goes on round it.
        if !matches!(life.creatures[i].mind.goal, Goal::Flee(_) | Goal::Escape | Goal::Attack(_)) && witness(life, i, world, things, pos, clock) {
            full = false;
        }
    }
    // At work it stays where it is. Anything but standing about (danger, a
    // noise to look into) breaks the job off right here; otherwise there is
    // nothing to plan or walk to, and it looks out again in a few ticks (a
    // blow, or a need too pressing, is seen by `job::run` every tick, and
    // breaking a job off lets it think at once).
    job::check_goal(life, i);
    if life.creatures[i].mind.job.is_some() {
        life.creatures[i].mind.next_act = tick + LOOK_UP_EVERY;
        return;
    }
    if full {
        life.creatures[i].mind.next_plan = tick + PLAN_EVERY;
        let g = plan(life, i, world, things, pos, &seen, tick, hour);
        set_goal(life, i, g, false);
    }

    let mut progress = pursue(life, i, world, things, pos, clock);
    if progress != Progress::Continue {
        let g = plan(life, i, world, things, pos, &seen, tick, hour);
        set_goal(life, i, g, true);
        // Start on the new goal now unless it is just to stand about.
        if !matches!(life.creatures[i].mind.goal, Goal::Idle(_)) {
            let pos = things.get(me).map(|t| t.pos()).unwrap_or(pos);
            progress = pursue(life, i, world, things, pos, clock);
        }
    }

    // When to act next. Speed is in m/s (cells are 1 m), so a step takes
    // 1/speed seconds of game time: running is twice as fast as walking and
    // wounds slow it. The time owed is carried in `move_due` (a clock time in
    // seconds) so the fraction of a tick left over is not lost: halving the tick
    // length leaves the real walking speed the same.
    let c = &life.creatures[i];
    let pace = match c.mind.goal {
        Goal::Attack(_) | Goal::Flee(_) | Goal::Escape | Goal::Retreat { .. } => 2.0,
        _ => 1.0,
    };
    let speed = (life.species_of(c).speed * pace * c.caps.moving.max(0.15)).max(0.01) as f64;
    let step_secs = 1.0 / speed;
    let tps = clock.secs_per_tick;
    let now = clock.seconds();
    // `max` drops any idle time: a creature that stood still does not get to
    // "catch up" with a burst of steps.
    let mut due = life.creatures[i].mind.move_due.max(now) + step_secs;
    // A long tick: take further steps while they still fall inside it. (`while`
    // with an extra condition replaces Python's `while ...: ... break`.)
    let mut extra = 0;
    while progress == Progress::Continue && due < now + tps && extra < MAX_STEPS_PER_TICK {
        let before = things.get(me).map(|t| t.pos());
        let at = before.unwrap_or(pos);
        progress = pursue(life, i, world, things, at, clock);
        // Only walking repeats; standing still (an attack, a meal) acts once a tick.
        if things.get(me).map(|t| t.pos()) == before {
            break;
        }
        due += step_secs;
        extra += 1;
    }
    let m = &mut life.creatures[i].mind;
    m.move_due = due;
    // Act again in the tick that contains `due` (so a step is never late by a
    // whole tick; the carried `due` keeps the average speed exact).
    let wait = (((due - now) / tps).floor().max(1.0)) as u64;
    m.next_act = tick + wait;
}

fn set_goal(life: &mut Life, i: usize, g: Goal, force: bool) {
    let m = &mut life.creatures[i].mind;
    if !force && discriminant(&g) == discriminant(&m.goal) {
        return;
    }
    if m.goal != g {
        m.goal = g;
        m.path.clear();
        m.stuck = 0;
    }
}

fn look_around(life: &Life, i: usize, world: &World, things: &Things, pos: Pos, daylight: f32) -> Vec<Seen> {
    let mut out = Vec::new();
    if life.creatures[i].caps.sight <= 0.0 {
        return out;
    }
    let need = life.species_of(&life.creatures[i]).min_light;
    // A closure: a local function that may use the variables around it, like a
    // nested `def` in Python. `mut` because it adds to `out`.
    let mut consider = |j: usize, id: ThingId, p: Pos| {
        // The line of sight before the light: it is cheaper than looking for lamps.
        if j != i && life.creatures[j].alive && p.dist2d(pos) <= SIGHT && (p.z - pos.z).abs() <= 1 && sees(world, things, pos, p) && visible(world, things, daylight, need, pos, p) {
            out.push(Seen { idx: j, id, pos: p, dist: p.dist2d(pos) });
        }
    };
    if life.creatures.len() <= SCAN_UP_TO {
        // Few creatures: going through them all beats searching the squares
        // round about, which also hold every item and piece of furniture.
        for (j, o) in life.creatures.iter().enumerate() {
            if let Some(t) = things.get(o.thing) {
                consider(j, o.thing, t.pos());
            }
        }
    } else {
        // This level and the ones just above and below.
        for dz in -1..=1 {
            for (id, t) in things.near(pos.offset(0, 0, dz), SIGHT) {
                if let Some(&j) = life.index.get(&id) {
                    consider(j, id, t.pos());
                }
            }
        }
    }
    // Nearest first; between equals, the creature added first.
    out.sort_by_key(|s| (s.dist, s.idx));
    out
}

/// Danger and hunting: the goals that can't wait.
fn urgent(life: &mut Life, i: usize, world: &World, _things: &Things, pos: Pos, seen: &[Seen]) -> Option<Goal> {
    // Get out of the fire, or out of the heat when overheating.
    let c = &life.creatures[i];
    let sp = life.species_of(c);
    if let Some(ix) = world.index(pos) {
        if path::hazard(world, pos) || (c.needs.temp > 38.5 && world.temp[ix] > sp.needs.comfort.1) {
            return Some(Goal::Escape);
        }
    }
    let my_name = sp.name.clone();

    // Threats: grudges, predators, things it is wary of. Unconscious ones
    // are no threat.
    let mut danger = 0.0;
    let mut nearest: Option<(Seen, f32)> = None;
    for s in seen {
        let o = &life.creatures[s.idx];
        if o.out {
            continue;
        }
        let osp = life.species_of(o);
        let anger = c.mind.anger_at(s.id);
        let hunted = osp.prey.iter().any(|p| *p == my_name) && s.dist <= 8 && !o.mind.asleep;
        let wary = sp.wary_of.iter().any(|w| *w == osp.name) && s.dist <= 5;
        if anger > 0.1 || hunted || wary {
            danger += strength(life, s.idx);
            if nearest.is_none() {
                nearest = Some((*s, anger));
            }
        }
    }
    if let Some((th, anger)) = nearest {
        let mine = strength(life, i).max(0.1);
        let t = c.temperament;
        let health = c.caps.blood.min(1.0) * c.caps.moving.max(0.2);
        let nerve = t.courage + 0.5 * t.aggression + 0.5 * anger.min(2.0) + 0.3 * health - 0.05 * c.caps.pain - 0.6 * (1.0 - health);
        let odds = danger / mine;
        // Only an angry creature starts a fight; one that is merely wary or
        // hunted keeps its distance.
        return Some(if anger > 0.1 && nerve >= 0.5 * odds { Goal::Attack(th.id) } else { Goal::Flee(th.id) });
    }

    // Hunting.
    if c.needs.hunger > 0.4 && sp.diet.meat && !sp.prey.is_empty() {
        for s in seen {
            let o = &life.creatures[s.idx];
            if sp.prey.iter().any(|p| *p == life.species_of(o).name) {
                let (id, at) = (s.id, s.pos);
                life.creatures[i].mind.resent(id, 0.5, at);
                return Some(Goal::Attack(id));
            }
        }
    }
    None
}

/// Choose what to do next, all things considered.
#[allow(clippy::too_many_arguments)]
fn plan(life: &mut Life, i: usize, world: &World, things: &Things, pos: Pos, seen: &[Seen], tick: u64, hour: f32) -> Goal {
    if let Some(g) = urgent(life, i, world, things, pos, seen) {
        return g;
    }
    let bed = bedtime(life, i, hour);
    let c = &life.creatures[i];
    let n = c.needs.clone();
    let routine = c.mind.routine.now(hour).cloned();
    let home = c.mind.home;

    // Score the needs; try the most pressing first.
    let mut options: Vec<(f32, u8)> = Vec::new();
    if n.thirst > 0.35 && tick >= c.mind.no_water_until {
        options.push((n.thirst * n.thirst * 2.0 + 0.1, 0));
    }
    if n.hunger > 0.35 && tick >= c.mind.no_food_until {
        options.push((n.hunger * n.hunger * 1.6 + 0.1, 1));
    }
    if bed || n.fatigue > 0.75 {
        options.push((if bed { 0.6 + n.fatigue } else { n.fatigue * 1.2 }, 2));
    }
    options.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, what) in options {
        match what {
            0 => match find_water(life, world, things, pos) {
                Some((stand, water)) => return Goal::Drink { stand, water },
                None => life.creatures[i].mind.no_water_until = tick + 300,
            },
            1 => match find_food(life, i, world, things, pos) {
                Some(g) => return g,
                None => life.creatures[i].mind.no_food_until = tick + 300,
            },
            _ => {
                let at = match &routine {
                    Some(Task::Sleep { at }) => *at,
                    _ => None,
                };
                return Goal::Sleep(at);
            }
        }
    }

    // The routine for this hour, or wandering near home.
    match routine {
        Some(Task::Work { at, radius }) => {
            if pos.z != at.z || pos.dist2d(at) > radius {
                Goal::Go(at)
            } else if life.rng.chance(0.6) {
                Goal::Idle(tick + life.rng.range(4, 25) as u64)
            } else {
                let to = pick_spot(world, things, at, radius, &mut life.rng);
                Goal::Go(to.unwrap_or(at))
            }
        }
        Some(Task::Wander { around: c, radius }) => {
            if life.rng.chance(0.4) {
                Goal::Idle(tick + life.rng.range(4, 30) as u64)
            } else {
                Goal::Go(pick_spot(world, things, c, radius, &mut life.rng).unwrap_or(c))
            }
        }
        Some(Task::Stay { at }) => {
            if pos == at {
                Goal::Idle(tick + 20)
            } else {
                Goal::Go(at)
            }
        }
        _ => {
            if life.rng.chance(0.6) {
                Goal::Idle(tick + life.rng.range(10, 60) as u64)
            } else {
                let c = home.unwrap_or(pos);
                Goal::Go(pick_spot(world, things, c, 8, &mut life.rng).unwrap_or(pos))
            }
        }
    }
}

/// A random cell a creature could stand on within `r` of `c`.
fn pick_spot(world: &World, things: &Things, c: Pos, r: i32, rng: &mut crate::rng::Rng) -> Option<Pos> {
    for _ in 0..12 {
        let p = c.offset(rng.range(-r, r + 1), rng.range(-r, r + 1), 0);
        let wet = world.index(p).is_some_and(|i| world.fluid[i] >= movement::SWIM_DEPTH);
        if movement::can_occupy(world, things, p) && !wet && !things.blocks_move(p) && !path::hazard(world, p) {
            return Some(p);
        }
    }
    None
}

fn find_water(life: &Life, world: &World, things: &Things, pos: Pos) -> Option<(Pos, Pos)> {
    let path = path::search(world, things, pos, FORAGE, |p| life.water_near(world, p).is_some(), |_| 0)?;
    let stand = path.first().copied().unwrap_or(pos);
    Some((stand, life.water_near(world, stand)?))
}

fn find_food(life: &Life, i: usize, world: &World, things: &Things, pos: Pos) -> Option<Goal> {
    let c = &life.creatures[i];
    let diet = life.species_of(c).diet;
    let mut spots: HashSet<Pos> = HashSet::new();
    for (_, t) in things.near(pos, 30) {
        if let Some(f) = things.kind_of(t).food {
            if (f.meat && diet.meat) || (!f.meat && diet.plants) {
                spots.insert(t.pos());
            }
        }
    }
    if !spots.is_empty() {
        let near = |p: Pos| (-1..=1).any(|dy| (-1..=1).any(|dx| spots.contains(&p.offset(dx, dy, 0))));
        if let Some(path) = path::search(world, things, pos, FORAGE, near, |_| 0) {
            let stand = path.first().copied().unwrap_or(pos);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let q = stand.offset(dx, dy, 0);
                    if let Some((id, _)) = things.at(q).find(|(_, t)| things.kind_of(t).food.is_some_and(|f| (f.meat && diet.meat) || (!f.meat && diet.plants))) {
                        return Some(Goal::Eat(id));
                    }
                }
            }
        }
    }
    if diet.grazes {
        let grass = |p: Pos| grazable(life, world, p);
        if let Some(path) = path::search(world, things, pos, FORAGE, grass, |_| 0) {
            return Some(Goal::Graze(path.first().copied().unwrap_or(pos)));
        }
    }
    None
}

/// A floor of something grazers eat (grass), here or as the ground below.
fn grazable(life: &Life, world: &World, p: Pos) -> bool {
    let Some(i) = world.index(p) else { return false };
    if world.tile[i] == crate::tile::Tile::Floor && life.grazing.contains(&world.mat[i]) {
        return true;
    }
    world.tile[i] == crate::tile::Tile::Open && p.z > 0 && {
        let b = i - world.layer();
        world.tile[b].is_wall() && life.grazing.contains(&world.mat[b])
    }
}

/// Take one step of the current goal.
fn pursue(life: &mut Life, i: usize, world: &mut World, things: &mut Things, pos: Pos, clock: &Clock) -> Progress {
    let (tick, tps) = (clock.tick, clock.secs_per_tick);
    let me = life.creatures[i].thing;
    let goal = life.creatures[i].mind.goal.clone();
    match goal {
        Goal::Idle(until) => {
            if tick >= until {
                Progress::Done
            } else {
                Progress::Continue
            }
        }
        Goal::Go(to) => walk_to(life, i, world, things, pos, to, 0),
        Goal::Look(to) => match walk_to(life, i, world, things, pos, to, 0) {
            // There: stand and look about until the next full rethink.
            Progress::Done => {
                let m = &mut life.creatures[i].mind;
                m.goal = Goal::Idle(m.next_plan.max(tick + 1));
                Progress::Continue
            }
            p => p,
        },
        Goal::Investigate(at) => match walk_to(life, i, world, things, pos, at, 1) {
            // There: stay a while before getting on with the day.
            Progress::Done => {
                let until = tick + ticks(LINGER_SECS, tps);
                let m = &mut life.creatures[i].mind;
                m.goal = Goal::Idle(until);
                m.next_plan = until;
                Progress::Continue
            }
            p => p,
        },
        Goal::Retreat { from, until } => {
            if tick >= until || from.dist2d(pos) > SIGHT {
                return Progress::Done;
            }
            match step_away(world, things, pos, from) {
                Some((dx, dy)) => {
                    movement::step(world, things, me, dx, dy);
                    Progress::Continue
                }
                // Nowhere further to go: wait it out.
                None => Progress::Continue,
            }
        }
        Goal::Eat(food) => {
            let Some(fp) = things.get(food).map(|t| t.pos()) else { return Progress::Done };
            if fp.z == pos.z && fp.dist2d(pos) <= 1 {
                // There: sit down to the meal. It is a job of the length its
                // size gives (see `chore.rs`), and the food is eaten as it goes.
                let Some(meal) = things.kind_of(things.get(food).unwrap()).food else { return Progress::Failed };
                let job = Job::new(chore::meal(meal.nutrition)).on(Target::Thing(food)).with_chore(Chore::Eat(food));
                begin(life, i, job, world, things, clock)
            } else {
                walk_to(life, i, world, things, pos, fp, 1)
            }
        }
        Goal::Graze(at) => {
            if grazable(life, world, pos) {
                let c = &mut life.creatures[i];
                c.needs.hunger = (c.needs.hunger - 0.03).max(0.0);
                if c.needs.hunger < 0.08 {
                    Progress::Done
                } else {
                    Progress::Continue
                }
            } else {
                walk_to(life, i, world, things, pos, at, 0)
            }
        }
        Goal::Drink { stand, water } => {
            if let Some(w) = life.water_near(world, pos) {
                let _ = water;
                // Drink until it is quenched: a job whose length is the
                // amount of thirst to take off.
                let amount = life.creatures[i].needs.thirst.clamp(0.05, 1.0);
                let job = Job::new(chore::drink(amount)).on(Target::Cell(w)).with_chore(Chore::Drink { water: w, amount });
                begin(life, i, job, world, things, clock)
            } else {
                walk_to(life, i, world, things, pos, stand, 0)
            }
        }
        Goal::Sleep(at) => {
            let arrived = match at {
                None => Progress::Done,
                Some(b) => {
                    let mut p = walk_to(life, i, world, things, pos, b, 0);
                    if things.get(me).is_some_and(|t| t.pos() == b) {
                        p = Progress::Done;
                    }
                    // Someone in the bed, or no way there: sleep where we are.
                    if p == Progress::Continue && pos.dist2d(b) <= 1 && life.creatures[i].mind.stuck > 2 {
                        Progress::Done
                    } else if p == Progress::Failed {
                        Progress::Done
                    } else {
                        p
                    }
                }
            };
            if arrived == Progress::Done && !life.creatures[i].mind.asleep {
                // Lie down; it takes a while to drop off (a job, the longer
                // the less tired it is). If it cannot even start one, it
                // simply falls asleep.
                let job = Job::new(chore::drop_off(life.creatures[i].needs.fatigue)).with_chore(Chore::Sleep);
                if begin(life, i, job, world, things, clock) == Progress::Failed {
                    life.fall_asleep(me);
                }
            }
            Progress::Continue
        }
        Goal::Attack(target) => {
            // A downed foe is left alone, unless it is prey being hunted.
            let hunting = life.get(target).is_some_and(|t| life.species_of(&life.creatures[i]).prey.contains(&life.species_of(t).name));
            let gone = life.get(target).map_or(true, |t| !t.alive || (t.out && !hunting));
            let Some(tp) = things.get(target).map(|t| t.pos()) else { return Progress::Done };
            if gone || tp.dist2d(pos) > SIGHT * 2 {
                return Progress::Done;
            }
            if tp.z == pos.z && tp.dist2d(pos) <= 1 {
                life.attack(things, me, target);
                Progress::Continue
            } else {
                walk_to(life, i, world, things, pos, tp, 1)
            }
        }
        Goal::Flee(from) => {
            let Some(fp) = things.get(from).map(|t| t.pos()) else { return Progress::Done };
            if fp.dist2d(pos) > SIGHT || fp.z != pos.z {
                return Progress::Done;
            }
            match step_away(world, things, pos, fp) {
                Some((dx, dy)) => {
                    movement::step(world, things, me, dx, dy);
                    Progress::Continue
                }
                None => {
                    // Cornered: turn and fight.
                    let c = &mut life.creatures[i];
                    c.mind.resent(from, 0.5, fp);
                    c.mind.goal = Goal::Attack(from);
                    Progress::Continue
                }
            }
        }
        Goal::Escape => {
            // Head for the coolest cell around until it is comfortable again.
            let c = &life.creatures[i];
            let comfy = life.species_of(c).needs.comfort.1;
            let heat = |p: Pos| world.index(p).map_or(f32::MAX, |ix| if world.fire[ix] > 0 { 1000.0 } else { world.temp[ix] });
            if !path::hazard(world, pos) && (c.needs.temp <= 38.0 || heat(pos) <= comfy) {
                return Progress::Done;
            }
            let way = DIRS8
                .iter()
                .filter_map(|&(dx, dy)| movement::destination(world, things, pos, dx, dy).map(|q| (dx, dy, q)))
                .filter(|&(_, _, q)| !things.blocks_move(q))
                .min_by(|a, b| heat(a.2).total_cmp(&heat(b.2)));
            let (dx, dy) = match way {
                Some((dx, dy, q)) if heat(q) < heat(pos) => (dx, dy),
                _ => DIRS8[life.rng.below(8) as usize],
            };
            movement::step(world, things, me, dx, dy);
            Progress::Continue
        }
    }
}

/// Start creature `i` on a chore (a meal, a drink, dropping off to sleep) and
/// count this tick toward it at once, so one that takes no longer than a tick
/// is over in the tick it began, as the old instant meal was. Done if it was
/// over, Continue while it goes on, Failed if it could not begin.
fn begin(life: &mut Life, i: usize, job: Job, world: &mut World, things: &mut Things, clock: &Clock) -> Progress {
    let me = life.creatures[i].thing;
    if life.start_job(me, job, world, things, clock).is_err() {
        return Progress::Failed;
    }
    job::run(life, i, world, things, clock);
    if life.creatures[i].mind.job.is_some() {
        Progress::Continue
    } else {
        Progress::Done
    }
}

/// The step from `pos` that ends furthest from `from`, if any gets further.
fn step_away(world: &World, things: &Things, pos: Pos, from: Pos) -> Option<(i32, i32)> {
    let d2 = |p: Pos| (p.x - from.x).pow(2) + (p.y - from.y).pow(2);
    DIRS8
        .iter()
        .filter_map(|&(dx, dy)| movement::destination(world, things, pos, dx, dy).map(|q| (dx, dy, q)))
        .filter(|&(_, _, q)| !things.blocks_move(q))
        .max_by_key(|&(_, _, q)| d2(q))
        .filter(|&(_, _, q)| d2(q) > d2(pos))
        .map(|(dx, dy, _)| (dx, dy))
}

/// Whole ticks covering `secs` of game time (at least one).
fn ticks(secs: f64, secs_per_tick: f64) -> u64 {
    (secs / secs_per_tick).ceil().max(1.0) as u64
}

/// Look round for happenings creature `i` can see and has not seen before, and
/// start on the most urgent answer the reaction table gives. True if it set a
/// new goal. Its own doings, and the misfortunes of creatures under a quarter
/// of its size (a man pays a dead rat no heed), pass it by.
fn witness(life: &mut Life, i: usize, world: &World, things: &Things, pos: Pos, clock: &Clock) -> bool {
    if !life.stimuli.any() || life.creatures[i].caps.sight <= 0.0 {
        return false;
    }
    let c = &life.creatures[i];
    let sp = life.species_of(c);
    let (me, faction, courage) = (c.thing, c.mind.faction, c.temperament.courage);
    let daylight = clock.daylight().brightness();
    let mut seen: Vec<u32> = Vec::new();
    // The answer chosen so far: what, to which kind of happening, where.
    let mut best: Option<(Response, StimKind, Pos, u32)> = None;
    for s in life.stimuli.near(pos, StimKind::Fire.range()) {
        if c.mind.witnessed.knows(s.id) || s.by == Some(me) || s.to == Some(me) {
            continue;
        }
        let in_reach = s.at.dist2d(pos) <= s.kind.range() && (s.at.z - pos.z).abs() <= 1;
        if !in_reach || !sees(world, things, pos, s.at) || !visible(world, things, daylight, sp.min_light, pos, s.at) {
            continue;
        }
        seen.push(s.id);
        let mut own = false;
        if let Some(to) = s.to {
            let Some(o) = life.get(to) else { continue };
            if life.species_of(o).mass < sp.mass * 0.25 {
                continue;
            }
            own = o.mind.faction == faction;
        }
        let how = stimulus::respond(&life.reactions, s.kind, own, courage);
        // The more urgent answer wins; between equals, the newer happening.
        if how != Response::Ignore && best.map_or(true, |(b, _, _, id)| (how, s.id) > (b, id)) {
            best = Some((how, s.kind, s.at, s.id));
        }
    }
    let tick = clock.tick;
    let m = &mut life.creatures[i].mind;
    for id in seen {
        m.witnessed.remember(id);
    }
    let Some((how, kind, at, _)) = best else { return false };
    // Don't drop a stronger answer already under way for a weaker one.
    let busy = match m.goal {
        Goal::Retreat { .. } => Response::Flee,
        Goal::Investigate(_) => Response::Investigate,
        _ => Response::Ignore,
    };
    if how < busy || (how == Response::Investigate && m.goal == Goal::Investigate(at)) {
        return false;
    }
    let goal = match how {
        Response::Flee => Goal::Retreat { from: at, until: tick + ticks(RETREAT_SECS, clock.secs_per_tick) },
        Response::Investigate => Goal::Investigate(at),
        Response::Look | Response::Ignore => Goal::Idle(tick + ticks(WATCH_SECS, clock.secs_per_tick)),
    };
    m.goal = goal;
    m.heard = Some(at); // turn to face it
    m.path.clear();
    m.stuck = 0;
    m.next_plan = tick + PLAN_EVERY;
    life.events.push(LifeEvent::Reacts { who: me, to: kind, how });
    true
}

/// One step along a route to within `near` of `to`, planning one if needed.
#[allow(clippy::too_many_arguments)]
fn walk_to(life: &mut Life, i: usize, world: &mut World, things: &mut Things, pos: Pos, to: Pos, near: i32) -> Progress {
    if pos.z == to.z && pos.dist2d(to) <= near {
        return Progress::Done;
    }
    let me = life.creatures[i].thing;
    let m = &mut life.creatures[i].mind;
    let fits = m.path.first().is_some_and(|e| e.z == to.z && e.dist2d(to) <= near) && m.path.last().is_some_and(|n| n.dist2d(pos) <= 1 && (n.z - pos.z).abs() <= 1);
    if !fits {
        match path::find(world, things, pos, to, near, path::DEFAULT_BUDGET) {
            Some(p) if !p.is_empty() => m.path = p,
            _ => return Progress::Failed,
        }
    }
    let next = *m.path.last().unwrap();
    let moved = if next.x == pos.x && next.y == pos.y {
        // Stairs.
        movement::climb(world, things, me, next.z > pos.z).is_some()
    } else {
        match movement::step(world, things, me, (next.x - pos.x).signum(), (next.y - pos.y).signum()) {
            Step::Moved(p) => {
                if p != next {
                    m.path.clear(); // landed somewhere else (a ramp); plan again
                }
                true
            }
            Step::OpenedDoor(_) => return Progress::Continue,
            Step::Blocked | Step::Ledge => false,
        }
    };
    if moved {
        if m.path.last() == Some(&next) {
            m.path.pop();
        }
        m.stuck = 0;
        Progress::Continue
    } else {
        m.stuck += 1;
        if m.stuck > 10 {
            m.stuck = 0;
            return Progress::Failed;
        }
        if m.stuck > 3 {
            // Someone in the way: try to step round them.
            m.path.clear();
            let (dx, dy) = DIRS8[life.rng.below(8) as usize];
            movement::step(world, things, me, dx, dy);
        }
        Progress::Continue
    }
}
