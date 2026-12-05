//! Task time: one formula for how long any piece of work takes.
//!
//! Step 5 of `docs/design/SKILLS_AND_TIME.md` (its section 4). The work is
//! described once, as data ([`TaskSpec`]); who does it is a handful of numbers
//! ([`Doer`], which [`Life::doer`] reads off a creature); the situation is
//! another handful ([`Readings`]: light, air, ground, tool, load, helpers),
//! which the game reads from the world and passes in. [`duration`] turns the
//! three into a [`Span`]:
//!
//! ```text
//! one worker = base x skill x body x load x place x station   kept within 0.25x .. 8x of base
//! duration   = one worker x hands^-0.8 (shared work only)    and never under one tick
//! ```
//!
//! It is pure: it reads no world and changes nothing. The player's "chop
//! wood" and a woodcutter's are the same call, an estimate shown before
//! starting is the same call again, and it is easy to test. The job runner
//! (`job.rs`, step 6) calls it again every game minute while the work goes
//! on, so tiredness, a wound or dusk change the finish time. Physique and
//! strength join with the Attributes step, after this one.

use super::body::{Capacities, Does};
use super::needs::NeedRates;
use super::{Life, SkillId};
use crate::clock::{Clock, Span};
use crate::things::ThingId;

/// One worker's time stays between these multiples of `base`, so one bad day
/// cannot turn a 20 minute job into a week, nor every bonus at once into a
/// minute.
pub const FASTEST: f32 = 0.25;
pub const SLOWEST: f32 = 8.0;
/// `n` equally good workers sharing the same work take `n^-SHARED` of the
/// time: two are about 1.7x as fast as one, ten about 6x.
pub const SHARED: f32 = 0.8;
/// Doing another station's job, in his way (the 1.2 of Broadside's gun drill).
pub const STAND_IN: f32 = 1.2;
/// A needed capacity (the hands, the eyes) below this is too far gone to work
/// with at all.
const MIN_ABLE: f32 = 0.1;
/// Consciousness below which a creature collapses (the same 0.2 as
/// `Life::step`).
const AWAKE: f32 = 0.2;

/// A kind of work, described once as data.
///
/// `base` is the time the standard worker takes: skill 0.6 ("skilled" on the
/// 0..1 scale), rested, unhurt, alone, in daylight and comfortable air, with
/// an ordinary tool and the reference load. Everything else is a multiplier
/// on it.
///
/// Make one with [`TaskSpec::new`] and change only what differs with Rust's
/// "struct update" syntax: `TaskSpec { effort: 0.8, ..TaskSpec::new("chop
/// wood", Span::minutes(20.0)) }` takes every field not named from the value
/// after the `..` (much like `dataclasses.replace` in Python).
#[derive(Clone, Debug, PartialEq)]
pub struct TaskSpec {
    pub name: String,
    pub base: Span,
    /// The skill it uses. With none, skill does not matter.
    pub skill: Option<SkillId>,
    /// How much skill matters here, as a share of the skill's own spread
    /// (`SkillDef::spread`): 1 (the default) as the skill says, 0 not at all.
    pub spread: f32,
    /// Proficiency needed to try at all. 0 (the default) lets the untrained
    /// attempt it, slowly; set it for the few tasks where not knowing how
    /// means you cannot (surgery, spellcasting, navigation). Ignored when
    /// there is no `skill`.
    pub min_skill: f32,
    /// What the body must do: `Does::GRASP` for handwork, `STAND` for work on
    /// foot, `SEE` for fine work, `THINK` for headwork (combine with `|`). A
    /// body without the parts cannot do it (a dog cannot chop wood); hurt
    /// parts make it slower.
    pub needs: Does,
    /// 0 deft .. 1 heavy: how hard tiredness and heat bear on it.
    pub effort: f32,
    /// What it moves or lifts, if the weight matters.
    pub load: Option<Load>,
    /// Whether more hands help, and how.
    pub team: Team,
    /// What happens to the work done so far if the job is broken off (struck,
    /// too hungry to go on, called off): kept, lost, or partly lost. Read by
    /// the job runner, not by [`duration`].
    pub on_break: OnBreak,
}

impl TaskSpec {
    /// A task with the defaults: no skill, spread 1, anyone may try, no
    /// particular body part, effort 0.5, no load, done alone, progress kept
    /// if broken off.
    pub fn new(name: &str, base: Span) -> TaskSpec {
        TaskSpec {
            name: name.into(),
            base,
            skill: None,
            spread: 1.0,
            min_skill: 0.0,
            needs: Does::NOTHING,
            effort: 0.5,
            load: None,
            team: Team::Solo,
            on_break: OnBreak::Keep,
        }
    }
}

