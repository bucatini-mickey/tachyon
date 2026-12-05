//! Eating, drinking and falling asleep as jobs (`life/chore.rs`, step 7 of
//! SKILLS_AND_TIME): they take the time their size gives, the meal is eaten
//! bit by bit, and a day in a village still gets everyone fed, watered and
//! to bed.

use tachyon::life::job::Why;
use tachyon::life::Creature;
use tachyon::life::mind::{Control, Routine, Task};
use tachyon::life::species;
use tachyon::prelude::*;

/// Open ground (granite at z = 0, grass at z = 1) on a clock of two seconds a
/// tick that starts at noon, with a day of `day_secs`.
fn field(w: i32, h: i32, day_secs: f64) -> Scene {
    let mats = Materials::standard();
    let (granite, grass) = (mats.id("granite"), mats.id("grass"));
    let mut world = World::new(w, h, 4, mats);
    for y in 0..h {
        for x in 0..w {
            world.set_tile(Pos::new(x, y, 0), Tile::Wall, granite);
            world.set_tile(Pos::new(x, y, 1), Tile::Floor, grass);
        }
    }
    let mut clock = Clock::new(2.0, 12.0);
    clock.day_secs = day_secs;
    let mut s = Scene::new(world, Things::new(), clock, 5);
    s.sim.fluids = false;
    let water = s.world.mats.id("water");
    s.life.drinkable.push(water);
    s
}

fn pond(s: &mut Scene, cells: &[(i32, i32)]) {
    let water = s.world.mats.id("water");
    for &(x, y) in cells {
        s.world.set_tile(Pos::new(x, y, 1), Tile::Open, AIR);
        s.world.set_fluid(Pos::new(x, y, 1), water, FULL);
    }
}

/// Someone at (5, 5) of a field, and what they need.
struct Scene1 {
    s: Scene,
    who: ThingId,
}

fn one(day_secs: f64) -> Scene1 {
    let mut s = field(30, 12, day_secs);
    let person = s.things.add_kind(ThingKind::new("person", '@', Rgb::WHITE, Layer::Creature).blocking());
    let human = s.life.add_species(species::human());
    let who = s.things.spawn(person, Pos::new(5, 5, 1));
    s.life.add(who, human, Control::Ai, 1);
    Scene1 { s, who }
}

impl Scene1 {
    /// Ticks until `done` is seen among the events (at most `limit`), or None.
    fn ticks_until(&mut self, limit: u32, done: impl Fn(&LifeEvent) -> bool) -> Option<u32> {
        for n in 1..=limit {
            self.s.tick();
            let seen = self.s.life.events.iter().any(&done);
            self.s.life.events.clear();
            if seen {
                return Some(n);
            }
        }
        None
    }

    fn me(&self) -> &Creature {
        self.s.life.get(self.who).unwrap()
    }
}

/// Ticks a hungry person takes to eat `nutrition` of food at their elbow.
fn ticks_to_eat(nutrition: f32, day_secs: f64) -> u32 {
    let mut t = one(day_secs);
    let food = t.s.things.add_kind(ThingKind::new("food", '%', Rgb::WHITE, Layer::Item).food(nutrition, false));
    t.s.things.spawn(food, Pos::new(6, 5, 1));
    t.s.life.get_mut(t.who).unwrap().needs.hunger = 0.9;
    t.ticks_until(4000, |e| matches!(e, LifeEvent::Ate { .. })).expect("it ate")
}

#[test]
fn a_big_meal_takes_longer_than_a_snack() {
    let (snack, ordinary, feast) = (ticks_to_eat(0.05, 86400.0), ticks_to_eat(0.3, 86400.0), ticks_to_eat(0.6, 86400.0));
    // Two seconds a tick: a snack in seconds, a feast in tens of minutes.
    assert!(snack * 2 <= 60, "a snack took {snack} ticks");
    assert!(snack > 1, "a snack is not an instant any more");
    assert!(ordinary > 3 * snack && feast > ordinary, "{snack} < {ordinary} < {feast}");
    let minutes = f64::from(feast) * 2.0 / 60.0;
    assert!((10.0..60.0).contains(&minutes), "a feast took {minutes:.0} minutes");
}

#[test]
fn a_trivially_small_meal_takes_one_tick_as_it_always_did() {
    // Before this step the creature at the food's side ate on the first tick.
    assert_eq!(ticks_to_eat(0.001, 86400.0), 1);
}

#[test]
fn a_shorter_day_shortens_the_meal_with_it() {
    let (long, short) = (f64::from(ticks_to_eat(0.5, 86400.0)), f64::from(ticks_to_eat(0.5, 43200.0)));
    assert!((long / short - 2.0).abs() < 0.1, "{long} ticks in a day of 24 h, {short} in a day of 12 h");
}

