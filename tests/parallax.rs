//! Terminal parallax in MapView: height scales the view, and doors on your
//! level show through what stands over them.

use tachyon::prelude::*;

/// Ground at level 0, standing level 1; a tower three levels tall east of the
/// centre, and a house south of it whose door (a thing) sits under a lintel.
fn scene() -> Scene {
    let mats = Materials::standard();
    let (granite, grass) = (mats.id("granite"), mats.id("grass"));
    let mut world = World::new(41, 31, 6, mats);
    for y in 0..31 {
        for x in 0..41 {
            world.set_tile(Pos::new(x, y, 0), Tile::Wall, granite);
            world.set_tile(Pos::new(x, y, 1), Tile::Floor, grass);
        }
    }
    for z in 1..=3 {
        world.set_tile(Pos::new(32, 10, z), Tile::Wall, granite);
    }
    // A house: walls at levels 1 and 2 around x 14..=24, y 18..=24; a flat roof at 3.
    for y in 18..=24 {
        for x in 14..=24 {
            let edge = x == 14 || x == 24 || y == 18 || y == 24;
            for z in 1..=2 {
                if edge {
                    world.set_tile(Pos::new(x, y, z), Tile::Wall, granite);
                }
            }
            world.set_tile(Pos::new(x, y, 3), Tile::Floor, granite);
        }
    }
    world.set_tile(Pos::new(19, 18, 1), Tile::Floor, grass); // the doorway; the wall above it (level 2) stays
    let mut things = Things::new();
    let door = things.add_kind(ThingKind::new("door", '+', Rgb(200, 140, 80), Layer::Furniture).blocking().door('\''));
    things.spawn(door, Pos::new(19, 18, 1));
    Scene::new(world, things, Clock::new(1.0, 12.0), 1)
}

fn draw(scene: &Scene, parallax: f32) -> Frame {
    draw_at(scene, parallax, Pos::new(20, 10, 1))
}

fn draw_at(scene: &Scene, parallax: f32, center: Pos) -> Frame {
    let mut view = MapView::new();
    view.center = center;
    view.parallax = parallax;
    view.lighting = false;
    let mut f = Frame::new(41, 31);
    let area = f.rect();
    view.draw(scene, &mut f, area);
    f
}

#[test]
fn a_tall_tower_swells_away_from_the_centre() {
    let s = scene();
    let flat = draw(&s, 0.0);
    let par = draw(&s, 0.09);
    // The slice shows the tower in its own column (screen x = 32 - 20 + 20).
    assert_eq!(flat.get(32, 15).ch, Materials::standard().get(Materials::standard().id("granite")).wall_glyph);
    // With parallax its top (height 3 above you) is drawn further east.
    let east = (33..=36).any(|x| par.get(x, 15).ch != flat.get(x, 15).ch);
    assert!(east, "the tower's top did not move outward");
}

#[test]
fn a_door_under_a_lintel_shows_on_your_level() {
    let s = scene();
    // Three steps north of the door the lintel's top lands on the door's cell...
    let center = Pos::new(19, 15, 1);
    let par = draw_at(&s, 0.09, center);
    // ...but the door is drawn there, highlighted, through it.
    let c = par.get(20, 18);
    let found = c.ch == '+' && c.bg == Rgb(70, 50, 20);
    assert!(found, "the door was hidden by the building");
}

#[test]
fn covered_cuts_away_the_levels_above() {
    let s = scene();
    assert!(!MapView::covered(&s.world, Pos::new(20, 10, 1)));
    assert!(MapView::covered(&s.world, Pos::new(20, 21, 1)), "under the house roof");
}

#[test]
fn the_camera_glides_and_settles() {
    let s = scene();
    let mut view = MapView::new();
    view.parallax = 0.05;
    view.center = Pos::new(20, 10, 1);
    let mut f = Frame::new(41, 31);
    let area = f.rect();
    view.draw(&s, &mut f, area);
    assert!(view.settled());
    view.center = Pos::new(24, 10, 1);
    view.draw(&s, &mut f, area);
    assert!(!view.settled(), "the camera should still be on its way");
    for _ in 0..20 {
        view.draw(&s, &mut f, area);
    }
    assert!(view.settled());
}