/// What breaking a job off does to the work done so far (section 5.2 of the
/// design note). Every [`TaskSpec`] says which.
///
/// Like `Team`, this is an enum whose variants may carry data: `Rewind` holds
/// the share that is lost. Python enums cannot do that; here a value is
/// exactly one variant and `match` makes you handle each.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum OnBreak {
    /// What was done stays done: building, mending, eating a meal. The
    /// creature remembers it (`Mind::unfinished`) and, starting the same work
    /// again, carries on from there.
    #[default]
    Keep,
    /// All of it is lost: frying (spoiled), a delicate pour. Starting again
    /// starts at nothing.
    Lose,
    /// This share (0..1) of what was done is lost, the rest stays: dough that
    /// must be worked again from partway back, a dye bath that must be
    /// reheated. `Rewind(1.0)` is `Lose`, `Rewind(0.0)` is `Keep`.
    Rewind(f32),
}

impl OnBreak {
    /// The progress (0..1) that is left after a break at `progress`.
    pub fn kept(self, progress: f64) -> f64 {
        match self {
            OnBreak::Keep => progress,
            OnBreak::Lose => 0.0,
            OnBreak::Rewind(lost) => progress * (1.0 - f64::from(unit(lost))),
        }
    }
}

/// The weight side of a task: time grows as `(mass / reference)^k`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Load {
    /// kg the base time is written for.
    pub reference: f32,
    /// How steeply time follows the mass: 1 = twice the mass, twice the
    /// time; 0.4 = Broadside's round shot (a ball twice as heavy, 1.3x).
    pub k: f32,
}

/// How extra hands change a task.
///
/// `#[derive(Default)]` on an enum needs one variant marked `#[default]`;
/// that is what `Team::default()` gives.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Team {
    /// One pair of hands at a time; more people do not make it faster
    /// (writing a letter, laying a gun).
    #[default]
    Solo,
    /// Everyone does the same work side by side (felling, hauling, digging):
    /// [`Readings::hands`] equally good workers take `hands^-0.8` of the time.
    Shared,
    /// One role's job in a crew whose roles differ, like the numbered
    /// stations of a gun crew (captain, rammer, loader, tackle). The holder of
    /// `station` does it at 1x; anyone else stands in at `stand_in` times. A
    /// crew's drill is then a list of these, one per step, each worked out
    /// for the man who does it, and a job everyone hauls on passes each man's
    /// share of the weight as `Readings::mass`.
    Station { station: usize, stand_in: f32 },
}

impl Team {
    /// A station's job, with the usual stand-in cost ([`STAND_IN`]).
    pub fn station(station: usize) -> Team {
        Team::Station { station, stand_in: STAND_IN }
    }
}

/// Who is doing the work, as plain numbers. [`Life::doer`] fills one in from
/// a creature; tests and games can also write one directly.
/// `Doer::default()` is the standard worker `TaskSpec::base` is written for.
#[derive(Clone, Copy, Debug)]
pub struct Doer {
    /// Proficiency 0..1 in the task's skill.
    pub skill: f32,
    /// That skill's own mastery spread (`SkillDef::spread`, default 1.0).
    pub spread: f32,
    /// Tiredness 0..1 (`Needs::fatigue`).
    pub fatigue: f32,
    /// What the body can do, from its wounds alone (`Body::capacities`). Not
    /// `Creature::caps`: that has the needs folded in already and would count
    /// hunger twice.
    pub caps: Capacities,
    /// How its needs weigh on it (`Needs::factor()`): 1 when fed, watered,
    /// rested enough and warm.
    pub needs_factor: f32,
    /// What its kind of body has parts for: every `Does` of its body plan.
    pub has: Does,
    /// Air temperatures it works comfortably in, C (its species'
    /// `NeedRates::comfort`).
    pub comfort: (f32, f32),
    /// 0 dry .. 1 soaked (`Needs::wet`): the wet feel the cold more.
    pub wet: f32,
}

impl Default for Doer {
    fn default() -> Doer {
        Doer {
            skill: 0.6,
            spread: 1.0,
            fatigue: 0.0,
            caps: Capacities { conscious: 1.0, moving: 1.0, grasp: 1.0, sight: 1.0, breathing: 1.0, pumping: 1.0, biting: 1.0, pain: 0.0, blood: 1.0 },
            needs_factor: 1.0,
            has: Does(u16::MAX), // every flag: a whole body
            comfort: NeedRates::default().comfort,
            wet: 0.0,
        }
    }
}

