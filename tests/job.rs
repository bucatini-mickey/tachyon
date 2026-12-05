//! Jobs: work that takes game time, worked every tick by `ai::act`
//! (`life/job.rs`, step 6 of SKILLS_AND_TIME).

use tachyon::life::body::BodyPlan;
use tachyon::life::job::{Refused, Target, Why};
use tachyon::life::mind::Goal;
use tachyon::life::species;
use tachyon::life::task::{self, Cannot, OnBreak, Readings};
use tachyon::prelude::*;
use tachyon::sound::level;

/// A human who never tires, so what the formula says at the start holds to
/// the second (a rising tiredness is tested on its own below).
fn steady_human() -> Species {
    let mut h = species::human();
    h.needs.fatigue = 0.0;
    h
}

/// Hauling sacks: two minutes for the standard worker, on foot, hard work.
fn haul() -> TaskSpec {
    TaskSpec { needs: Does::STAND, effort: 0.8, ..TaskSpec::new("haul sacks", Span::minutes(2.0)) }
}

struct Yard {
    s: Scene,
    person: KindId,
    human: SpeciesId,
}

/// Open ground (granite at z = 0, grass at z = 1) on a clock of `tps`
/// seconds a tick that starts at `hour`.
fn yard(tps: f64, hour: f64) -> Yard {
    let mats = Materials::standard();
    let (granite, grass) = (mats.id("granite"), mats.id("grass"));
    let mut world = World::new(30, 30, 4, mats);
    for y in 0..30 {
        for x in 0..30 {
            world.set_tile(Pos::new(x, y, 0), Tile::Wall, granite);
            world.set_tile(Pos::new(x, y, 1), Tile::Floor, grass);
        }
    }
    let mut s = Scene::new(world, Things::new(), Clock::new(tps, hour), 5);
    s.sim.fluids = false;
    let person = s.things.add_kind(ThingKind::new("person", '@', Rgb::WHITE, Layer::Creature).blocking());
    let human = s.life.add_species(steady_human());
    Yard { s, person, human }
}

impl Yard {
    /// A person at (x, 5, 1): an AI worker of faction 1, or a player of faction 0.
    fn person(&mut self, x: i32, control: Control) -> ThingId {
        let id = self.s.things.spawn(self.person, Pos::new(x, 5, 1));
        self.s.life.add(id, self.human, control, if control == Control::Ai { 1 } else { 0 });
        id
    }

    fn start(&mut self, who: ThingId, job: impl Into<Box<Job>>) -> Result<Span, Refused> {
        self.s.life.start_job(who, job, &self.s.world, &self.s.things, &self.s.clock)
    }

    fn progress(&self, who: ThingId) -> f64 {
        self.s.life.get(who).unwrap().mind.job.as_ref().expect("no job").progress
    }

    fn pos(&self, who: ThingId) -> Pos {
        self.s.things.get(who).unwrap().pos()
    }

    /// Tick until `who`'s job is done, and say how many game seconds that
    /// took. Panics if it is broken off or never ends. Clears the events.
    fn run_until_done(&mut self, who: ThingId) -> f64 {
        let t0 = self.s.clock.seconds();
        for _ in 0..200_000 {
            self.s.tick();
            if done(&self.s.life.events, who).is_some() {
                self.s.life.events.clear();
                return self.s.clock.seconds() - t0;
            }
            assert!(interrupted(&self.s.life.events, who).is_none(), "broken off: {:?}", self.s.life.events);
        }
        panic!("the job never ended");
    }
}

/// Game seconds in a span, on the standard 86400 s day every yard uses. (A
/// plain function, not a method: `y.secs(y.start(..))` would borrow `y` twice.)
fn secs(span: Span) -> f64 {
    span.as_days() * 86400.0
}

fn done(events: &[LifeEvent], who: ThingId) -> Option<Box<Job>> {
    events.iter().find_map(|e| match e {
        LifeEvent::JobDone { who: w, job } if *w == who => Some(job.clone()),
        _ => None,
    })
}