#[test]
fn a_meal_broken_off_keeps_what_was_eaten() {
    let mut t = one(86400.0);
    let bread = t.s.things.add_kind(ThingKind::new("bread", '%', Rgb::WHITE, Layer::Item).food(0.5, false));
    let loaf = t.s.things.spawn(bread, Pos::new(6, 5, 1));
    t.s.life.get_mut(t.who).unwrap().needs.hunger = 0.8;
    // Eat until about half of it is down.
    let mut ticks = 0;
    while t.me().mind.job.as_ref().map_or(true, |j| j.progress < 0.5) {
        t.s.tick();
        ticks += 1;
        assert!(ticks < 2000, "never got half way: {:?}", t.me().mind.goal);
    }
    let half = t.me().needs.hunger;
    assert!((half - 0.55).abs() < 0.03, "hunger {half:.3} half way through 0.5 of bread from 0.8");
    assert!(t.s.things.get(loaf).is_some(), "the loaf is not gone before the last bite");

    // Struck: the meal is broken off with what has been eaten eaten.
    t.s.life.events.clear();
    t.s.life.get_mut(t.who).unwrap().mind.alarmed = true;
    t.s.tick();
    let why = t.s.life.events.iter().find_map(|e| match e {
        LifeEvent::JobInterrupted { why, job, .. } => Some((*why, job.spec.name.clone(), job.progress)),
        _ => None,
    });
    let (why, name, kept) = why.expect("the meal was broken off");
    assert_eq!((why, name.as_str()), (Why::Danger, "eat"));
    assert!((0.5..0.52).contains(&kept), "progress kept {kept}");
    assert!(!t.s.life.events.iter().any(|e| matches!(e, LifeEvent::Ate { .. })), "not eaten up");
    assert!(t.s.things.get(loaf).is_some(), "the rest of the loaf is still there");
    assert!((t.me().needs.hunger - half).abs() < 0.01, "what was eaten stays eaten: {} -> {}", half, t.me().needs.hunger);

    // Back to the loaf: it picks the meal up where it left off, so in all it
    // takes 0.5 off and the loaf is gone (not 0.75 off, for eating the first
    // half twice).
    t.ticks_until(2000, |e| matches!(e, LifeEvent::Ate { .. })).expect("it finished the loaf");
    assert!(t.s.things.get(loaf).is_none());
    let end = t.me().needs.hunger;
    assert!((end - 0.30).abs() < 0.03, "hunger {end:.3}, from 0.8 less a loaf of 0.5");
}

#[test]
fn a_starving_creature_may_finish_its_meal() {
    // Hunger at 0.95 is "starving", too much to work through; but eating is
    // how it is met, so the meal is not broken off by it.
    let mut t = one(86400.0);
    let food = t.s.things.add_kind(ThingKind::new("food", '%', Rgb::WHITE, Layer::Item).food(0.5, false));
    t.s.things.spawn(food, Pos::new(6, 5, 1));
    t.s.life.get_mut(t.who).unwrap().needs.hunger = 0.95;
    let n = t.ticks_until(4000, |e| matches!(e, LifeEvent::Ate { .. } | LifeEvent::JobInterrupted { .. }));
    assert!(n.is_some() && t.me().needs.hunger < 0.5, "hunger {}", t.me().needs.hunger);
}

#[test]
fn a_long_drink_takes_longer_than_a_sip() {
    let ticks = |thirst: f32| {
        let mut t = one(86400.0);
        pond(&mut t.s, &[(6, 5), (7, 5), (6, 6), (7, 6)]);
        t.s.life.get_mut(t.who).unwrap().needs.thirst = thirst;
        let n = t.ticks_until(1000, |e| matches!(e, LifeEvent::Drank(_))).expect("it drank");
        assert!(t.me().needs.thirst < 0.05, "quenched: {}", t.me().needs.thirst);
        n
    };
    let (sip, long) = (ticks(0.4), ticks(0.9));
    assert!(long > sip + 20, "{sip} ticks for 0.4, {long} for 0.9");
    // 0.9 of thirst at a minute per 0.35: about two and a half minutes.
    assert!((60..100).contains(&long), "{long} ticks");
}