/// The situation, as plain numbers the game reads from the world and passes
/// in, so [`duration`] needs no world. [`Readings::new`] gives bare
/// conditions; change what differs: `Readings { light: 0.2, ..Readings::new(&clock) }`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Readings {
    /// One tick of the game's clock: the least time anything takes.
    pub tick: Span,
    /// Light on the work, 0 dark .. 1 daylight. Only work that needs `SEE`
    /// minds it.
    pub light: f32,
    /// Air temperature at the work, C.
    pub temp: f32,
    /// Time multiplier from the ground, for work that needs `STAND`: road
    /// 0.8, grass 1, mud 1.4, swimming 3.
    pub footing: f32,
    /// Time multiplier from the tool: a sharp axe 0.8, a blunt one 1.3; 1 for
    /// an ordinary tool, or when none is needed.
    pub tool: f32,
    /// kg actually moved or lifted, for a task with a [`Load`]; None means
    /// the reference load.
    pub mass: Option<f32>,
    /// Workers on a [`Team::Shared`] task, the doer included.
    pub hands: u32,
    /// The doer's own station, for a [`Team::Station`] task (None: it has
    /// none, so it is standing in).
    pub station: Option<usize>,
}

impl Readings {
    /// Bare conditions on this game's clock: daylight, 20 C, firm ground, an
    /// ordinary tool, the reference load, working alone.
    pub fn new(clock: &Clock) -> Readings {
        Readings { tick: clock.span_of_secs(clock.secs_per_tick), ..Readings::default() }
    }
}

/// The same bare conditions with no clock to ask: the tick is zero, so no
/// floor is put under a duration. A [`Job`](super::job::Job) starts from this
/// and gets the real tick when it runs.
impl Default for Readings {
    fn default() -> Readings {
        Readings { tick: Span::default(), light: 1.0, temp: 20.0, footing: 1.0, tool: 1.0, mass: None, hands: 1, station: None }
    }
}

/// Why a task cannot be done at all, rather than slowly.
///
/// An enum whose variants carry data is a "tagged union": a value is exactly
/// one of these, with that variant's fields (`Untrained` has two, `Lacks` one
/// unnamed). The game `match`es on it to word the refusal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cannot {
    /// Its kind of body has no parts for these needs (a dog has no hands to
    /// chop wood with).
    Lacks(Does),
    /// Below the task's `min_skill`: "you don't know how".
    Untrained { need: f32, has: f32 },
    /// Out cold, or nearly.
    Unconscious,
    /// The parts for these needs are too badly hurt to use.
    TooHurt(Does),
}

/// How long `doer` takes over `spec` in the situation `r`, or why it cannot
/// do it at all.
///
/// `Result` is Rust's "an answer or a reason why not": `Ok(span)` or
/// `Err(Cannot::...)`. It does the job of raising an exception in Python,
/// except the caller cannot forget it: they `match` on it, or write `?` to
/// pass the error on up.
pub fn duration(spec: &TaskSpec, doer: &Doer, r: &Readings) -> Result<Span, Cannot> {
    // Can it be done at all? `.0` is the bits inside the `Does` newtype;
    // `!` flips them, so this keeps the needs the body has no parts for.
    let lacks = Does(spec.needs.0 & !doer.has.0);
    if lacks != Does::NOTHING {
        return Err(Cannot::Lacks(lacks));
    }
    let p = unit(doer.skill);
    if spec.skill.is_some() && p < spec.min_skill {
        return Err(Cannot::Untrained { need: spec.min_skill, has: p });
    }
    if doer.caps.conscious * doer.needs_factor < AWAKE {
        return Err(Cannot::Unconscious);
    }
    let hurt = too_hurt(&doer.caps, spec.needs);
    if hurt != Does::NOTHING {
        return Err(Cannot::TooHurt(hurt));
    }

    let effort = unit(spec.effort);
    // skill_mult = 1 + spread x (0.6 - p). Both spreads at 1 give Broadside's
    // 0.6 + (1 - p): 1.6x untrained, 1x at 0.6, 0.6x a master. Kept above 0.1
    // so a spread over 2.5 cannot make a master take no time, or less.
    let skill = match spec.skill {
        Some(_) => (1.0 + (spec.spread * doer.spread).max(0.0) * (0.6 - p)).max(0.1),
        None => 1.0,
    };
    // body_mult: tiredness (heavy work feels it most, as in Broadside's
    // drill), then what the wounds and the needs leave of the body.
    let tired = 1.0 + 0.6 * unit(doer.fatigue) * (0.3 + effort);
    let body = tired / (able(&doer.caps, spec.needs) * doer.needs_factor);
    // load_mult. `match` on a pair of Options takes the first arm that fits;
    // `if` after a pattern is an extra condition (a "guard").
    let load = match (spec.load, r.mass) {
        (Some(l), Some(m)) if l.reference > 0.0 && m >= 0.0 => (m / l.reference).powf(l.k),
        _ => 1.0,
    };
    // help_mult, first part: standing in at another man's station is this
    // worker's own slowness, so it sits inside the clamp.
    let stand_in = match spec.team {
        Team::Station { station, stand_in } if r.station != Some(station) => positive(stand_in),
        _ => 1.0,
    };
    let one = skill * body * load * place(spec, doer, r, effort) * stand_in;
    let one = if one.is_nan() { 1.0 } else { one.clamp(FASTEST, SLOWEST) };
    // help_mult, second part: more hands on shared work divide the clamped
    // time, so ten people really do raise a barn about 6x faster.
    let hands = match spec.team {
        Team::Shared => (r.hands.max(1) as f32).powf(-SHARED),
        _ => 1.0,
    };
    let t = spec.base * f64::from(one * hands);
    Ok(if t < r.tick { r.tick } else { t })
}

