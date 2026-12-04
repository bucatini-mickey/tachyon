//! Task time: the one duration formula (`life/task.rs`).

use tachyon::life::species;
use tachyon::life::task::{self, Cannot, Doer, Load, Readings, Team};
use tachyon::prelude::*;

const WOODCUTTING: SkillId = SkillId(0);

/// The sandbox's two-second tick.
fn clock() -> Clock {
    Clock::new(2.0, 8.0)
}

/// Chopping wood: 20 minutes for the standard worker; handwork, heavy.
fn chop() -> TaskSpec {
    TaskSpec { skill: Some(WOODCUTTING), needs: Does::GRASP, effort: 0.8, ..TaskSpec::new("chop wood", Span::minutes(20.0)) }
}

/// Minutes `doer` takes over `spec` in the situation `r`.
fn minutes(spec: &TaskSpec, doer: &Doer, r: &Readings) -> f64 {
    task::duration(spec, doer, r).expect("should be possible").as_minutes()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn the_standard_worker_takes_the_base_time() {
    let r = Readings::new(&clock());
    assert!(close(minutes(&chop(), &Doer::default(), &r), 20.0));
    // No skill named: skill does not matter.
    let wait = TaskSpec::new("wait for the kettle", Span::minutes(5.0));
    assert!(close(minutes(&wait, &Doer { skill: 0.0, ..Doer::default() }, &r), 5.0));
}

#[test]
fn a_master_is_faster_than_a_novice() {
    let r = Readings::new(&clock());
    let at = |skill: f32| minutes(&chop(), &Doer { skill, ..Doer::default() }, &r);
    assert!(at(0.9) < at(0.6) && at(0.6) < at(0.3) && at(0.3) < at(0.0));
    // Spread 1 is Broadside's range: 1.6x untrained, 0.6x a master.
    assert!(close(at(0.0), 32.0));
    assert!(close(at(1.0), 12.0));
    // A skill with a wider spread (surgery, lock picking) makes mastery count more.
    let wide = |skill: f32| minutes(&chop(), &Doer { skill, spread: 2.0, ..Doer::default() }, &r);
    assert!(wide(0.0) / wide(0.9) > at(0.0) / at(0.9));
}

#[test]
fn spread_zero_ignores_skill() {
    let r = Readings::new(&clock());
    let novice = Doer { skill: 0.0, ..Doer::default() };
    let master = Doer { skill: 1.0, ..Doer::default() };
    let any_hand = TaskSpec { spread: 0.0, ..chop() };
    assert!(close(minutes(&any_hand, &novice, &r), 20.0));
    assert!(close(minutes(&any_hand, &master, &r), 20.0));
    // The same when it is the skill's own spread that is 0.
    assert!(close(minutes(&chop(), &Doer { spread: 0.0, ..novice }, &r), 20.0));
}

#[test]
fn a_tired_hungry_or_hurt_creature_is_slower() {
    let r = Readings::new(&clock());
    let fresh = minutes(&chop(), &Doer::default(), &r);
    let tired = Doer { fatigue: 0.9, ..Doer::default() };
    assert!(minutes(&chop(), &tired, &r) > fresh * 1.5);
    // Tiredness tells on heavy work more than on deft work.
    let deft = TaskSpec { effort: 0.0, ..chop() };
    let ratio = |spec: &TaskSpec| minutes(spec, &tired, &r) / minutes(spec, &Doer::default(), &r);
    assert!(ratio(&chop()) > ratio(&deft));
    // Starving (Needs::factor 0.75), or a hand half useless.
    assert!(minutes(&chop(), &Doer { needs_factor: 0.75, ..Doer::default() }, &r) > fresh * 1.3);
    let mut caps = Doer::default().caps;
    caps.grasp = 0.5;
    assert!(close(minutes(&chop(), &Doer { caps, ..Doer::default() }, &r), 40.0));
}

#[test]
fn heavier_takes_longer() {
    let r = Readings::new(&clock());
    let carry = TaskSpec { needs: Does::STAND, load: Some(Load { reference: 25.0, k: 1.0 }), ..TaskSpec::new("carry a sack to the mill", Span::minutes(30.0)) };
    let with = |kg: f32| minutes(&carry, &Doer::default(), &Readings { mass: Some(kg), ..r });
    assert!(with(50.0) > with(25.0) && with(25.0) > with(10.0));
    assert!(close(with(50.0), 60.0));
    // No mass read: the reference load.
    assert!(close(minutes(&carry, &Doer::default(), &r), 30.0));
}

#[test]
fn the_clamp_holds_both_ways() {
    let r = Readings::new(&clock());
    let log = TaskSpec { needs: Does::GRASP | Does::SEE, load: Some(Load { reference: 20.0, k: 1.0 }), ..chop() };
    // Everything wrong at once: untrained, exhausted, starving, a ruined
    // hand, in the dark and the frost, with a blunt axe and a great log.
    let mut caps = Doer::default().caps;
    caps.grasp = 0.15;
    let wreck = Doer { skill: 0.0, fatigue: 1.0, needs_factor: 0.3, caps, ..Doer::default() };
    let night = Readings { light: 0.0, temp: -20.0, tool: 2.0, mass: Some(200.0), ..r };
    assert!(close(minutes(&log, &wreck, &night), 20.0 * 8.0));
    // Everything right at once: a master of a skill where mastery counts most,
    // a sharp axe, a light log.
    let ace = Doer { skill: 1.0, spread: 2.5, ..Doer::default() };
    let best = Readings { tool: 0.5, mass: Some(2.0), ..r };
    assert!(close(minutes(&log, &ace, &best), 20.0 * 0.25));
}

#[test]
fn two_equal_workers_are_about_1_7x_as_fast() {
    let r = Readings::new(&clock());
    let fell = TaskSpec { team: Team::Shared, ..chop() };
    let one = minutes(&fell, &Doer::default(), &r);
    let two = minutes(&fell, &Doer::default(), &Readings { hands: 2, ..r });
    let ten = minutes(&fell, &Doer::default(), &Readings { hands: 10, ..r });
    assert!((one / two - 1.74).abs() < 0.01, "{}", one / two);
    assert!((one / ten - 6.3).abs() < 0.05, "{}", one / ten);
    // Extra hands do not help work only one pair can do at a time.
    assert!(close(minutes(&chop(), &Doer::default(), &Readings { hands: 2, ..r }), one));
    // Hands divide the clamped time: one ace with a sharp axe is held at a
    // quarter of the base, ten of them go below it.
    let ace = Doer { skill: 1.0, spread: 2.5, ..Doer::default() };
    let sharp = Readings { tool: 0.5, ..r };
    assert!(close(minutes(&fell, &ace, &sharp), 5.0));
    assert!(close(minutes(&fell, &ace, &Readings { hands: 10, ..sharp }), 5.0 * 10f64.powf(-0.8)));
}

#[test]
fn a_min_skill_task_is_refused_below_its_threshold() {
    let r = Readings::new(&clock());
    let surgery = SkillId(1);
    let set_leg = TaskSpec {
        skill: Some(surgery),
        min_skill: 0.3,
        needs: Does::GRASP | Does::SEE,
        effort: 0.1,
        ..TaskSpec::new("set a broken leg", Span::hours(1.0))
    };
    let at = |skill: f32| task::duration(&set_leg, &Doer { skill, ..Doer::default() }, &r);
    assert_eq!(at(0.2), Err(Cannot::Untrained { need: 0.3, has: 0.2 }));
    assert!(at(0.3).is_ok());
    // Anything without a min_skill the untrained may try, slowly.
    assert!(close(minutes(&chop(), &Doer { skill: 0.0, ..Doer::default() }, &r), 32.0));
}

#[test]
fn stations_for_a_crew_whose_roles_differ() {
    // Broadside's gun drill is the model for station mode: each step is one
    // station's job, and another man doing it takes 1.2x. Its
    // `drill::step_time` at physique 1 (physique waits for the Attributes
    // step) is this; the engine's duration must give the same seconds.
    fn step_time(base_s: f32, skill: f32, fatigue: f32, effort: f32, mass: f32, own: bool) -> f32 {
        let t = base_s * (0.6 + (1.0 - skill)) * mass * (1.0 + 0.6 * fatigue * (0.3 + effort));
        (if own { t } else { t * 1.2 }).max(0.8)
    }
    let clock = Clock::new(0.5, 8.0); // Broadside's tick
    let secs = |s: Span| s.as_days() * clock.day_secs;
    let (gunnery, seamanship) = (SkillId(0), SkillId(1));

    // Ram the shot home: the rammer's job (station 1). An 18-pounder ball is
    // 8.2 kg against the 5.4 kg the drill is written for; time goes as mass^0.4.
    let ram = TaskSpec {
        skill: Some(gunnery),
        effort: 0.5,
        load: Some(Load { reference: 5.4, k: 0.4 }),
        team: Team::station(1),
        ..TaskSpec::new("ram the shot home", clock.span_of_secs(3.5))
    };
    let man = Doer { skill: 0.7, fatigue: 0.3, ..Doer::default() };
    let at = |station: usize| secs(task::duration(&ram, &man, &Readings { mass: Some(8.2), station: Some(station), ..Readings::new(&clock) }).unwrap());
    let shot = (8.2f32 / 5.4).powf(0.4);
    assert!((at(1) - f64::from(step_time(3.5, 0.7, 0.3, 0.5, shot, true))).abs() < 1e-3);
    assert!((at(2) - f64::from(step_time(3.5, 0.7, 0.3, 0.5, shot, false))).abs() < 1e-3);
    assert!((at(2) / at(1) - 1.2).abs() < 1e-4);

    // Run out: the tackle's job (station 3), but every man at the gun tails
    // on, so the game passes each man's share of her two tonnes as the load
    // (Broadside keeps the share between 0.5 and 3.5 of the 750 kg a man hauls).
    let run_out = TaskSpec {
        skill: Some(seamanship),
        effort: 1.0,
        load: Some(Load { reference: 750.0, k: 1.0 }),
        team: Team::station(3),
        ..TaskSpec::new("run out", clock.span_of_secs(7.0))
    };
    let hauler = Doer { skill: 0.5, fatigue: 0.4, ..Doer::default() };
    for crew in [3, 4, 6] {
        let share = (2000.0 / crew as f32).clamp(0.5 * 750.0, 3.5 * 750.0);
        let r = Readings { mass: Some(share), station: Some(3), ..Readings::new(&clock) };
        let t = secs(task::duration(&run_out, &hauler, &r).unwrap());
        let want = step_time(7.0, 0.5, 0.4, 1.0, share / 750.0, true);
        assert!((t - f64::from(want)).abs() < 1e-3, "crew of {crew}: {t} s, drill says {want} s");
    }

    // A station's job is one man's: more hands about do not divide it.
    let r = Readings { mass: Some(8.2), station: Some(1), ..Readings::new(&clock) };
    assert_eq!(task::duration(&ram, &man, &Readings { hands: 4, ..r }), task::duration(&ram, &man, &r));
}

#[test]
fn place_readings_slow_the_work_they_bear_on() {
    let r = Readings::new(&clock());
    let d = Doer::default();
    let sew = TaskSpec { needs: Does::GRASP | Does::SEE, effort: 0.1, ..TaskSpec::new("mend a sail", Span::hours(2.0)) };
    let walk = TaskSpec { needs: Does::STAND, ..TaskSpec::new("walk to the mill", Span::minutes(30.0)) };
    // The dark slows work that needs eyes, and only that.
    let dark = Readings { light: 0.0, ..r };
    assert!(close(minutes(&sew, &d, &dark), 360.0));
    assert!(close(minutes(&walk, &d, &dark), 30.0));
    // Mud slows work on foot, and only that.
    let mud = Readings { footing: 1.4, ..r };
    assert!(close(minutes(&walk, &d, &mud), 42.0));
    assert!(close(minutes(&sew, &d, &mud), 120.0));
    // A good tool speeds anything.
    assert!(close(minutes(&sew, &d, &Readings { tool: 0.8, ..r }), 96.0));
    // Frost slows a man (comfortable down to 10 C) more than a dog (down to
    // -5 C), and a soaked man more again.
    let frost = Readings { temp: -10.0, ..r };
    let man = minutes(&walk, &d, &frost);
    let dog = minutes(&walk, &Doer { comfort: (-5.0, 28.0), ..d }, &frost);
    let soaked = minutes(&walk, &Doer { wet: 1.0, ..d }, &frost);
    assert!(close(man, 30.0 * 1.4));
    assert!(dog < man && man < soaked);
    // Heat tells on heavy work more than on deft work.
    let heat = Readings { temp: 40.0, ..r };
    let haul = TaskSpec { effort: 1.0, ..walk.clone() };
    assert!(minutes(&haul, &d, &heat) / 30.0 > minutes(&sew, &d, &heat) / 120.0);
}

#[test]
fn the_floor_is_one_tick() {
    let clock = clock();
    let r = Readings::new(&clock);
    let blink = TaskSpec::new("blink", clock.span_of_secs(0.3));
    assert_eq!(task::duration(&blink, &Doer::default(), &r), Ok(r.tick));
    assert_eq!(clock.ticks_in(r.tick), 1);
}

#[test]
fn the_body_must_be_up_to_it() {
    let r = Readings::new(&clock());
    let mut caps = Doer::default().caps;
    caps.grasp = 0.05;
    assert_eq!(task::duration(&chop(), &Doer { caps, ..Doer::default() }, &r), Err(Cannot::TooHurt(Does::GRASP)));
    let mut caps = Doer::default().caps;
    caps.conscious = 0.1;
    assert_eq!(task::duration(&chop(), &Doer { caps, ..Doer::default() }, &r), Err(Cannot::Unconscious));
    // Out of breath (Needs::factor 0.1) is not awake enough either.
    assert_eq!(task::duration(&chop(), &Doer { needs_factor: 0.1, ..Doer::default() }, &r), Err(Cannot::Unconscious));
}

#[test]
fn life_reads_the_doer_off_a_creature() {
    let mut life = Life::new(1);
    let human = life.add_species(species::human());
    let dog = life.add_species(species::dog());
    let woodcutting = life.add_skill(SkillDef { spread: 1.5, ..SkillDef::new("woodcutting") });
    assert_eq!(woodcutting, WOODCUTTING);
    let mut things = Things::new();
    let kind = things.add_kind(ThingKind::new("creature", '@', Rgb::WHITE, Layer::Creature).blocking());
    let (agnes, rex) = (things.spawn(kind, Pos::new(0, 0, 1)), things.spawn(kind, Pos::new(1, 0, 1)));
    life.add(agnes, human, Control::Ai, 1).set_skill(woodcutting, 0.8);
    life.add(rex, dog, Control::Ai, 1);

    let d = life.doer(agnes, &chop()).unwrap();
    assert_eq!((d.skill, d.spread), (0.8, 1.5));
    assert!(d.has.has(Does::GRASP | Does::STAND | Does::SEE));
    // A fresh, rested body is the standard worker's, so only her skill shows:
    // 1 + 1.5 x (0.6 - 0.8) = 0.7 of the base.
    life.get_mut(agnes).unwrap().needs.fatigue = 0.0;
    let r = Readings::new(&clock());
    assert!(close(minutes(&chop(), &life.doer(agnes, &chop()).unwrap(), &r), 14.0));
    // A dog has no hands to chop wood with, but it can fetch.
    assert_eq!(task::duration(&chop(), &life.doer(rex, &chop()).unwrap(), &r), Err(Cannot::Lacks(Does::GRASP)));
    let fetch = TaskSpec { needs: Does::STAND | Does::BITE, ..TaskSpec::new("fetch a stick", Span::minutes(2.0)) };
    assert!(task::duration(&fetch, &life.doer(rex, &fetch).unwrap(), &r).is_ok());
    // The dead do no work.
    life.get_mut(rex).unwrap().alive = false;
    assert!(life.doer(rex, &fetch).is_none());
}
