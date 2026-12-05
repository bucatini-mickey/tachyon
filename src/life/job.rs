//! Jobs: work that takes time, run tick by tick.
//!
//! Step 6 of `docs/design/SKILLS_AND_TIME.md` (its sections 5.1 and 5.2). A
//! [`TaskSpec`] says what a piece of work is and, through [`task::duration`],
//! how long a given creature takes over it. A [`Job`] is one creature at it:
//! how far it has got as a fraction (`progress`, 0..1), not a stopwatch.
//! [`Life::start_job`] begins one; `run` works it, called by `ai::act` first
//! thing every tick, for the player's creature as much as for AI ones.
//!
//! * **Game seconds, not ticks.** Each call counts the time from where the
//!   last one stopped to the end of the current tick, at one job's worth per
//!   `duration` seconds. So a 0.5 s tick and a 2 s tick finish the same job at
//!   the same game time (to the tick), a tick of an hour is fine, and
//!   `Scene::fast_forward` just runs more ticks.
//! * **Conditions count.** The duration is worked out again from the creature
//!   and the place (hurt, tired, dusk falling, a cold night) at least every
//!   [`RECHECK_SECS`] of game time, so the finish time moves as they do.
//! * **Done** at 1.0: [`LifeEvent::JobDone`]. The engine applies no effect;
//!   the game sees the event and does what the job was for (the plank is
//!   made, the wall is up).
//! * **Broken off** by danger, a need too pressing to work through, a body
//!   that can no longer do it, its target vanishing, or the game calling it
//!   off ([`Life::cancel_job`]): [`LifeEvent::JobInterrupted`] says [`Why`],
//!   and the spec's [`OnBreak`](super::task::OnBreak) rule decides what is
//!   left. The job in the event is the job as it is left (progress already
//!   through the rule), and what is left is remembered in `Mind::unfinished`:
//!   starting the same work again (same spec name and target) carries on from
//!   there.
//!
//! A job may carry a [`Chore`] (eating, drinking, falling asleep: `chore.rs`).
//! Those are the engine's own: it does the effect as the work goes on, sends
//! no `JobDone`, and does not break them off for a need being pressing.
//!
//! An AI creature at work stands still: `ai::act` skips its planning and
//! walking, though it still looks out for danger every few ticks. The game
//! (or, later, a routine of jobs) puts it where the work is before starting.

use super::body::Does;
use super::chore::{self, Chore};
use super::mind::{Control, Goal};
use super::needs::Needs;
use super::task::{self, Cannot, Readings, TaskSpec};
use super::{Creature, Life, LifeEvent};
use crate::clock::{Clock, Span};
use crate::geom::Pos;
use crate::sim::light;
use crate::things::{ThingId, Things};
use crate::world::World;

/// Game seconds between working the duration out afresh while a job runs
/// (sooner is wasted work, later and a wound is felt late). A tick longer
/// than this works it out every tick.
pub const RECHECK_SECS: f64 = 60.0;
/// Hunger, thirst or tiredness this high (what `Needs::words` calls
/// "starving", "dying of thirst", "exhausted") is too much to work through.
pub const CRITICAL: f32 = 0.9;
/// A microsecond of game time: when the end of a job falls this close to the
/// end of a tick it counts as inside it, so adding up thousands of small
/// steps cannot cost a whole extra tick to rounding.
const SLACK_SECS: f64 = 1e-6;

/// What a job is done to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// A thing: the tree, the pot, the food.
    Thing(ThingId),
    /// A cell of the world.
    Cell(Pos),
}

/// One creature at one piece of work.
///
/// Make one with [`Job::new`] and add what it is done to with [`Job::on`]. The
/// private fields are the runner's own bookkeeping, which is why a `Job { .. }`
/// cannot be written out by hand outside this module. The public ones may be
/// read, and `readings` changed while it runs (a second pair of hands, a
/// better tool).
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub spec: TaskSpec,
    pub target: Option<Target>,
    /// What the game says about the work itself: tool, load, helpers, ground
    /// ([`Readings`]). Light and air temperature are read off the world at
    /// the worker's cell every time the duration is worked out.
    pub readings: Readings,
    /// What the engine itself does as the work goes on, for eating, drinking
    /// and falling asleep (see `chore.rs`). None for a game's job, which the
    /// game carries out when it sees `JobDone`.
    pub chore: Option<Chore>,
    /// How far along, 0..1. An `f64`: thousands of tiny steps are added to it,
    /// and rounding in an `f32` could shift the finish by a tick over a long
    /// job.
    pub progress: f64,
    /// The tick it began (the first time, if it was broken off and picked up
    /// again).
    pub started: u64,
    /// Game seconds the whole job takes at the conditions of the last
    /// working-out; 0 until it is started.
    total_secs: f64,
    /// Game time (clock seconds) up to which `progress` is counted.
    counted_to: f64,
    /// Game time when `total_secs` is next worked out afresh.
    rerate_at: f64,
}

