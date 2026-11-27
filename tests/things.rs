//! The position index of `Things`, and what creatures notice through it.

use tachyon::life::mind::Control;
use tachyon::life::species;
use tachyon::prelude::*;

#[test]
fn near_matches_a_scan_of_everything_after_many_changes() {
    let mut things = Things::new();
    let kind = things.add_kind(ThingKind::new("pebble", '.', Rgb::WHITE, Layer::Item));
    let mut rng = Rng::new(11);
    // Positions straddle several squares of the index, and zero.
    let spot = |rng: &mut Rng| Pos::new(rng.range(-20, 80), rng.range(-20, 80), rng.range(0, 3));
    let mut ids = Vec::new();
    for step in 0..6000 {
        match rng.below(10) {
            0..=3 => {
                let p = spot(&mut rng);
                ids.push(things.spawn(kind, p));
            }
            4..=7 if !ids.is_empty() => {
                let id = ids[rng.below(ids.len() as u32) as usize];
                let p = spot(&mut rng);
                things.move_to(id, p);
            }
            _ if !ids.is_empty() => {
                let id = ids.swap_remove(rng.below(ids.len() as u32) as usize);
                things.despawn(id);
            }
            _ => {}
        }
        if step % 20 != 0 {
            continue;
        }
        let (at, r) = (spot(&mut rng), rng.range(0, 40));
        let sorted = |mut v: Vec<(u32, u32)>| {
            v.sort_unstable();
            v
        };
        let near = sorted(things.near(at, r).map(|(id, _)| (id.index, id.gen)).collect());
        let scan = sorted(
            things
                .iter()
                .filter(|(_, t)| t.pos().z == at.z && t.pos().dist2d(at) <= r)
                .map(|(id, _)| (id.index, id.gen))
                .collect(),
        );
        assert_eq!(near, scan, "step {step}, radius {r} round {at:?}");
    }
    assert!(things.len() > 500, "the test should end with plenty of things");
}

/// What happens to a mixed crowd over 200 ticks, as text.
fn crowd(seed: u64) -> Vec<String> {
    let mats = Materials::standard();
    let (granite, grass) = (mats.id("granite"), mats.id("grass"));
    let mut world = World::new(48, 48, 3, mats);
    for y in 0..48 {
        for x in 0..48 {
            world.set_tile(Pos::new(x, y, 0), Tile::Wall, granite);
            world.set_tile(Pos::new(x, y, 1), Tile::Floor, grass);
        }
    }
    let mut s = Scene::new(world, Things::new(), Clock::new(2.0, 12.0), seed);
    let kind = s.things.add_kind(ThingKind::new("beast", 'b', Rgb::WHITE, Layer::Creature));
    let sp: Vec<_> = [species::human(), species::dog(), species::cat(), species::rat()].into_iter().map(|sp| s.life.add_species(sp)).collect();
    let mut rng = Rng::new(seed);
    // More than the creature count up to which they are simply scanned (64).
    for n in 0..90 {
        let id = s.things.spawn(kind, Pos::new(rng.range(0, 48), rng.range(0, 48), 1));
        s.life.add(id, sp[n % 4], Control::Ai, (n % 3) as u16).needs.hunger = rng.f32();
    }
    let mut log = Vec::new();
    for _ in 0..200 {
        s.tick();
        log.extend(s.life.events.drain(..).map(|e| format!("{e:?}")));
    }
    log
}

#[test]
fn the_same_seed_gives_the_same_events() {
    let a = crowd(21);
    assert!(!a.is_empty(), "nothing happened");
    assert_eq!(a, crowd(21));
}