/// place_mult: the tool; light, for work that needs eyes; footing, for work
/// on foot; and the air, too cold or (for heavy work) too hot.
fn place(spec: &TaskSpec, doer: &Doer, r: &Readings, effort: f32) -> f32 {
    let mut m = positive(r.tool);
    if spec.needs.has(Does::SEE) {
        // Flat while the light is fair, steep in the dark: 1.25x at dusk
        // (0.5), about 1.7x by a candle (0.3), 3x in the dark.
        m *= 1.0 + 2.0 * (1.0 - unit(r.light)).powi(3);
    }
    if spec.needs.has(Does::STAND) {
        m *= positive(r.footing);
    }
    // Wet skin feels the air 8 C colder, as `Needs::step` has it.
    let feels = r.temp - 8.0 * unit(doer.wet);
    let (lo, hi) = doer.comfort;
    let cold = 0.02 * (lo - feels).max(0.0); // stiff, numb fingers: 2% a degree
    let hot = 0.03 * (feels - hi).max(0.0) * (0.3 + effort); // up to 4% a degree for heavy work
    m * (1.0 + cold + hot)
}

/// Each capacity a task can call on by a `Does` flag. (`LIMB` and `VITAL`
/// describe parts, not work, so they have none.)
fn capacities(c: &Capacities) -> [(Does, f32); 7] {
    [
        (Does::THINK, c.conscious),
        (Does::PUMP, c.pumping),
        (Does::BREATHE, c.breathing),
        (Does::STAND, c.moving),
        (Does::GRASP, c.grasp),
        (Does::SEE, c.sight),
        (Does::BITE, c.biting),
    ]
}

/// How fit the body is for work that needs `needs`: the weakest capacity it
/// calls on (hands and eyes: the worse of the two), or plain consciousness
/// if it names none.
fn able(c: &Capacities, needs: Does) -> f32 {
    capacities(c).into_iter().filter(|&(d, _)| needs.has(d)).map(|(_, v)| v).reduce(f32::min).unwrap_or(c.conscious)
}

/// The needs whose capacity is too low to work with.
fn too_hurt(c: &Capacities, needs: Does) -> Does {
    capacities(c).into_iter().filter(|&(d, v)| needs.has(d) && v < MIN_ABLE).fold(Does::NOTHING, |all, (d, _)| all | d)
}

/// Clamped to 0..1; NaN counts as 0.
fn unit(x: f32) -> f32 {
    if x.is_nan() {
        0.0
    } else {
        x.clamp(0.0, 1.0)
    }
}

/// A multiplier that must be above 0: anything else (0, negative, NaN) is
/// taken as 1, no effect.
fn positive(x: f32) -> f32 {
    if x > 0.0 {
        x
    } else {
        1.0
    }
}

// A type can have several `impl` blocks, even in different files of the same
// crate; this one adds `doer` to `Life`.
impl Life {
    /// The numbers [`duration`] needs about creature `who` doing `spec`.
    /// None if there is no such creature, or it is dead.
    pub fn doer(&self, who: ThingId, spec: &TaskSpec) -> Option<Doer> {
        // `?` on an Option returns None from the whole function when it is None.
        let c = self.get(who).filter(|c| c.alive)?;
        let sp = self.species_of(c);
        let (skill, spread) = match spec.skill {
            Some(id) => (c.skill(id), self.skill_def(id).map_or(1.0, |d| d.spread)),
            None => (0.0, 1.0),
        };
        Some(Doer {
            skill,
            spread,
            fatigue: c.needs.fatigue,
            caps: c.body.capacities(&sp.plan),
            needs_factor: c.needs.factor(),
            has: sp.plan.parts.iter().fold(Does::NOTHING, |all, part| all | part.does),
            comfort: sp.needs.comfort,
            wet: c.needs.wet,
        })
    }
}