impl Job {
    /// A job at `spec` that has not begun, with no target and bare conditions.
    pub fn new(spec: TaskSpec) -> Job {
        Job { spec, target: None, readings: Readings::default(), chore: None, progress: 0.0, started: 0, total_secs: 0.0, counted_to: 0.0, rerate_at: 0.0 }
    }

    /// Builder: what it is done to. `self` is taken by value and handed back,
    /// so calls chain: `Job::new(spec).on(Target::Thing(tree))`.
    pub fn on(mut self, target: Target) -> Job {
        self.target = Some(target);
        self
    }

    /// Builder: make it a chore the engine carries out (see [`Job::chore`]).
    pub fn with_chore(mut self, chore: Chore) -> Job {
        self.chore = Some(chore);
        self
    }

    /// Builder: what the game says about the work (see [`Job::readings`]).
    pub fn with_readings(mut self, readings: Readings) -> Job {
        self.readings = readings;
        self
    }

    /// Time still to go at the present rate. A job that has not been started
    /// has not been rated, so it reads as 0.
    pub fn remaining(&self, clock: &Clock) -> Span {
        clock.span_of_secs((1.0 - self.progress).max(0.0) * self.total_secs)
    }

    /// Work out how long the whole job takes now, from the creature (`who`)
    /// and the place it stands in. Fails if the creature can no longer do it.
    fn rerate(&mut self, life: &Life, who: ThingId, world: &World, things: &Things, clock: &Clock) -> Result<(), Cannot> {
        // `ok_or` turns the `None` of a creature that is gone into an `Err`
        // (a dead creature does no work); `?` then returns it from here.
        let doer = life.doer(who, &self.spec).ok_or(Cannot::Unconscious)?;
        let mut r = Readings { tick: clock.span_of_secs(clock.secs_per_tick), ..self.readings };
        if let Some(pos) = things.get(who).map(|t| t.pos()) {
            if let Some(ix) = world.index(pos) {
                r.temp = world.temp[ix];
            }
            // Only work that needs eyes minds the light, and reading it costs.
            if self.spec.needs.has(Does::SEE) {
                r.light = light::light_level(world, things, clock.daylight().brightness(), pos);
            }
        }
        let span = task::duration(&self.spec, &doer, &r)?;
        self.total_secs = (span.as_days() * clock.day_secs).max(1e-9);
        self.rerate_at = self.counted_to + RECHECK_SECS;
        Ok(())
    }
}

/// Why a job was broken off, for the game to word.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// Struck, blasted, burned, or something to fight or flee from: the
    /// creature's `alarmed` flag, or the AI turning to meet a threat.
    Danger,
    /// Something else took its attention: a noise to look into, something
    /// to go and see.
    Distracted,
    /// Starving ([`CRITICAL`] hunger).
    Hungry,
    /// Dying of thirst.
    Thirsty,
    /// Worn out.
    Exhausted,
    /// The body can no longer do it: knocked out, a hand ruined.
    Unable(Cannot),
    /// Fell asleep. The AI never sends a working creature to bed, so this is
    /// the game's doing (a player's creature, say).
    Asleep,
    /// The thing it was working on is gone.
    TargetGone,
    /// The game or the player called it off ([`Life::cancel_job`]).
    Cancelled,
    /// It died.
    Died,
}

impl Why {
    /// A few words for a sentence: "in danger", "too hungry".
    pub fn describe(&self) -> &'static str {
        match self {
            Why::Danger => "in danger",
            Why::Distracted => "distracted",
            Why::Hungry => "too hungry",
            Why::Thirsty => "too thirsty",
            Why::Exhausted => "worn out",
            Why::Unable(Cannot::Unconscious) => "knocked out",
            Why::Unable(_) => "too hurt to go on",
            Why::Asleep => "asleep",
            Why::TargetGone => "it is gone",
            Why::Cancelled => "called off",
            Why::Died => "dead",
        }
    }
}

/// Why [`Life::start_job`] would not begin a job.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refused {
    /// No such creature, or it is dead.
    Gone,
    /// It is asleep (wake it first).
    Asleep,
    /// It is at a job already (finish it or [`Life::cancel_job`] it first).
    Busy,
    /// A need is already too pressing to start work ([`Why::Hungry`],
    /// `Thirsty` or `Exhausted`).
    Pressing(Why),
    /// It cannot do this work at all: no hands, untrained, knocked out ...
    Cannot(Cannot),
}

