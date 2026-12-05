//! Chores: eating, drinking and falling asleep as jobs.
//!
//! Step 7 of `docs/design/SKILLS_AND_TIME.md`. `Goal::Eat`, `Goal::Drink` and
//! `Goal::Sleep` no longer act at once: when the creature is there it starts a
//! [`Job`](super::job::Job) first, and the job's length comes from the same
//! [`task::duration`](super::task::duration) as any other work, with a reading
//! of how big the thing is:
//!
//! * a meal's size is the food's nutrition: a snack takes seconds, a big meal
//!   tens of minutes ([`meal`]);
//! * a drink's amount is the thirst it takes off ([`drink`]);
//! * falling asleep takes longer the less tired it is ([`drop_off`]).
//!
//! Times are fractions of a day ([`Span`]), so a shorter day (`Clock::day_secs`)
//! shortens a meal with it.
//!
//! A game's job is only announced (`JobDone`) and the game does what it was
//! for. A chore is the engine's own, so the engine does the effect: the job
//! carries a [`Chore`] and the runner (`job::run`) calls [`apply`] for the
//! share of the work done each tick. Eating takes the meal bite by bite
//! ([`Life::eat_share`]) and drinking sip by sip ([`Life::drink_share`]), so a
//! meal broken off keeps what was eaten so far and the food stays for the
//! rest; the last bite is [`Life::eat`] itself (it despawns the food and says
//! `Ate`). Falling asleep has its effect only at the end ([`Life::fall_asleep`]).
//!
//! Chores are the way a need is met, so [`job::run`](super::job) does not
//! break them off for a need being pressing (a starving creature may finish
//! its meal). Danger, a distraction or a vanished target still do, with a
//! `JobInterrupted` event; no `JobDone` is sent for a chore, its own event
//! (`Ate`, `Drank`, `FellAsleep`) says it is over.

use super::task::{OnBreak, TaskSpec};
use super::Life;
use crate::clock::Span;
use crate::geom::Pos;
use crate::things::{ThingId, Things};
use crate::world::World;

/// Minutes to eat a meal of nutrition 1 (starving to full); smaller ones take
/// less than in proportion (see [`meal`]).
pub const MEAL_MINUTES: f64 = 45.0;
/// How much faster than linear a meal grows with its size: a snack (0.05) is
/// about half a minute, an ordinary meal (0.3) 7 minutes, a feast (0.6) 20.
pub const MEAL_CURVE: f64 = 1.5;
/// Minutes to drink enough to take 1.0 off thirst (a good draught of 0.35 is
/// one minute).
pub const DRINK_MINUTES: f64 = 1.0 / 0.35;
/// Minutes to drop off when worn out (fatigue 1) and when not tired at all
/// (before the tiredness term of `task::duration`, which adds up to a fifth).
pub const DROP_OFF_MINUTES: (f64, f64) = (2.0, 12.0);

/// What a chore does, which the engine carries out as the job goes on.
///
/// An enum whose variants carry data (`Eat` holds the food, `Drink` the water
/// and the amount, `Sleep` nothing): a value is exactly one of them, and
/// `match` makes the code handle each, as in [`apply`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Chore {
    /// Eat this food.
    Eat(ThingId),
    /// Drink from the liquid at `water`, `amount` of thirst in all.
    Drink { water: Pos, amount: f32 },
    /// Lie down and fall asleep.
    Sleep,
}

/// Eating a meal of this nutrition: seconds for a morsel, tens of minutes for
/// a feast. Broken off, what is eaten stays eaten (`OnBreak::Keep`).
pub fn meal(nutrition: f32) -> TaskSpec {
    // `powf` is x to the power y (Python's `x ** y`).
    let minutes = MEAL_MINUTES * f64::from(nutrition.max(0.0)).powf(MEAL_CURVE);
    TaskSpec { effort: 0.1, ..TaskSpec::new("eat", Span::minutes(minutes)) }
}

/// Drinking enough to take `amount` off thirst. Kept if broken off.
pub fn drink(amount: f32) -> TaskSpec {
    TaskSpec { effort: 0.1, ..TaskSpec::new("drink", Span::minutes(DRINK_MINUTES * f64::from(amount.max(0.0)))) }
}

/// Lying down and dropping off: quick when worn out, slow when not tired.
/// Lost if broken off (it is asleep or it is not).
pub fn drop_off(fatigue: f32) -> TaskSpec {
    let (fast, slow) = DROP_OFF_MINUTES;
    let minutes = fast + (slow - fast) * f64::from(1.0 - fatigue.clamp(0.0, 1.0));
    TaskSpec { effort: 0.0, on_break: OnBreak::Lose, ..TaskSpec::new("fall asleep", Span::minutes(minutes)) }
}

/// Carry out `chore` for a stretch of the job: `step` is the share of the whole
/// (0..1) done since the last call, and `done` says it is the last. False if it
/// could not (the food or the water is gone or out of reach), which breaks the
/// job off.
pub(super) fn apply(life: &mut Life, world: &mut World, things: &mut Things, who: ThingId, chore: Chore, step: f64, done: bool) -> bool {
    match chore {
        Chore::Eat(food) => life.eat_share(things, who, food, step as f32, done),
        Chore::Drink { water, amount } => {
            let thirst = amount * step as f32;
            // If the cell it started on has run dry (a shallow pool drunk
            // down), it drinks from another cell by it, as it always did.
            // (`a || b` only tries `b` if `a` came out false.)
            life.drink_share(world, things, who, water, thirst, done)
                || things.get(who).and_then(|t| life.water_near(world, t.pos())).is_some_and(|w| life.drink_share(world, things, who, w, thirst, done))
        }
        Chore::Sleep => {
            if done {
                life.fall_asleep(who);
            }
            true
        }
    }
}
