//! Creatures answering what they see happen (`life::stimulus`).

use tachyon::life::mind::{Control, Goal};
use tachyon::life::species;
use tachyon::life::stimulus::{Response, StimKind};
use tachyon::prelude::*;

/// A 30 x 9 stone floor at noon; with `cellar`, roofed in rock so it is dark.
fn room(cellar: bool) -> Scene {
    let mats = Materials::standard();
    let granite = mats.id("granite");
    let mut world = World::new(30, 9, 4, mats);
    for y in 0..9 {
        for x in 0..30 {
            world.set_tile(Pos::new(x, y, 0), Tile::Wall, granite);
            world.set_tile(Pos::new(x, y, 1), Tile::Floor, granite);
            if cellar {
                world.set_tile(Pos::new(x, y, 2), Tile::Wall, granite);
            }
        }
    }
    let mut s = Scene::new(world, Things::new(), Clock::new(1.0, 12.0), 5);
    s.tick();
    s
}

fn person(s: &mut Scene, p: Pos, control: Control, faction: u16, courage: f32) -> ThingId {
    let kind = s.things.add_kind(ThingKind::new("person", '@', Rgb::WHITE, Layer::Creature).blocking());
    let sp = s.life.add_species(species::human());
    let id = s.things.spawn(kind, p);
    s.life.add(id, sp, control, faction).temperament.courage = courage;
    id
}

/// Run `n` ticks and gather what `who` said it would do about what it saw.
fn watch(s: &mut Scene, who: ThingId, n: u32) -> Vec<(StimKind, Response)> {
    let mut out = Vec::new();
    for _ in 0..n {
        s.tick();
        for e in s.life.events.drain(..) {
            if let LifeEvent::Reacts { who: w, to, how } = e {
                if w == who {
                    out.push((to, how));
                }
            }
        }
    }
    out
}

fn at(s: &Scene, id: ThingId) -> Pos {
    s.things.get(id).unwrap().pos()
}

/// A guard at (5, 4) and a stranger at (13, 4) who dies of cold on the next tick.
fn death_scene(cellar: bool, wall: bool) -> (Scene, ThingId, Pos) {
    let mut s = room(cellar);
    if wall {
        let granite = s.world.mats.id("granite");
        for y in 0..9 {
            s.world.set_tile(Pos::new(9, y, 1), Tile::Wall, granite);
        }
    }
    let guard = person(&mut s, Pos::new(5, 4, 1), Control::Ai, 1, 0.8);
    let body = Pos::new(13, 4, 1);
    let stranger = person(&mut s, body, Control::Player, 2, 0.5);
    s.life.get_mut(stranger).unwrap().needs.temp = 10.0;
    (s, guard, body)
}

#[test]
fn a_guard_walks_to_a_body_it_can_see() {
    let (mut s, guard, body) = death_scene(false, false);
    // A few ticks: it looks about on its think tick, not every tick.
    let did = watch(&mut s, guard, 10);
    assert_eq!(did, [(StimKind::Died, Response::Investigate)]);
    let mut closest = at(&s, guard).dist2d(body);
    for _ in 0..20 {
        s.tick();
        closest = closest.min(at(&s, guard).dist2d(body));
    }
    assert!(closest <= 1, "only got to {closest} cells");
    assert!(watch(&mut s, guard, 60).is_empty(), "the same body is not news twice");
}

#[test]
fn no_one_goes_to_a_body_behind_a_wall_or_in_the_dark() {
    for (cellar, wall) in [(false, true), (true, false)] {
        let (mut s, guard, body) = death_scene(cellar, wall);
        assert!(watch(&mut s, guard, 20).is_empty(), "cellar {cellar}, wall {wall}");
        assert_ne!(s.life.get(guard).unwrap().mind.goal, Goal::Investigate(body));
    }
}

#[test]
fn the_timid_flee_a_fight_the_bold_stop_to_watch() {
    let mut s = room(false);
    let a = person(&mut s, Pos::new(15, 4, 1), Control::Player, 2, 0.5);
    let b = person(&mut s, Pos::new(16, 4, 1), Control::Player, 3, 0.5);
    let timid = person(&mut s, Pos::new(10, 2, 1), Control::Ai, 1, 0.1);
    let bold = person(&mut s, Pos::new(10, 6, 1), Control::Ai, 1, 0.9);
    let (t0, b0) = (at(&s, timid), at(&s, bold));
    assert!(s.life.attack(&s.things, a, b).is_some() || !s.life.events.is_empty(), "a blow was struck");
    s.tick();
    let events: Vec<_> = s.life.events.drain(..).collect();
    let did = |who| events.iter().find_map(|e| match e {
        LifeEvent::Reacts { who: w, how, .. } if *w == who => Some(*how),
        _ => None,
    });
    assert_eq!(did(timid), Some(Response::Flee), "{events:?}");
    assert_eq!(did(bold), Some(Response::Look), "{events:?}");
    for _ in 0..6 {
        s.tick();
    }
    let fight = Pos::new(16, 4, 1);
    assert!(at(&s, timid).dist2d(fight) > t0.dist2d(fight), "the timid one got no further off");
    assert_eq!(at(&s, bold), b0, "the watcher stays where it is");
}

#[test]
fn a_sleeper_does_not_react_to_a_sight() {
    let mut s = room(false);
    let guard = person(&mut s, Pos::new(5, 4, 1), Control::Ai, 1, 0.8);
    let c = s.life.get_mut(guard).unwrap();
    c.mind.asleep = true;
    c.needs.fatigue = 0.9;
    // Put in directly, so there is no noise to wake it.
    let stranger = person(&mut s, Pos::new(9, 4, 1), Control::Player, 2, 0.5);
    s.life.stimuli.add(StimKind::Died, Pos::new(9, 4, 1), None, Some(stranger));
    assert!(watch(&mut s, guard, 20).is_empty());
    assert!(s.life.get(guard).unwrap().mind.asleep);
}

#[test]
fn fire_and_fighting_replay_the_same_from_the_same_seed() {
    let run = || {
        let mut s = room(false);
        let wood = s.world.mats.id("wood");
        s.world.set_tile(Pos::new(20, 4, 1), Tile::Wall, wood);
        let a = person(&mut s, Pos::new(10, 4, 1), Control::Ai, 2, 0.5);
        let b = person(&mut s, Pos::new(11, 4, 1), Control::Ai, 3, 0.5);
        for k in 0..6 {
            person(&mut s, Pos::new(3 + k * 4, 1 + (k % 2) * 6, 1), Control::Ai, 1, k as f32 / 5.0);
        }
        s.life.attack(&s.things, a, b);
        assert!(s.world.ignite(Pos::new(20, 4, 1)));
        let mut log = Vec::new();
        for _ in 0..120 {
            s.tick();
            log.extend(s.life.events.drain(..).map(|e| format!("{e:?}")));
        }
        log
    };
    let first = run();
    assert!(first.iter().any(|e| e.contains("to: Fire")), "nobody noticed the fire");
    assert!(first.iter().any(|e| e.contains("Reacts") && e.contains("Struck")), "nobody noticed the fight");
    assert_eq!(first, run());
}