fn interrupted(events: &[LifeEvent], who: ThingId) -> Option<(Box<Job>, Why)> {
    events.iter().find_map(|e| match e {
        LifeEvent::JobInterrupted { who: w, job, why } if *w == who => Some((job.clone(), *why)),
        _ => None,
    })
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn a_job_finishes_in_its_computed_game_time_at_any_tick_length() {
    // Broadside's tick, the sandbox's, and two long ones.
    for tps in [0.5, 2.0, 15.0, 90.0] {
        let mut y = yard(tps, 12.0);
        let who = y.person(10, Control::Ai);
        let left = y.start(who, Job::new(haul())).expect("it can haul");
        let want = secs(left);
        // The answer is the pure formula's, for a rested, unhurt worker in daylight.
        let doer = y.s.life.doer(who, &haul()).unwrap();
        let formula = secs(task::duration(&haul(), &doer, &Readings::new(&y.s.clock)).unwrap());
        assert!(close(want, formula), "tick {tps}: estimate {want} s, formula {formula} s");

        let took = y.run_until_done(who);
        // Done in the tick that holds its end: never early, at most one tick late.
        assert!(took >= want - 1e-6 && took < want + tps + 1e-6, "tick {tps}: wanted {want} s, took {took} s");
        let c = y.s.life.get(who).unwrap();
        assert!(c.mind.job.is_none() && c.mind.unfinished.is_none());
    }
}

#[test]
fn the_done_event_names_the_job_and_stops_a_fast_forward() {
    let mut y = yard(2.0, 12.0);
    let who = y.person(10, Control::Ai);
    let target = Target::Cell(Pos::new(11, 5, 1));
    let want = secs(y.start(who, Job::new(haul()).on(target)).unwrap());

    let f = y.s.fast_forward(Span::hours(1.0), StopOn { creature: Some(who), ..StopOn::default() });
    let Stopped::Life(LifeEvent::JobDone { who: w, job }) = &f.stopped else { panic!("stopped for {:?}", f.stopped) };
    assert_eq!(*w, who);
    assert_eq!((job.spec.name.as_str(), job.target, job.progress), ("haul sacks", Some(target), 1.0));
    assert_eq!(job.started, 0);
    assert_eq!(f.ticks, (want / 2.0).ceil() as u64);
    assert!(y.s.life.get(who).unwrap().mind.job.is_none());
    assert!(y.s.life.events.iter().any(|e| e.who().contains(&who)));

    // Not asked to stop for it, the whole hour runs and the event is waiting.
    let mut y = yard(2.0, 12.0);
    let who = y.person(10, Control::Ai);
    y.start(who, Job::new(haul())).unwrap();
    let f = y.s.fast_forward(Span::hours(1.0), StopOn::default());
    assert_eq!((f.stopped, f.ticks), (Stopped::Done, 1800));
    assert!(done(&y.s.life.events, who).is_some());
}

#[test]
fn a_long_job_runs_on_hour_long_ticks_and_across_a_skipped_clock() {
    // Five hours of walking on a clock that ticks once an hour: six ticks.
    let mut y = yard(3600.0, 12.0);
    let who = y.person(10, Control::Ai);
    let walk = TaskSpec { needs: Does::STAND, ..TaskSpec::new("walk to the next village", Span::hours(5.0)) };
    let want = secs(y.start(who, Job::new(walk)).unwrap());
    assert!((want / 3600.0 - 5.48).abs() < 0.01, "{} h", want / 3600.0);
    assert_eq!(y.run_until_done(who), 6.0 * 3600.0);

    // Jumping the clock (`Clock::skip`) counts as time worked, as it ages needs.
    let mut y = yard(2.0, 12.0);
    let who = y.person(10, Control::Ai);
    let job = TaskSpec { needs: Does::STAND, ..TaskSpec::new("dig a ditch", Span::hours(2.0)) };
    let want = secs(y.start(who, Job::new(job)).unwrap());
    y.s.tick();
    y.s.clock.skip(3600.0);
    y.s.tick();
    let got = y.progress(who);
    assert!(close(got, (3600.0 + 4.0) / want), "progress {got}");
}

#[test]
fn being_struck_breaks_a_job_off_and_the_spec_decides_what_is_kept() {
    // What each rule leaves of the progress made when the blow lands.
    for (rule, kept_share) in [(OnBreak::Keep, 1.0), (OnBreak::Lose, 0.0), (OnBreak::Rewind(0.5), 0.5)] {
        let mut y = yard(2.0, 12.0);
        let worker = y.person(10, Control::Ai);
        let brute = y.person(11, Control::Player);
        let spec = TaskSpec { on_break: rule, ..haul() };
        let whole = secs(y.start(worker, Job::new(spec.clone())).unwrap());
        for _ in 0..30 {
            y.s.tick();
        }
        let got = y.progress(worker);
        assert!(got > 0.4 && got < 0.5, "{got}");
        assert!(y.s.life.events.is_empty());

        y.s.life.attack(&y.s.things, brute, worker); // hit or miss, it is a blow
        y.s.tick();
        let (job, why) = interrupted(&y.s.life.events, worker).expect("the blow broke the job off");
        assert_eq!(why, Why::Danger);
        // The job in the event is the job as the rule leaves it, and so is the note.
        assert!(close(job.progress, got * kept_share), "{rule:?}: the event says {} of {got}", job.progress);
        let mind = &y.s.life.get(worker).unwrap().mind;
        assert!(mind.job.is_none(), "no longer working");
        let kept = mind.unfinished.as_ref().map_or(0.0, |j| j.progress);
        assert!(close(kept, got * kept_share), "{rule:?}: kept {kept} of {got}");
        assert_eq!(mind.unfinished.is_some(), kept_share > 0.0);

        // Calmed down, it starts the same work again; what the rule kept is
        // still there, so only the rest has to be done.
        {
            let m = &mut y.s.life.get_mut(worker).unwrap().mind;
            m.grudges.clear();
            m.goal = Goal::Idle(0);
        }
        y.s.life.events.clear();
        let left = y.start(worker, Job::new(spec.clone())).unwrap();
        // (The blow may have left a bruise, so what the whole job takes now is
        // asked of the formula again rather than taken from before.)
        let whole_now = secs(task::duration(&spec, &y.s.life.doer(worker, &spec).unwrap(), &Readings::new(&y.s.clock)).unwrap());
        assert!((whole_now / whole - 1.0).abs() < 0.1, "{whole} s before the blow, {whole_now} s after");
        let rest = (1.0 - got * kept_share) * whole_now;
        assert!(close(secs(left), rest), "{rule:?}: {} s to go, wanted {rest} s", secs(left));
        assert!(close(y.progress(worker), got * kept_share));
        let took = y.run_until_done(worker);
        assert!(took > 0.97 * rest && took < 1.05 * rest + 2.0, "{rule:?}: took {took} s, wanted {rest} s");
    }
}

#[test]
fn the_break_rules_say_how_much_is_kept() {
    assert_eq!(TaskSpec::new("x", Span::minutes(1.0)).on_break, OnBreak::Keep);
    assert!(close(OnBreak::Keep.kept(0.6), 0.6));
    assert!(close(OnBreak::Lose.kept(0.6), 0.0));
    assert!(close(OnBreak::Rewind(0.25).kept(0.6), 0.45));
    // Out of range is held to 0..1 and a NaN loses nothing.
    assert!(close(OnBreak::Rewind(3.0).kept(0.6), 0.0));
    assert!(close(OnBreak::Rewind(-1.0).kept(0.6), 0.6));
    assert!(close(OnBreak::Rewind(f32::NAN).kept(0.6), 0.6));
}

#[test]
fn unfinished_work_is_picked_up_only_for_the_same_target() {
    let mut y = yard(2.0, 12.0);
    let w = y.person(10, Control::Player);
    let (tree_a, tree_b) = (Target::Cell(Pos::new(12, 5, 1)), Target::Cell(Pos::new(13, 5, 1)));
    let fell = || TaskSpec::new("fell a tree", Span::minutes(10.0));
    y.start(w, Job::new(fell()).on(tree_a)).unwrap();
    for _ in 0..60 {
        y.s.tick();
    }
    let got = y.progress(w);
    assert!(y.s.life.cancel_job(w), "called off");
    assert!(!y.s.life.cancel_job(w), "nothing left to call off");
    let (job, why) = interrupted(&y.s.life.events, w).unwrap();
    assert_eq!((why, job.started), (Why::Cancelled, 0));

    // Another tree starts from nothing, and the first is not forgotten.
    y.start(w, Job::new(fell()).on(tree_b)).unwrap();
    assert_eq!(y.progress(w), 0.0);
    assert!(y.s.life.cancel_job(w));
    // (Cancelling the second at no progress leaves the first's note alone.)
    assert!(close(y.s.life.get(w).unwrap().mind.unfinished.as_ref().unwrap().progress, got));
    // The first again carries on, and keeps its original start.
    y.s.tick();
    y.start(w, Job::new(fell()).on(tree_a)).unwrap();
    assert!(close(y.progress(w), got));
    assert_eq!(y.s.life.get(w).unwrap().mind.job.as_ref().unwrap().started, 0);
    assert!(y.s.life.get(w).unwrap().mind.unfinished.is_none(), "taken up, not kept twice");

    // The job in an event is the job as it was left, and can be started again
    // as it is; that spends the note as well.
    y.s.life.events.clear();
    assert!(y.s.life.cancel_job(w));
    let (as_left, _) = interrupted(&y.s.life.events, w).unwrap();
    assert!(close(as_left.progress, got));
    y.start(w, as_left).unwrap();
    assert!(close(y.progress(w), got));
    assert!(y.s.life.get(w).unwrap().mind.unfinished.is_none(), "the note is spent, not left to be taken up twice");
}

#[test]
fn a_creature_that_moves_less_takes_longer() {
    let mut y = yard(2.0, 12.0);
    let (fit, lame) = (y.person(8, Control::Ai), y.person(16, Control::Ai));
    // A broken shin, as in the body tests.
    let plan = BodyPlan::humanoid(70.0);
    let shin = plan.find("right shin").unwrap();
    y.s.life.get_mut(lame).unwrap().body.strike(&plan, shin, DamageKind::Blunt, 90.0, &mut Rng::new(2));
    let moves = |y: &Yard, who| y.s.life.get(who).unwrap().body.capacities(&plan).moving;
    assert!(moves(&y, lame) < 0.75 * moves(&y, fit), "{} against {}", moves(&y, lame), moves(&y, fit));

    let est_fit = secs(y.start(fit, Job::new(haul())).unwrap());
    let est_lame = secs(y.start(lame, Job::new(haul())).unwrap());
    assert!(est_lame > 1.3 * est_fit, "{est_lame} s against {est_fit} s");
    // Run both to the end; the lame one is done later, about when it said.
    let t0 = y.s.clock.seconds();
    let mut finished: Vec<(ThingId, f64)> = Vec::new();
    for _ in 0..2000 {
        y.s.tick();
        for e in y.s.life.events.drain(..) {
            match e {
                LifeEvent::JobDone { who, .. } => finished.push((who, y.s.clock.seconds() - t0)),
                LifeEvent::JobInterrupted { .. } => panic!("{e:?}"),
                _ => {}
            }
        }
        if finished.len() == 2 {
            break;
        }
    }
    let took = |who| finished.iter().find(|f| f.0 == who).expect("it finished").1;
    assert!(took(fit) >= est_fit - 1e-6 && took(fit) < est_fit + 2.0 + 1e-6, "fit took {} s of {est_fit}", took(fit));
    assert!(took(lame) > 1.25 * took(fit), "lame {} s, fit {} s", took(lame), took(fit));
    assert!((took(lame) / est_lame - 1.0).abs() < 0.1, "lame took {} s, said {est_lame} s", took(lame));
}

#[test]
fn the_duration_is_worked_out_again_as_the_creature_changes() {
    let mut y = yard(2.0, 12.0);
    let (steady, wounded, tired) = (y.person(6, Control::Ai), y.person(12, Control::Ai), y.person(18, Control::Ai));
    let est = secs(y.start(steady, Job::new(haul())).unwrap());
    y.start(wounded, Job::new(haul())).unwrap();
    y.start(tired, Job::new(haul())).unwrap();
    for _ in 0..20 {
        y.s.tick(); // 40 s in, a third of the way
    }
    // A broken shin to one, a hard day behind the other (short of exhaustion).
    let plan = BodyPlan::humanoid(70.0);
    let shin = plan.find("left shin").unwrap();
    y.s.life.get_mut(wounded).unwrap().body.strike(&plan, shin, DamageKind::Blunt, 90.0, &mut Rng::new(3));
    y.s.life.get_mut(tired).unwrap().needs.fatigue = 0.8;
    // What each would take over the whole job in its new state.
    let whole = |y: &Yard, who| secs(task::duration(&haul(), &y.s.life.doer(who, &haul()).unwrap(), &Readings::new(&y.s.clock)).unwrap());
    let (wounded_whole, tired_whole) = (whole(&y, wounded), whole(&y, tired));
    assert!(wounded_whole > 1.3 * est && tired_whole > 1.2 * est);

    let t0 = y.s.clock.seconds();
    let mut ends: Vec<(ThingId, f64)> = Vec::new();
    for _ in 0..2000 {
        y.s.tick();
        for e in y.s.life.events.drain(..) {
            if let LifeEvent::JobDone { who, .. } = e {
                ends.push((who, 40.0 + y.s.clock.seconds() - t0));
            }
        }
        if ends.len() == 3 {
            break;
        }
    }
    let end = |who| ends.iter().find(|e| e.0 == who).expect("it finished").1;
    // The steady one is done on time; the others, being slower from the next
    // minute on, later, though not as late as if they had been so all along.
    assert!(end(steady) < est + 2.0 + 1e-6);
    assert!(end(wounded) > 1.2 * est && end(wounded) < wounded_whole + 2.0, "wounded {} s, steady {est} s, all along {wounded_whole} s", end(wounded));
    assert!(end(tired) > 1.1 * est && end(tired) < tired_whole + 2.0, "tired {} s, steady {est} s, all along {tired_whole} s", end(tired));
}

#[test]
fn the_world_round_the_worker_sets_the_pace() {
    // Mending a sail needs eyes: the dark slows it, a good tool speeds it.
    let mend = || TaskSpec { needs: Does::GRASP | Does::SEE, effort: 0.1, ..TaskSpec::new("mend a sail", Span::hours(2.0)) };
    let estimate = |hour: f64, tool: f32| {
        let mut y = yard(2.0, hour);
        let who = y.person(10, Control::Ai);
        let left = y.start(who, Job::new(mend()).with_readings(Readings { tool, ..Readings::default() })).unwrap();
        secs(left) / 3600.0
    };
    let noon = estimate(12.0, 1.0);
    // Two hours, times 1 + 0.6 x 0.2 x (0.3 + 0.1) for the 0.2 tiredness it
    // starts with; the sun at noon is not quite full, hence the slack.
    assert!((noon - 2.0 * (1.0 + 0.6 * 0.2 * 0.4)).abs() < 1e-3, "{noon} h");
    assert!(estimate(0.0, 1.0) > 1.8 * noon, "midnight {} h, noon {noon} h", estimate(0.0, 1.0));
    assert!((estimate(12.0, 0.5) / noon - 0.5).abs() < 1e-6);
}

#[test]
fn needs_the_body_the_target_and_the_game_can_all_break_a_job_off() {
    let mut y = yard(2.0, 12.0);
    let tree_kind = y.s.things.add_kind(ThingKind::new("tree", 'T', Rgb::WHITE, Layer::Furniture));
    let tree = y.s.things.spawn(tree_kind, Pos::new(20, 20, 1));
    let hungry = y.person(2, Control::Ai);
    let beaten = y.person(5, Control::Ai);
    let gone = y.person(8, Control::Ai);
    let dying = y.person(11, Control::Ai);
    let sleepy = y.person(14, Control::Player);
    for w in [hungry, beaten, gone, dying, sleepy] {
        let job = Job::new(haul());
        y.start(w, if w == gone { job.on(Target::Thing(tree)) } else { job }).unwrap();
    }
    for _ in 0..10 {
        y.s.tick();
    }
    assert!(y.s.life.events.is_empty());
    y.s.life.get_mut(hungry).unwrap().needs.hunger = 0.95;
    y.s.life.get_mut(beaten).unwrap().needs.temp = 28.0; // frozen stiff: a collapse
    y.s.things.despawn(tree);
    let c = y.s.life.get_mut(dying).unwrap();
    c.body.blood = 0.1 * c.body.max_blood;
    y.s.life.get_mut(sleepy).unwrap().mind.asleep = true;
    y.s.tick();

    let why = |y: &Yard, who| interrupted(&y.s.life.events, who).map(|e| e.1);
    assert_eq!(why(&y, hungry), Some(Why::Hungry));
    assert_eq!(why(&y, beaten), Some(Why::Unable(Cannot::Unconscious)));
    assert_eq!(why(&y, gone), Some(Why::TargetGone));
    assert_eq!(why(&y, dying), Some(Why::Died));
    assert_eq!(why(&y, sleepy), Some(Why::Asleep));
    // The dead leave no work behind; the living do.
    assert!(y.s.life.get(dying).unwrap().mind.unfinished.is_none());
    assert!(y.s.life.get(hungry).unwrap().mind.unfinished.is_some());
    for w in [hungry, beaten, gone, dying, sleepy] {
        assert!(y.s.life.get(w).unwrap().mind.job.is_none());
    }
}

#[test]
fn start_job_says_why_not() {
    let mut y = yard(2.0, 12.0);
    let dog = y.s.life.add_species(species::dog());
    let rex = y.s.things.spawn(y.person, Pos::new(5, 8, 1));
    y.s.life.add(rex, dog, Control::Ai, 1);
    let a = y.person(10, Control::Ai);
    let chop = TaskSpec { needs: Does::GRASP, ..TaskSpec::new("chop wood", Span::minutes(20.0)) };

    // A dog has no hands.
    assert_eq!(y.start(rex, Job::new(chop)), Err(Refused::Cannot(Cannot::Lacks(Does::GRASP))));
    // Not knowing how.
    let surgery = y.s.life.add_skill(SkillDef::new("surgery"));
    let set_leg = TaskSpec { skill: Some(surgery), min_skill: 0.3, needs: Does::GRASP, ..TaskSpec::new("set a leg", Span::hours(1.0)) };
    assert_eq!(y.start(a, Job::new(set_leg.clone())), Err(Refused::Cannot(Cannot::Untrained { need: 0.3, has: 0.0 })));
    // Nobody there, and the dead.
    let ghost = y.s.things.spawn(y.person, Pos::new(1, 1, 1));
    assert_eq!(y.start(ghost, Job::new(haul())), Err(Refused::Gone));
    // Asleep, starving, and already busy.
    let b = y.person(12, Control::Ai);
    y.s.life.get_mut(b).unwrap().mind.asleep = true;
    assert_eq!(y.start(b, Job::new(haul())), Err(Refused::Asleep));
    y.s.life.get_mut(b).unwrap().mind.asleep = false;
    y.s.life.get_mut(b).unwrap().needs.thirst = 0.95;
    assert_eq!(y.start(b, Job::new(haul())), Err(Refused::Pressing(Why::Thirsty)));
    y.s.life.get_mut(b).unwrap().needs.thirst = 0.1;
    y.s.life.get_mut(b).unwrap().alive = false;
    assert_eq!(y.start(b, Job::new(haul())), Err(Refused::Gone));
    y.start(a, Job::new(haul())).unwrap();
    assert_eq!(y.start(a, Job::new(haul())), Err(Refused::Busy));
    // Nothing was started by the refusals, and nothing was said about them.
    assert!(y.s.life.get(rex).unwrap().mind.job.is_none() && y.s.life.get(b).unwrap().mind.job.is_none());
    assert!(y.s.life.events.is_empty());
    // Having the skill is enough.
    y.s.life.cancel_job(a);
    y.s.life.get_mut(a).unwrap().set_skill(surgery, 0.3);
    assert!(y.start(a, Job::new(set_leg)).is_ok());
}

#[test]
fn a_players_creature_works_and_is_struck_like_any_other() {
    let mut y = yard(2.0, 12.0);
    let (me, brute) = (y.person(10, Control::Player), y.person(11, Control::Player));
    // An old fight leaves a player's alarm set for good (nobody reads it); a
    // new job must not be broken by it.
    y.s.life.attack(&y.s.things, brute, me);
    assert!(y.s.life.get(me).unwrap().mind.alarmed);
    let want = secs(y.start(me, Job::new(haul())).unwrap());
    let took = y.run_until_done(me);
    assert!(took > 0.97 * want && took < 1.05 * want + 2.0, "{took} s, said {want} s"); // (a bruise eases a little)

    // Struck at work, it is broken off, and the alarm is spent.
    y.start(me, Job::new(haul())).unwrap();
    for _ in 0..10 {
        y.s.tick();
    }
    y.s.life.attack(&y.s.things, brute, me);
    y.s.tick();
    assert_eq!(interrupted(&y.s.life.events, me).map(|e| e.1), Some(Why::Danger));
    assert!(!y.s.life.get(me).unwrap().mind.alarmed);
    y.s.life.events.clear();
    y.start(me, Job::new(haul())).unwrap();
    y.run_until_done(me);
}

#[test]
fn an_ai_creature_at_work_stands_still_and_takes_up_its_day_afterwards() {
    let mut y = yard(2.0, 12.0);
    let who = y.person(15, Control::Ai);
    let here = y.pos(who);
    // A routine that would have it strolling about all day.
    y.s.life.get_mut(who).unwrap().mind.routine = Routine::new().with(0.0, 24.0, Task::Wander { around: here, radius: 6 });
    y.start(who, Job::new(haul())).unwrap();
    for _ in 0..60 {
        y.s.tick();
        assert_eq!(y.pos(who), here, "it walked off its work");
    }
    assert_eq!(y.s.life.doing(&y.s.things, y.s.life.get(who).unwrap()), format!("haul sacks ({:.0}% done)", 100.0 * y.progress(who)));
    y.run_until_done(who);
    // Free again, it strolls (not left standing at an idle goal the work set).
    let mut moved = false;
    for _ in 0..300 {
        y.s.tick();
        moved |= y.pos(who) != here;
    }
    assert!(moved, "it never took up its day again: {:?}", y.s.life.get(who).unwrap().mind.goal);
}

#[test]
fn danger_and_noise_draw_an_ai_creature_off_its_work() {
    // Fire at its feet: it is broken off and the creature gets out.
    let mut y = yard(2.0, 12.0);
    let who = y.person(15, Control::Ai);
    let at = y.pos(who);
    y.start(who, Job::new(haul())).unwrap();
    for _ in 0..5 {
        y.s.tick();
    }
    y.s.world.ignite(at);
    for _ in 0..4 {
        y.s.tick();
    }
    assert_eq!(interrupted(&y.s.life.events, who).map(|e| e.1), Some(Why::Danger), "{:?}", y.s.life.events);
    for _ in 0..30 {
        y.s.tick();
    }
    assert!(y.pos(who) != at, "still standing in the fire");

    // A scream across the field: it turns to look, and the job is over.
    let mut y = yard(2.0, 12.0);
    let who = y.person(20, Control::Ai);
    y.start(who, Job::new(haul())).unwrap();
    for _ in 0..5 {
        y.s.tick();
    }
    y.s.sounds.push(Sound::new(Pos::new(4, 5, 1), level::SCREAM, SoundKind::Scream));
    y.s.tick();
    assert!(matches!(y.s.life.get(who).unwrap().mind.goal, Goal::Look(_)), "{:?}", y.s.life.get(who).unwrap().mind.goal);
    y.s.tick();
    assert_eq!(interrupted(&y.s.life.events, who).map(|e| e.1), Some(Why::Distracted));
}

#[test]
fn events_read_as_sentences() {
    let mut y = yard(2.0, 12.0);
    let agnes = y.person(10, Control::Ai);
    let you = y.person(14, Control::Player);
    y.s.things.get_mut(agnes).unwrap().name = Some("Agnes".into());
    y.start(agnes, Job::new(haul())).unwrap();
    y.start(you, Job::new(haul())).unwrap();
    y.s.life.cancel_job(agnes);
    y.run_until_done(you);
    let say = |y: &Yard, e: &LifeEvent| y.s.life.narrate(&y.s.things, e);
    let cut = LifeEvent::JobInterrupted { who: agnes, job: Box::new(Job::new(haul())), why: Why::Hungry };
    assert_eq!(say(&y, &cut), "Agnes breaks off the job: haul sacks (too hungry).");
    let end = LifeEvent::JobDone { who: you, job: Box::new(Job::new(haul())) };
    assert_eq!(say(&y, &end), "You finish the job: haul sacks.");
    // Both are about their worker, so a fast-forward can stop for them.
    assert_eq!((cut.who(), end.who()), (vec![agnes], vec![you]));
}
