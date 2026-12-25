//! Terminal parallax in MapView: height scales the view, doors on your level
//! show through what stands over them, each cell remembers what it showed, and
//! a ship is drawn with the sea under her.

use tachyon::craft::{self, Craft, HullSpec};
use tachyon::prelude::*;
use tachyon::sea::{Sea, SeaSettings};
use tachyon::view::Met;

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

// ---- what was shown, the overlays' projection, and what the slice draws too -----------------

fn cells(f: &Frame) -> Vec<Cell> {
    (0..f.height()).flat_map(|y| (0..f.width()).map(move |x| (x, y))).map(|(x, y)| f.get(x, y)).collect()
}

/// A view on `center` with parallax `k`, unlit, after one draw into a 41 x 31 frame.
fn drawn(scene: &Scene, k: f32, center: Pos) -> (MapView, Frame) {
    let mut view = MapView::new();
    view.center = center;
    view.parallax = k;
    view.lighting = false;
    let mut f = Frame::new(41, 31);
    let area = f.rect();
    view.draw(scene, &mut f, area);
    (view, f)
}

const CENTER: Pos = Pos::new(20, 10, 1);

/// Every view cell that showed `at`.
fn showing(view: &MapView, at: Pos) -> Vec<(i32, i32)> {
    (0..31).flat_map(|sy| (0..41).map(move |sx| (sx, sy))).filter(|&(sx, sy)| view.shown(sx, sy).is_some_and(|s| s.at == at && s.met != Met::Nothing)).collect()
}

#[test]
fn each_cell_remembers_what_it_showed() {
    let s = scene();
    let (view, _) = drawn(&s, 0.09, CENTER);
    // The tower's top (three levels up) is shown further out than the slice's column.
    let top: Vec<(i32, i32)> = showing(&view, Pos::new(32, 10, 3)).into_iter().filter(|&(x, y)| view.shown(x, y).unwrap().met == Met::Top).collect();
    assert!(!top.is_empty() && top.iter().all(|&(sx, _)| sx > 32), "{top:?}");
    let t = view.shown(top[0].0, top[0].1).unwrap();
    assert_eq!((t.met, t.height), (Met::Top, 3.0));
    // Under it on the view's own level is open ground, not the tower.
    assert_eq!(t.floor, Pos::new(top[0].0, top[0].1 - 5, 1));
    // The door under its lintel is shown as itself, on the floor.
    let (view, _) = drawn(&s, 0.09, Pos::new(19, 15, 1));
    let door = view.shown(20, 18).unwrap();
    assert_eq!((door.at, door.met, door.height), (Pos::new(19, 18, 1), Met::Ground, 0.0));
    // The slice keeps nothing: there the cell is simply where it is on the screen.
    let (view, _) = drawn(&s, 0.0, CENTER);
    assert!(view.shown(0, 0).is_none() && view.meets(0, 0, 0.0).is_none() && view.project(0.0, 0.0, 0.0).is_none());
}

#[test]
fn a_thing_is_met_where_it_stands() {
    let mut s = scene();
    let pole = s.things.add_kind(ThingKind::new("post", 'I', Rgb(200, 200, 200), Layer::Furniture));
    s.things.spawn(pole, Pos::new(36, 24, 1));
    let (view, f) = drawn(&s, 0.09, CENTER);
    // Its foot shows the ground where the slice has it; the post itself stands a cell further out.
    let at = Pos::new(36, 24, 1);
    let found: Vec<(i32, i32)> = showing(&view, at).into_iter().filter(|&(x, y)| view.shown(x, y).unwrap().met == Met::Thing).collect();
    assert_eq!(found, vec![(37, 30)], "the post is nowhere");
    assert_eq!(f.get(37, 30).ch, 'I');
    assert_eq!(view.shown(36, 29).unwrap().floor, at);
}