impl Life {
    /// Set creature `who` to work at `job`. On success the answer is how long
    /// the job has to go at present (the whole of it, or what is left if it
    /// picks up work it broke off), for "about 2 h 40 min" on a screen.
    ///
    /// `job` is a [`Job`], or the `Box<Job>` of an event (`job.clone()`): the
    /// parameter type means "anything that converts into a `Box<Job>`", and a
    /// `Job` does, by being boxed.
    ///
    /// An AI creature is told to stand about (`Goal::Idle`) and work; put it
    /// where the work is first. A player's creature keeps whatever the game
    /// does with it, and the game must call [`Life::cancel_job`] if the player
    /// walks away.
    pub fn start_job(&mut self, who: ThingId, job: impl Into<Box<Job>>, world: &World, things: &Things, clock: &Clock) -> Result<Span, Refused> {
        let mut job: Box<Job> = job.into();
        let i = *self.index.get(&who).ok_or(Refused::Gone)?;
        let c = &self.creatures[i];
        if !c.alive {
            return Err(Refused::Gone);
        }
        if c.mind.asleep {
            return Err(Refused::Asleep);
        }
        if c.mind.job.is_some() {
            return Err(Refused::Busy);
        }
        if let Some(why) = pressing(&c.needs, job.chore.is_some()) {
            return Err(Refused::Pressing(why));
        }
        job.started = clock.tick;
        job.counted_to = clock.seconds();
        job.rerate(self, who, world, things, clock).map_err(Refused::Cannot)?;

        let c = &mut self.creatures[i];
        // If this is the work it broke off, pick it up where it was left (a
        // job that comes with progress of its own, say one the game kept from
        // the event, is taken as it is). Either way the note is spent.
        if let Some(old) = c.mind.unfinished.take() {
            if old.spec.name == job.spec.name && old.target == job.target {
                job.started = old.started;
                if job.progress == 0.0 {
                    job.progress = old.progress;
                }
            } else {
                c.mind.unfinished = Some(old);
            }
        }
        let left = job.remaining(clock);
        c.mind.job = Some(job);
        c.mind.next_act = 0; // look about at once
        if c.mind.control == Control::Ai {
            c.mind.goal = Goal::Idle(0);
            c.mind.path.clear();
            c.mind.stuck = 0;
        } else {
            // Nothing reads a player's alarm but this (see `run`); one left
            // over from an old fight must not break the new job.
            c.mind.alarmed = false;
        }
        Ok(left)
    }

    /// Call `who`'s job off, as the player or the game decides: the same as
    /// being interrupted, with [`Why::Cancelled`] (the spec's `on_break` rule
    /// still says what is kept). False if it had no job.
    pub fn cancel_job(&mut self, who: ThingId) -> bool {
        match self.index.get(&who) {
            Some(&i) if self.creatures[i].mind.job.is_some() => {
                break_off(self, i, Why::Cancelled);
                true
            }
            _ => false,
        }
    }
}

/// Work creature `i`'s job up to the end of this tick, or break it off. Called
/// by `ai::act` before its own pacing, so a creature that only takes a step
/// every few ticks still works every tick.
pub(super) fn run(life: &mut Life, i: usize, world: &mut World, things: &mut Things, clock: &Clock) {
    if life.creatures[i].mind.job.is_none() {
        return;
    }
    if let Some(why) = stop(&life.creatures[i], things) {
        let m = &mut life.creatures[i].mind;
        if why == Why::Danger && m.control == Control::Player {
            // An AI creature's alarm is cleared when it next thinks; a
            // player's is never read, so clear it here or it breaks the next job.
            m.alarmed = false;
        }
        break_off(life, i, why);
        return;
    }
    // `take` moves the job out of the mind (leaving `None`) so that `life` can
    // be borrowed to read the creature while the job is worked; it goes back
    // below unless it is done. (`&mut job` is a `&mut Box<Job>`; Rust sees
    // through the box where a `&mut Job` is wanted.)
    let Some(mut job) = life.creatures[i].mind.job.take() else { return };
    let who = life.creatures[i].thing;
    let before = job.progress;
    match work(&mut job, life, who, world, things, clock) {
        Ok(done) => {
            // A chore's effect comes a little at a time; if it cannot be
            // done any more (the food was taken, the water is gone) the job
            // is over.
            let step = job.progress - before;
            if let Some(chore) = job.chore.filter(|_| step > 0.0 || done) {
                if !chore::apply(life, world, things, who, chore, step, done) {
                    life.creatures[i].mind.job = Some(job);
                    break_off(life, i, Why::TargetGone);
                    return;
                }
            }
            if !done {
                life.creatures[i].mind.job = Some(job);
            } else {
                life.creatures[i].mind.next_act = 0; // free again: think at once
                if job.chore.is_none() {
                    life.events.push(LifeEvent::JobDone { who, job });
                }
            }
        }
        Err(cannot) => {
            life.creatures[i].mind.job = Some(job);
            break_off(life, i, Why::Unable(cannot));
        }
    }
}