#[test]
fn falling_asleep_takes_minutes_and_longer_when_rested() {
    let ticks = |fatigue: f32| {
        let mut t = one(86400.0);
        let c = t.s.life.get_mut(t.who).unwrap();
        c.needs.fatigue = fatigue;
        // Bedtime all day, wherever it stands.
        c.mind.routine = Routine::new().with(0.0, 24.0, Task::Sleep { at: None });
        let n = t.ticks_until(2000, |e| matches!(e, LifeEvent::FellAsleep(_))).expect("it fell asleep");
        assert!(t.me().mind.asleep);
        n
    };
    let (worn, rested) = (ticks(0.95), ticks(0.2));
    assert!(worn * 2 > 60 && worn * 2 < 5 * 60, "worn out: {worn} ticks");
    assert!(rested > worn + 100, "{worn} ticks worn out, {rested} rested");
}

#[test]
fn a_sleeper_disturbed_while_dropping_off_is_not_asleep() {
    let mut t = one(86400.0);
    let c = t.s.life.get_mut(t.who).unwrap();
    c.needs.fatigue = 0.9;
    c.mind.routine = Routine::new().with(0.0, 24.0, Task::Sleep { at: None });
    for _ in 0..20 {
        t.s.tick();
    }
    let before = t.me().mind.job.as_ref().map(|j| j.progress).expect("lying down, dropping off");
    assert!(!t.me().mind.asleep && before > 0.0);
    t.s.life.events.clear();
    t.s.life.get_mut(t.who).unwrap().mind.alarmed = true;
    t.s.tick();
    let broke = t.s.life.events.iter().any(|e| matches!(e, LifeEvent::JobInterrupted { why: Why::Danger, .. }));
    assert!(broke && !t.me().mind.asleep, "it started up, not asleep");
    // It is still bedtime, so it lies down again, but the drowsiness is lost
    // (and `unfinished` has nothing of it).
    assert!(t.me().mind.job.as_ref().map_or(true, |j| j.progress < before), "starts afresh");
    assert!(t.me().mind.unfinished.is_none());
}

/// Three villagers on a field: a larder, a pond, a bed each, and the
/// sandbox's sort of day (bed 22:00 to 6:30, about the village otherwise).
/// Goes through a whole day and checks each was fed, watered and put to bed,
/// without ever being badly hungry or thirsty.
#[test]
fn villagers_still_eat_drink_and_sleep_through_a_day() {
    let mut s = field(40, 20, 86400.0);
    s.clock = Clock::new(2.0, 6.0);
    let person = s.things.add_kind(ThingKind::new("person", '@', Rgb::WHITE, Layer::Creature).blocking());
    let bed = s.things.add_kind(ThingKind::new("bed", 'O', Rgb::WHITE, Layer::Furniture).bed());
    let larder = s.things.add_kind(ThingKind::new("larder", 'L', Rgb::WHITE, Layer::Furniture).food(0.5, false).stocked());
    let human = s.life.add_species(species::human());
    pond(&mut s, &[(30, 4), (31, 4), (30, 5), (31, 5)]);
    s.things.spawn(larder, Pos::new(20, 10, 1));
    let village = Pos::new(18, 9, 1);
    let mut folk = Vec::new();
    for k in 0..3 {
        let home = Pos::new(4 + 2 * k, 3, 1);
        s.things.spawn(bed, home);
        let id = s.things.spawn(person, Pos::new(15 + k, 8, 1));
        let c = s.life.add(id, human, Control::Ai, 1);
        c.mind.home = Some(home);
        c.mind.routine = Routine::new().with(22.0, 6.5, Task::Sleep { at: Some(home) }).with(6.5, 22.0, Task::Wander { around: village, radius: 6 });
        folk.push(id);
    }
    let mut ate = [0u32; 3];
    let mut drank = [0u32; 3];
    let mut slept = [0u32; 3];
    let mut worst = 0.0f32;
    for _ in 0..43200 {
        s.tick();
        for e in s.life.events.drain(..) {
            let at = |w: ThingId| folk.iter().position(|&f| f == w);
            match e {
                LifeEvent::Ate { who, .. } => ate[at(who).unwrap()] += 1,
                LifeEvent::Drank(who) => drank[at(who).unwrap()] += 1,
                LifeEvent::FellAsleep(who) => slept[at(who).unwrap()] += 1,
                _ => {}
            }
        }
        for &f in &folk {
            let n = &s.life.get(f).unwrap().needs;
            worst = worst.max(n.hunger).max(n.thirst);
        }
    }
    for (k, &f) in folk.iter().enumerate() {
        let c = s.life.get(f).unwrap();
        assert!(c.alive, "villager {k} died");
        assert!(ate[k] >= 1 && drank[k] >= 2 && slept[k] >= 1, "villager {k}: ate {} drank {} slept {}", ate[k], drank[k], slept[k]);
    }
    assert!(worst < 0.9, "someone got to hunger or thirst {worst:.2}");
}