#[test]
fn project_and_meets_go_both_ways() {
    let s = scene();
    let (view, _) = drawn(&s, 0.05, CENTER);
    // At the floor the view is the slice: cell (sx, sy) is center less half the view.
    for (sx, sy) in [(0, 0), (20, 15), (40, 30), (7, 22)] {
        assert_eq!(view.meets(sx, sy, 0.0), Some((sx, sy - 5)));
        assert_eq!(view.shown(sx, sy).unwrap().floor, Pos::new(sx, sy - 5, 1));
        for h in [-3.0, 2.0, 6.0] {
            let (x, y) = view.meets(sx, sy, h).unwrap();
            let (bx, by) = view.project(x as f32, y as f32, h).unwrap();
            assert!((bx - sx).abs() <= 1 && (by - sy).abs() <= 1, "({sx},{sy}) at {h}: ({bx},{by})");
        }
    }
    // Higher is further from the middle, lower nearer.
    let at = |h: f32| view.project(36.0, 22.0, h).unwrap().0;
    assert!(at(6.0) > at(0.0) && at(0.0) > at(-4.0), "{} {} {}", at(6.0), at(0.0), at(-4.0));
}

#[test]
fn switching_parallax_leaves_no_trace_in_either_view() {
    // Night, with a lantern four levels up: only the parallax view draws that high, so only it
    // lights from that high.
    let mut s = scene();
    s.clock = Clock::new(1.0, 0.0);
    let lamp = s.things.add_kind(ThingKind::new("lamp", '*', Rgb(255, 220, 150), Layer::Item).light(Rgb(255, 200, 120), true));
    let id = s.things.spawn(lamp, Pos::new(31, 10, 5));
    s.things.get_mut(id).unwrap().lit = true;
    s.tick();
    let after = |ks: &[f32]| {
        let mut view = MapView::new();
        view.center = CENTER;
        let mut f = Frame::new(41, 31);
        let area = f.rect();
        for &k in ks {
            view.parallax = k;
            view.draw(&s, &mut f, area);
        }
        cells(&f)
    };
    assert_ne!(after(&[0.0]), after(&[0.09]));
    assert_eq!(after(&[0.0]), after(&[0.09, 0.0]), "the slice after parallax");
    assert_eq!(after(&[0.09]), after(&[0.0, 0.09]), "parallax after the slice");
}

#[test]
fn the_cursor_and_marks_show_on_open_air() {
    let s = scene();
    let mut view = MapView::new();
    view.center = Pos::new(20, 10, 5);
    view.depth = 0;
    view.parallax = 0.05;
    view.lighting = false;
    view.cursor = Some(Pos::new(20, 10, 5));
    view.marks = vec![Pos::new(24, 10, 5)];
    let mut f = Frame::new(41, 31);
    let area = f.rect();
    view.draw(&s, &mut f, area);
    assert_eq!(view.shown(20, 15).unwrap().met, Met::Nothing);
    assert_eq!((f.get(20, 15).ch, f.get(20, 15).bg), ('X', Rgb(240, 210, 60)));
    assert_ne!(f.get(24, 15).bg, f.get(23, 15).bg, "the mark");
}

#[test]
fn smoke_and_rain_are_drawn_as_in_the_slice() {
    let mut s = scene();
    s.tick();
    let smoke = s.world.mats.id("smoke");
    for x in 8..=12 {
        let i = s.world.idx(x, 10, 1);
        s.world.gas[i] = 255;
        s.world.gas_mat[i] = smoke;
    }
    let (_, flat) = drawn(&s, 0.0, CENTER);
    let (_, par) = drawn(&s, 0.05, CENTER);
    for x in 9..=11 {
        assert_eq!(par.get(x, 15).ch, flat.get(x, 15).ch, "smoke at {x}");
        assert_eq!(par.get(x, 15).ch, '▒');
    }
    // Rain on everything open to the sky, the same streaks on the same open ground.
    s.world.rain = 1.0;
    let (_, flat) = drawn(&s, 0.0, CENTER);
    let (_, par) = drawn(&s, 0.05, CENTER);
    let streaks = |f: &Frame| (0..31).flat_map(|y| (0..41).map(move |x| (x, y))).filter(|&(x, y)| matches!(f.get(x, y).ch, '|' | '/' | '\\' | ',' | '-')).count();
    assert!(streaks(&flat) > 40, "{}", streaks(&flat));
    assert!(streaks(&par) * 3 > streaks(&flat) * 2, "parallax {} against {}", streaks(&par), streaks(&flat));
    let same = |x: i32, y: i32| flat.get(x, y).ch == par.get(x, y).ch;
    assert!((0..9).all(|y| (0..15).all(|x| same(x, y))), "open ground near the middle of the west side");
}