/// Count `job` up to the end of the tick `clock` is at. True when it is done.
fn work(job: &mut Job, life: &Life, who: ThingId, world: &World, things: &Things, clock: &Clock) -> Result<bool, Cannot> {
    let until = clock.seconds() + clock.secs_per_tick;
    if job.counted_to >= job.rerate_at {
        job.rerate(life, who, world, things, clock)?;
    }
    let left = until - job.counted_to;
    if left <= 0.0 {
        return Ok(false);
    }
    let need = (1.0 - job.progress) * job.total_secs;
    if need <= left + SLACK_SECS {
        job.progress = 1.0;
        job.counted_to += need;
        Ok(true)
    } else {
        job.progress += left / job.total_secs;
        job.counted_to = until;
        Ok(false)
    }
}

/// Is there a reason the job cannot go on this tick? Cheap checks only; the
/// duration (and so whether the body can still do it) is read every
/// [`RECHECK_SECS`] in `work`.
fn stop(c: &Creature, things: &Things) -> Option<Why> {
    let job = c.mind.job.as_ref()?;
    if c.out {
        return Some(Why::Unable(Cannot::Unconscious));
    }
    if c.mind.asleep {
        return Some(Why::Asleep);
    }
    if c.mind.alarmed {
        return Some(Why::Danger);
    }
    // Only an AI creature has a goal that can draw it away (a player's is unused).
    if c.mind.control == Control::Ai {
        if let Some(why) = drawn_off(&c.mind.goal) {
            return Some(why);
        }
    }
    if let Some(why) = pressing(&c.needs, job.chore.is_some()) {
        return Some(why);
    }
    if let Some(Target::Thing(t)) = job.target {
        if things.get(t).is_none() {
            return Some(Why::TargetGone);
        }
    }
    None
}

/// A need too pressing to work through, if any: thirst first, as the AI does.
/// A chore is how a need is met, so for one nothing is too pressing.
fn pressing(n: &Needs, chore: bool) -> Option<Why> {
    if chore {
        None
    } else if n.thirst >= CRITICAL {
        Some(Why::Thirsty)
    } else if n.hunger >= CRITICAL {
        Some(Why::Hungry)
    } else if n.fatigue >= CRITICAL {
        Some(Why::Exhausted)
    } else {
        None
    }
}

/// Has this goal drawn its creature away from work? Standing about has not;
/// meeting a threat is danger, anything else (a walk, a meal, a look at the
/// noise) is a distraction.
fn drawn_off(goal: &Goal) -> Option<Why> {
    match goal {
        Goal::Idle(_) => None,
        Goal::Attack(_) | Goal::Flee(_) | Goal::Escape | Goal::Retreat { .. } => Some(Why::Danger),
        _ => Some(Why::Distracted),
    }
}

/// `ai::act` calls this once it has settled what the creature does this
/// tick: if that is anything but standing about, the work is over.
pub(super) fn check_goal(life: &mut Life, i: usize) {
    let c = &life.creatures[i];
    if c.mind.job.is_none() {
        return;
    }
    if let Some(why) = drawn_off(&c.mind.goal) {
        break_off(life, i, why);
    }
}

/// Break creature `i`'s job off.
fn break_off(life: &mut Life, i: usize, why: Why) {
    // Destructuring borrows two different fields of `life` at once, which
    // `life.creatures[i]` and `life.events` written out separately would not
    // let through a method call.
    let Life { creatures, events, .. } = life;
    interrupt(&mut creatures[i], events, why);
}

/// Apply the spec's rule on what is kept (all of the progress, none of it, or
/// some), then say so in an event. The job the event holds is the job as it is
/// left, so it can be started again as it is; if any progress is left it is
/// also remembered in `Mind::unfinished`.
pub(super) fn interrupt(c: &mut Creature, events: &mut Vec<LifeEvent>, why: Why) {
    let Some(mut job) = c.mind.job.take() else { return };
    c.mind.next_act = 0; // free again: think about what to do at once
    job.progress = job.spec.on_break.kept(job.progress);
    events.push(LifeEvent::JobInterrupted { who: c.thing, job: job.clone(), why });
    if job.progress > 0.0 {
        c.mind.unfinished = Some(job);
    }
}
