//! What creatures can make out by the light there is.

use tachyon::life::ai::notices;
use tachyon::life::mind::{Control, Goal};
use tachyon::life::species;
use tachyon::prelude::*;
use tachyon::sim::light::light_level;

const NOON: f64 = 12.0;
const MIDNIGHT: f64 = 0.0;

/// A 30 x 9 floor of stone at z = 1; with `cellar`, roofed over in rock so no
/// daylight gets in. One tick has run, so the sky light is worked out.
fn room(cellar: bool, hour: f64) -> Scene {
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
    let mut s = Scene::new(world, Things::new(), Clock::new(2.0, hour), 5);
    s.tick();
    s
}

/// Something standing still (no mind of its own) of the species given.
fn stand(s: &mut Scene, sp: tachyon::life::species::Species, p: Pos) -> ThingId {
    let kind = s.things.add_kind(ThingKind::new(&sp.name, '@', Rgb::WHITE, Layer::Creature));
    let sp = s.life.add_species(sp);
    let id = s.things.spawn(kind, p);
    s.life.add(id, sp, Control::Player, 1);
    id
}

fn lamp(s: &mut Scene, brightness: u8, p: Pos) {
    let c = Rgb(brightness, brightness, brightness);
    let kind = s.things.add_kind(ThingKind::new("lamp", '*', c, Layer::Item).light(c, false));
    s.things.spawn(kind, p);
}

fn sees_it(s: &Scene, viewer: ThingId, target: ThingId) -> bool {
    let at = s.things.get(target).unwrap().pos();
    notices(&s.life, &s.world, &s.things, s.clock.daylight().brightness(), viewer, at)
}

#[test]
fn a_man_in_an_unlit_cellar_is_noticed_only_with_a_lamp_or_close_by() {
    let mut s = room(true, NOON);
    let guard = stand(&mut s, species::human(), Pos::new(5, 4, 1));
    let man = stand(&mut s, species::human(), Pos::new(11, 4, 1));
    let near = stand(&mut s, species::human(), Pos::new(6, 5, 1));
    assert_eq!(light_level(&s.world, &s.things, s.clock.daylight().brightness(), Pos::new(11, 4, 1)), 0.0);
    assert!(!sees_it(&s, guard, man), "noticed 6 cells off in the dark");
    assert!(sees_it(&s, guard, near), "not noticed right beside");
    lamp(&mut s, 220, Pos::new(11, 4, 1));
    assert!(sees_it(&s, guard, man), "not noticed with a lantern");
}

#[test]
fn a_wall_keeps_lamplight_off() {
    let mut s = room(true, NOON);
    let granite = s.world.mats.id("granite");
    lamp(&mut s, 255, Pos::new(14, 4, 1));
    let day = s.clock.daylight().brightness();
    let lit = light_level(&s.world, &s.things, day, Pos::new(11, 4, 1));
    assert!(lit > 0.5, "{lit}");
    for y in 0..9 {
        s.world.set_tile(Pos::new(12, y, 1), Tile::Wall, granite);
    }
    assert_eq!(light_level(&s.world, &s.things, day, Pos::new(11, 4, 1)), 0.0);
}

#[test]
fn firelight_shows_what_is_near_it() {
    let mut s = room(true, NOON);
    let guard = stand(&mut s, species::human(), Pos::new(5, 4, 1));
    let man = stand(&mut s, species::human(), Pos::new(11, 4, 1));
    let i = s.world.idx(13, 4, 1);
    s.world.fire[i] = 100;
    assert!(sees_it(&s, guard, man));
}

#[test]
fn a_cat_notices_a_rat_that_a_man_does_not() {
    let mut s = room(true, NOON);
    let man = stand(&mut s, species::human(), Pos::new(5, 3, 1));
    let cat = stand(&mut s, species::cat(), Pos::new(5, 5, 1));
    let rat = stand(&mut s, species::rat(), Pos::new(11, 4, 1));
    lamp(&mut s, 40, Pos::new(13, 4, 1)); // a very dim glow two cells beyond it
    assert!(sees_it(&s, cat, rat));
    assert!(!sees_it(&s, man, rat));
}

#[test]
fn daylight_and_an_open_night_sky_are_enough_to_see_by() {
    for hour in [NOON, MIDNIGHT] {
        let mut s = room(false, hour);
        let a = stand(&mut s, species::human(), Pos::new(5, 4, 1));
        let b = stand(&mut s, species::human(), Pos::new(15, 4, 1));
        assert!(sees_it(&s, a, b), "hour {hour}");
    }
}

#[test]
fn a_hungry_cat_hunts_only_the_rat_it_can_make_out() {
    // The same through the AI: in pitch dark the rat 6 cells off is not
    // hunted, by a dim glow it is.
    for glow in [false, true] {
        let mut s = room(true, NOON);
        let rat = stand(&mut s, species::rat(), Pos::new(11, 4, 1));
        if glow {
            lamp(&mut s, 40, Pos::new(13, 4, 1));
        }
        let kind = s.things.add_kind(ThingKind::new("cat", 'c', Rgb::WHITE, Layer::Creature));
        let sp = s.life.add_species(species::cat());
        let cat = s.things.spawn(kind, Pos::new(5, 4, 1));
        s.life.add(cat, sp, Control::Ai, 2).needs.hunger = 0.7;
        s.tick();
        let goal = s.life.get(cat).unwrap().mind.goal.clone();
        assert_eq!(goal == Goal::Attack(rat), glow, "glow {glow}: {goal:?}");
    }
}