#[test]
fn a_burning_wall_keeps_the_flames() {
    let mut s = scene();
    let i = s.world.idx(32, 10, 3);
    s.world.fire[i] = 1000;
    let (view, f) = drawn(&s, 0.09, CENTER);
    let found = showing(&view, Pos::new(32, 10, 3));
    assert!(!found.is_empty());
    assert!(found.iter().all(|&(x, y)| f.get(x, y).bg == Rgb(96, 22, 0)), "no flames on it");
}

/// A 12 x 30 m hull, decked at level 5, floating with her waterline at 3.5: a mast on her deck.
fn hulk() -> Craft {
    let mats = Materials::standard();
    let (wood, water) = (mats.id("wood"), mats.id("water"));
    let mut world = World::new(18, 36, 9, mats);
    let inside = |x: i32, y: i32| (3..15).contains(&x) && (3..33).contains(&y);
    for y in 0..36 {
        for x in 0..18 {
            if !inside(x, y) {
                continue;
            }
            let rim = DIRS4.iter().any(|(dx, dy)| !inside(x + dx, y + dy));
            world.set_tile(Pos::new(x, y, 1), Tile::Wall, wood);
            for z in 2..=5 {
                if rim {
                    world.set_tile(Pos::new(x, y, z), Tile::Wall, wood);
                } else if z == 5 {
                    world.set_tile(Pos::new(x, y, z), Tile::Floor, wood);
                }
            }
        }
    }
    let mut scene = Scene::new(world, Things::new(), Clock::new(1.0, 12.0), 7);
    scene.sim.heat = false;
    let spec = HullSpec { mass: 12.0 * 30.0 * 2.5 * 1025.0, gm: 1.2, water, fouling: 1.0 };
    Craft::new("Hulk", scene, spec, 500.0, 500.0, 0.0)
}

/// The hulk as she is at sea: water standing in her grid beside her, put by a wave above her mean
/// waterline.
fn wet_hulk() -> Craft {
    let mut c = hulk();
    let water = c.scene.world.mats.id("water");
    for y in 1..35 {
        for x in [1, 2, 15, 16] {
            let i = c.scene.world.idx(x, y, 4);
            c.scene.world.fluid[i] = 12;
            c.scene.world.fluid_mat[i] = water;
        }
    }
    c
}

/// `craft::draw` of the hulk from above her deck (level 5) in a 41 x 41 frame.
fn at_sea(c: &Craft, observer: Option<Pos>, cursor: Option<Pos>) -> (MapView, Frame) {
    let sea = Sea::new(64, 64, SeaSettings { tide_range: 0.0, ..Default::default() }, |_, _| 40.0);
    let mut view = MapView::new();
    view.center = Pos::new(9, 18, 5);
    view.parallax = 0.09;
    view.lighting = false;
    view.observer = observer;
    view.cursor = cursor;
    let mut f = Frame::new(41, 41);
    let area = f.rect();
    craft::draw(&mut f, area, &mut view, c, &sea, &[]);
    (view, f)
}

/// The same view without the sea: what the rays met.
fn without_the_sea(c: &Craft, observer: Option<Pos>) -> (MapView, Frame) {
    let mut view = MapView::new();
    view.center = Pos::new(9, 18, 5);
    view.parallax = 0.09;
    view.lighting = false;
    view.observer = observer;
    let mut f = Frame::new(41, 41);
    let area = f.rect();
    view.draw(&c.scene, &mut f, area);
    (view, f)
}

/// The view cell over grid column (x, y) on the level looked at.
fn over(x: i32, y: i32) -> (i32, i32) {
    (x + 11, y + 2)
}

#[test]
fn the_sea_lies_under_her_in_parallax() {
    let c = hulk();
    let (view, par) = at_sea(&c, None, None);
    let (_, flat) = without_the_sea(&c, None);
    // Her deck is hers: nothing of the sea is painted on it, from rail to rail and stem to stern.
    for y in 4..32 {
        for x in 4..14 {
            let (sx, sy) = over(x, y);
            assert_eq!(par.get(sx, sy), flat.get(sx, sy), "sea over her deck at ({x}, {y})");
        }
    }
    // The sea is painted round her, and it is drawn in toward the middle like any lower level.
    let water = |x: i32, y: i32| par.get(x, y).bg.2 > par.get(x, y).bg.0 + 20 && par.get(x, y) != flat.get(x, y);
    assert!(water(1, 1) && water(39, 20), "{:?} {:?}", par.get(1, 1), par.get(39, 20));
    let under = c.waterline - view.center.z as f32;
    assert!(under < 0.0);
    let far = view.meets(39, 20, under).unwrap().0;
    assert!(far > view.meets(39, 20, 0.0).unwrap().0, "not drawn in: {far}");
    // The cursor shows over the sea, so it can be seen while looking about.
    let (view, f) = at_sea(&c, None, Some(Pos::new(28, 18, 5)));
    let (sx, sy) = over(28, 18);
    assert_eq!(f.get(sx, sy).bg, Rgb(240, 210, 60), "{:?}", view.shown(sx, sy));
}

#[test]
fn water_in_her_grid_beside_her_is_painted_as_sea() {
    // It is painted as sea all the same, never as water lying about on a lower level.
    let c = wet_hulk();
    let (view, f) = at_sea(&c, None, None);
    let (alone, _) = without_the_sea(&c, None);
    let mut water_met = 0;
    for sy in 0..41 {
        for sx in 0..41 {
            let (met, cell) = (alone.shown(sx, sy).unwrap(), f.get(sx, sy));
            assert!(!cell.ch.is_ascii_digit(), "({sx},{sy}): {cell:?}");
            if met.at.z == 4 && !c.in_footprint(met.at.x, met.at.y) && met.met != Met::Nothing {
                water_met += 1;
                assert!(cell.bg.2 > cell.bg.0 + 20, "not sea at ({sx},{sy}): {cell:?}");
                // ...and the view no longer says it shows that water.
                let now = view.shown(sx, sy).unwrap();
                assert_eq!((now.met, now.at), (Met::Nothing, met.floor));
            }
        }
    }
    assert!(water_met > 20, "only {water_met} rays met the water beside her");
}

#[test]
fn the_sea_out_of_sight_is_painted_too() {
    // Seen from her deck, the sea beside her is painted even where her rail hides it, as the slice
    // paints it: no black holes in the water.
    let c = wet_hulk();
    let eyes = Some(Pos::new(9, 18, 5));
    let (_, f) = at_sea(&c, eyes, None);
    let (alone, _) = without_the_sea(&c, eyes);
    let mut hidden = 0;
    for sy in 0..41 {
        for sx in 0..41 {
            let s = alone.shown(sx, sy).unwrap();
            if !c.in_footprint(s.floor.x, s.floor.y) && s.met == Met::Unseen {
                hidden += 1;
                assert_ne!(f.get(sx, sy).bg, Rgb::BLACK, "a hole in the sea at ({sx},{sy})");
            }
        }
    }
    assert!(hidden > 20, "only {hidden} cells of sea out of sight");
}

#[test]
fn a_wall_met_at_its_foot_is_lit_as_a_wall() {
    // A low wall far south of the middle: there the rays pass over its top and its face and meet
    // it at the floor. It is a wall all the same, and lit like one.
    let mut s = scene();
    let granite = s.world.mats.id("granite");
    for x in 26..41 {
        s.world.set_tile(Pos::new(x, 24, 1), Tile::Wall, granite);
    }
    s.tick();
    let mut view = MapView::new();
    view.center = CENTER;
    view.parallax = 0.09;
    let mut f = Frame::new(41, 31);
    let area = f.rect();
    view.draw(&s, &mut f, area);
    let met: Vec<(i32, i32)> = (0..31)
        .flat_map(|sy| (0..41).map(move |sx| (sx, sy)))
        .filter(|&(sx, sy)| view.shown(sx, sy).is_some_and(|c| c.met == Met::Ground && c.at.y == 24 && s.world.tile(c.at) == Tile::Wall))
        .collect();
    assert!(met.len() > 10, "{}", met.len());
    for (sx, sy) in met {
        let c = f.get(sx, sy);
        assert!(c.fg.luma() > 40.0, "({sx},{sy}) is in the dark: {c:?}");
    }
}
