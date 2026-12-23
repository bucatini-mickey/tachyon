//! Building templates: parts that turn, join on sockets, snap into assemblies, bake into one
//! part, and wait in a set for a generator to pick from.

use tachyon::assembly::Assembly;
use tachyon::blueprint::BpCell;
use tachyon::geom::Pos;
use tachyon::library::{dir_vec, opposite, parse_library, tags_fit, Meta, Part, Socket, SEED_LIBRARY, STARTER_PARTS};
use tachyon::prelude::*;
use tachyon::templates::{scatter, Templates};

fn kit() -> Templates {
    Templates::new(STARTER_PARTS.iter().map(|(_, t)| Part::from_text(t).unwrap()).collect())
}

fn part(name: &str) -> Part {
    kit().find(name).unwrap_or_else(|| panic!("no kit part {name}")).clone()
}

/// A 3 x 2 x 2 part in which every cell differs, with a socket on each of the four sides,
/// so any turn or mirror that goes wrong shows.
fn lopsided() -> Part {
    let mut p = Part::new("odd", 3, 2, 2);
    for z in 0..2 {
        for y in 0..2 {
            for x in 0..3 {
                let i = p.idx(x, y, z);
                p.bp.cells[i] = Some(BpCell { tile: Tile::Wall, mat: format!("m{x}{y}{z}"), things: vec![] });
            }
        }
    }
    p.sockets.push(Socket { x: 1, y: 0, z: 0, dir: 0, tag: "north".into() });
    p.sockets.push(Socket { x: 2, y: 1, z: 1, dir: 1, tag: "east".into() });
    p.sockets.push(Socket { x: 1, y: 1, z: 0, dir: 2, tag: "south".into() });
    p.sockets.push(Socket { x: 0, y: 0, z: 1, dir: 3, tag: "west".into() });
    p.sockets.push(Socket { x: 0, y: 1, z: 0, dir: 4, tag: "up".into() });
    p.meta = Meta { role: "test".into(), tags: vec!["a".into()], weight: 2, fixed: false };
    p
}

fn mat(p: &Part, x: i32, y: i32, z: i32) -> String {
    p.bp.get(x, y, z).map(|c| c.mat.clone()).unwrap_or_default()
}

fn socket<'a>(p: &'a Part, tag: &str) -> &'a Socket {
    p.sockets.iter().find(|s| s.tag == tag).unwrap()
}

// ---- turning and mirroring --------------------------------------------------------------------

#[test]
fn turning_a_part_a_quarter_clockwise_moves_cells_and_turns_sockets() {
    let p = lopsided();
    let r = p.rotated();
    assert_eq!((r.bp.w, r.bp.h, r.bp.d), (2, 3, 2), "width and height swap");
    // The top-left cell goes to the top-right; the top-right to the bottom-right.
    assert_eq!(mat(&r, 1, 0, 0), "m000");
    assert_eq!(mat(&r, 1, 2, 0), "m200");
    assert_eq!(mat(&r, 0, 0, 0), "m010", "the bottom-left goes to the top-left");
    // Sockets: north became east, east south, south west, west north; up stays up.
    assert_eq!((socket(&r, "north").dir, socket(&r, "east").dir, socket(&r, "south").dir, socket(&r, "west").dir), (1, 2, 3, 0));
    assert_eq!(socket(&r, "up").dir, 4);
    // The north socket was on the top edge at x=1: now it is on the right edge, 1 down.
    let n = socket(&r, "north");
    assert_eq!((n.x, n.y, n.z), (1, 1, 0));
    assert_eq!(r.meta, p.meta, "what it is for does not change");
    assert_eq!(r.bp.name, "odd");
}

#[test]
fn four_quarter_turns_and_two_mirrors_come_home() {
    let p = lopsided();
    assert_eq!(p.rotated().rotated().rotated().rotated(), p);
    assert_eq!(p.flipped().flipped(), p);
    assert_eq!(p.flipped_y().flipped_y(), p);
    // Turning half way round is the same as mirroring both ways.
    assert_eq!(p.rotated().rotated(), p.flipped().flipped_y());
    assert_eq!(p.flipped_y(), p.flipped().rotated().rotated());
}

#[test]
fn a_mirror_swaps_east_with_west_or_north_with_south() {
    let p = lopsided();
    let f = p.flipped();
    assert_eq!(mat(&f, 0, 0, 0), "m200");
    assert_eq!((socket(&f, "east").dir, socket(&f, "west").dir, socket(&f, "north").dir), (3, 1, 0));
    assert_eq!(socket(&f, "east").x, 0, "the east socket was on the right edge, so now the left");
    let g = p.flipped_y();
    assert_eq!(mat(&g, 0, 0, 0), "m010");
    assert_eq!((socket(&g, "north").dir, socket(&g, "south").dir, socket(&g, "east").dir), (2, 0, 1));
}

#[test]
fn oriented_is_mirror_then_turn_and_has_eight_ways() {
    let p = lopsided();
    assert_eq!(p.oriented(0, false), p);
    assert_eq!(p.oriented(1, false), p.rotated());
    assert_eq!(p.oriented(3, true), p.flipped().rotated().rotated().rotated());
    assert_eq!(p.oriented(5, false), p.oriented(1, false), "turns count modulo 4");
    let ways = Assembly::orientations(&p);
    assert_eq!(ways.len(), 8, "no symmetry, so every way is different");
    let mut fixed = p.clone();
    fixed.meta.fixed = true;
    assert_eq!(Assembly::orientations(&fixed).len(), 1, "a fixed part is only ever as it is");
}

#[test]
fn a_symmetrical_part_has_fewer_distinct_ways_to_sit() {
    // A wall run looks the same turned half way round or mirrored: it sits along x or along y.
    let ways = Assembly::orientations(&part("wall-run"));
    assert_eq!(ways.len(), 2);
    assert_eq!((ways[0].0, ways[0].1, ways[1].0), (0, false, 1));
    // The tower has its door and windows on certain sides, so every way it can sit differs.
    assert_eq!(Assembly::orientations(&part("tower")).len(), 8);
}

// ---- resizing -----------------------------------------------------------------------------

#[test]
fn resizing_keeps_what_fits_and_counts_what_does_not() {
    let p = lopsided();
    let (bigger, lost) = p.resized(5, 4, 3, Pos::new(1, 1, 0)).unwrap();
    assert_eq!((bigger.bp.w, bigger.bp.h, bigger.bp.d), (5, 4, 3));
    assert_eq!((lost.cells, lost.sockets), (0, 0));
    assert_eq!(mat(&bigger, 1, 1, 0), "m000", "shifted by one each way");
    assert_eq!(socket(&bigger, "north").x, 2);
    assert!(bigger.bp.get(0, 0, 0).is_none());

    let (smaller, lost) = p.resized(2, 2, 1, Pos::default()).unwrap();
    assert_eq!((smaller.bp.w, smaller.bp.h, smaller.bp.d), (2, 2, 1));
    assert_eq!(lost.cells, 12 - 4, "only the 2 x 2 x 1 corner is kept");
    // The east socket is in the third column and the west one on the second level: both gone.
    assert_eq!(lost.sockets, 2);
    assert_eq!(smaller.sockets.len(), 3);
    assert!(p.resized(0, 2, 2, Pos::default()).is_err());
    assert!(p.resized(100_000, 2, 2, Pos::default()).is_err());
    assert!(p.resized(512, 512, 512, Pos::default()).is_err(), "too many cells");
}

// ---- joining ---------------------------------------------------------------------------------

#[test]
fn directions_have_steps_and_opposites() {
    for d in 0..6 {
        assert_eq!(opposite(opposite(d)), d);
        let (a, b) = (dir_vec(d), dir_vec(opposite(d)));
        assert_eq!((a.0 + b.0, a.1 + b.1, a.2 + b.2), (0, 0, 0), "{d}");
    }
    assert_eq!(dir_vec(0), (0, -1, 0), "north is up the page");
    assert_eq!(dir_vec(4), (0, 0, 1));
}

#[test]
fn tags_fit_when_equal_or_either_is_any() {
    assert!(tags_fit("wall", "wall"));
    assert!(tags_fit("wall", "any") && tags_fit("any", "door"));
    assert!(!tags_fit("wall", "door"));
}

#[test]
fn sockets_meet_when_they_face_each_other_with_tags_that_fit() {
    let s = |dir, tag: &str| Socket { x: 0, y: 0, z: 0, dir, tag: tag.into() };
    assert!(s(1, "wall").meets(&s(3, "wall")));
    assert!(s(4, "deck").meets(&s(5, "any")));
    assert!(!s(1, "wall").meets(&s(1, "wall")), "both face east");
    assert!(!s(1, "wall").meets(&s(3, "door")), "tags clash");
    assert!(!s(0, "wall").meets(&s(3, "wall")), "north does not meet west");
}

#[test]
fn where_a_joined_part_goes_puts_its_socket_in_the_cell_the_first_one_faces() {
    let wall = part("wall-run");
    let tower = part("tower");
    let w = wall.sockets.iter().find(|s| s.dir == 3).unwrap();
    let east = tower.sockets.iter().find(|s| s.dir == 1).unwrap();
    let at = east.join_at(w);
    // Tower east socket (4,2,0) faces (5,2,0); the wall's west socket is its cell (0,0,0): origin (5,2,0).
    assert_eq!(at, Pos::new(5, 2, 0));
    assert_eq!(tower.overlap(&wall, at), 0, "parts touch but never share a cell");
    // Pushed one cell back they would share the wall cell.
    assert_eq!(tower.overlap(&wall, Pos::new(4, 2, 0)), 3, "three levels of wall");
}

// ---- assemblies ---------------------------------------------------------------------------------

/// A tower with a wall run snapped to its east side.
fn tower_and_wall() -> Assembly {
    let mut a = Assembly::new("pair");
    a.add("tower", part("tower"), Pos::new(0, 0, 0), 0, false);
    let snaps = a.snaps(&part("wall-run"), None);
    let east = snaps.iter().find(|s| s.item == 0 && a.items[0].part.sockets[s.socket].dir == 1 && s.rot == 0 && !s.flip).expect("a wall run fits the tower's east side");
    assert_eq!(east.overlap, 0);
    a.add("wall-run", part("wall-run"), east.at, east.rot, east.flip);
    a
}

#[test]
fn a_part_snaps_to_an_open_socket_in_the_way_that_makes_the_sockets_meet() {
    let a = tower_and_wall();
    assert_eq!(a.items[1].at, Pos::new(5, 2, 0));
    assert!(a.problems().is_empty());
    // The tower's east socket and the wall's west socket are joined, and no longer open.
    let tower_east = a.items[0].part.sockets.iter().position(|s| s.dir == 1).unwrap();
    assert_eq!(a.partner_of(0, tower_east), Some((1, 0)));
    assert_eq!(a.partner_of(1, 0), Some((0, tower_east)));
    let open = a.open_sockets();
    assert_eq!(open.len(), 3 + 1, "three other tower sockets and the wall's far end");
    assert!(!open.contains(&(0, tower_east)) && !open.contains(&(1, 0)));
}

#[test]
fn snaps_try_every_way_to_sit_and_put_clean_fits_first() {
    let mut a = Assembly::new("pair");
    a.add("tower", part("tower"), Pos::new(0, 0, 0), 0, false);
    let snaps = a.snaps(&part("wall-run"), None);
    // Four open tower sockets, each met one way by the wall run (along x for east and west, turned for north and south).
    assert_eq!(snaps.len(), 4);
    assert!(snaps.iter().all(|s| s.overlap == 0));
    assert_eq!(snaps.iter().filter(|s| s.rot == 1).count(), 2, "north and south need it turned");

    // A block of stone in the way of the northern run: that snap still comes, but last.
    let mut block = Part::new("block", 3, 3, 1);
    block.bp.cells.fill(Some(BpCell { tile: Tile::Wall, mat: "stone block".into(), things: vec![] }));
    a.add("block", block, Pos::new(1, -3, 0), 0, false);
    let snaps = a.snaps(&part("wall-run"), None);
    assert_eq!(snaps.len(), 4);
    assert_eq!(snaps.iter().filter(|s| s.overlap > 0).count(), 1);
    assert!(snaps.last().unwrap().overlap > 0, "the clean ones come first");
    // The block is one level high and the run crosses three cells of it: three shared cells.
    assert_eq!(snaps.last().unwrap().overlap, 3);

    // Asking to prefer an item puts the snaps on its sockets first among the clean ones.
    let mut b = Assembly::new("trio");
    b.add("tower", part("tower"), Pos::new(0, 0, 0), 0, false);
    b.add("tower", part("tower"), Pos::new(20, 0, 0), 0, false);
    assert_eq!(b.snaps(&part("wall-run"), None)[0].item, 0);
    assert_eq!(b.snaps(&part("wall-run"), Some(1))[0].item, 1);
}

#[test]
fn a_fixed_part_snaps_only_the_one_way() {
    let mut a = Assembly::new("x");
    a.add("tower", part("tower"), Pos::new(0, 0, 0), 0, false);
    let mut w = part("wall-run");
    w.meta.fixed = true;
    let snaps = a.snaps(&w, None);
    assert!(snaps.iter().all(|s| s.rot == 0 && !s.flip));
    assert_eq!(snaps.len(), 2, "a wall run that must stay along the x axis meets only the east and west sockets");
}

#[test]
fn parts_that_share_cells_are_reported() {
    let mut a = tower_and_wall();
    assert!(a.problems().is_empty());
    a.add("wall-run", part("wall-run"), Pos::new(4, 2, 0), 0, false);
    let p = a.problems();
    assert!(p.iter().any(|l| l.contains("tower #1") && l.contains("wall-run #3") && l.contains("3 cell")), "{p:?}");
}

#[test]
fn baking_joins_parts_into_one_and_keeps_only_the_open_sockets() {
    let a = tower_and_wall();
    let whole = a.flatten("pair");
    // Tower 5 wide + wall 4 = 9 wide; 5 deep; 4 high.
    assert_eq!((whole.bp.w, whole.bp.h, whole.bp.d), (9, 5, 4));
    assert!(matches!(whole.bp.get(0, 0, 0), Some(c) if c.tile == Tile::Wall));
    assert!(matches!(whole.bp.get(5, 2, 0), Some(c) if c.tile == Tile::Wall), "the wall run's first cell");
    assert!(whole.bp.get(5, 0, 0).is_none(), "nothing where neither part builds");
    // The joined pair of sockets is gone; the rest moved with their parts.
    assert_eq!(whole.sockets.len(), 4);
    assert!(whole.sockets.iter().any(|s| s.dir == 1 && s.x == 8 && s.y == 2), "the wall's far end");
    assert!(whole.sockets.iter().all(|s| !(s.x == 4 && s.y == 2)), "the tower's joined east socket");
    // It is a part like any other: it writes and reads back.
    assert_eq!(Part::from_text(&whole.text()).unwrap(), whole);
    assert!(whole.problems(&parse_library(SEED_LIBRARY).unwrap()).is_empty());
}

#[test]
fn baking_nothing_gives_a_one_cell_part_and_overlaps_keep_the_last_placed() {
    assert_eq!(Assembly::new("none").flatten("n").bp.w, 1);
    let mut a = Assembly::new("over");
    let mut x = Part::new("x", 2, 1, 1);
    x.bp.cells[0] = Some(BpCell { tile: Tile::Wall, mat: "stone block".into(), things: vec![] });
    let mut y = Part::new("y", 2, 1, 1);
    y.bp.cells[0] = Some(BpCell { tile: Tile::Wall, mat: "oak".into(), things: vec![] });
    // Explicit open air on top of a wall does not wipe it.
    y.bp.cells[1] = Some(BpCell { tile: Tile::Open, mat: String::new(), things: vec![] });
    a.add("x", x, Pos::new(0, 0, 0), 0, false);
    a.add("y", y, Pos::new(0, 0, 0), 0, false);
    let w = a.flatten("w");
    assert_eq!(mat(&w, 0, 0, 0), "oak", "the one placed last wins");
    assert!(w.bp.get(1, 0, 0).is_some(), "an explicit open cell is kept where nothing was built");
    assert_eq!(a.problems().len(), 1);
}

#[test]
fn an_assembly_is_a_small_recipe_that_reads_back() {
    let mut a = tower_and_wall();
    a.name = "gate-court".into();
    a.items[1].orient(1, true);
    let text = a.text();
    assert!(text.starts_with("tachyon-assembly 1\nname gate-court\npart tower 0 0 0 0 no\npart wall-run 5 2 0 1 yes\nend\n"), "{text}");
    let back = Assembly::from_text(&text, &mut |n| Ok(part(n))).unwrap();
    assert_eq!(back, a);
    assert_eq!(back.text(), text);
}

fn err(text: &str) -> String {
    Assembly::from_text(text, &mut |n| if n == "tower" { Ok(part("tower")) } else { Err("no such part".to_string()) }).unwrap_err()
}

#[test]
fn a_recipe_cannot_put_a_part_absurdly_far_out() {
    let mut load = |_: &str| Ok(part("hut"));
    let e = Assembly::from_text("tachyon-assembly 1\nname a\npart hut -2147483648 0 0 0 no\nend\n", &mut load).unwrap_err();
    assert!(e.starts_with("line 3:") && e.contains("far out"), "{e}");
}

#[test]
fn recipe_errors_name_their_line() {    assert!(err("hello\n").starts_with("line 1:"));
    assert!(err("tachyon-assembly 1\npart tower 0 0\nend\n").starts_with("line 2:"));
    assert!(err("tachyon-assembly 1\npart tower 0 0 0 9 no\nend\n").contains("0 to 3"));
    assert!(err("tachyon-assembly 1\npart tower 0 0 0 0 maybe\nend\n").contains("yes or no"));
    assert!(err("tachyon-assembly 1\npart tower a 0 0 0 no\nend\n").contains("bad number"));
    let e = err("tachyon-assembly 1\nname x\npart gone 0 0 0 0 no\nend\n");
    assert!(e.starts_with("line 3:") && e.contains("gone") && e.contains("no such part"), "{e}");
    assert!(err("tachyon-assembly 1\nname x\nbogus\nend\n").starts_with("line 3:"));
    assert!(err("tachyon-assembly 1\nname x\npart tower 0 0 0 0 no\n").contains("before 'end'"));
    // Cut short at every length: an error or an assembly, never a panic.
    let good = tower_and_wall().text();
    for i in 0..=good.len() {
        let _ = Assembly::from_text(&good[..i], &mut |n| Ok(part(n)));
    }
}

#[test]
fn a_square_curtain_wall_of_the_kit_snaps_together_with_no_gaps_or_overlaps() {
    // Four towers and two wall runs on each side, built only by asking for the snap that
    // meets the open socket facing the way we are going.
    let mut a = Assembly::new("curtain");
    a.add("tower", part("tower"), Pos::new(0, 0, 0), 0, false);
    // From the last item, in direction `dir` (0 n, 1 e, 2 s, 3 w), add `what`.
    fn grow(a: &mut Assembly, from: usize, dir: usize, what: &str) -> usize {
        let src = part(what);
        let snaps = a.snaps(&src, Some(from));
        let s = snaps
            .iter()
            .find(|s| s.item == from && a.items[from].part.sockets[s.socket].dir == dir && s.overlap == 0)
            .unwrap_or_else(|| panic!("{what} does not fit direction {dir} of item {from}"));
        a.add(what, src, s.at, s.rot, s.flip)
    }
    let mut last = 0;
    for dir in [1, 2, 3] {
        for _ in 0..2 {
            last = grow(&mut a, last, dir, "wall-run");
        }
        last = grow(&mut a, last, dir, "tower");
    }
    // The way home: two more runs north, ending against the first tower.
    for _ in 0..2 {
        last = grow(&mut a, last, 0, "wall-run");
    }
    assert_eq!(a.items.len(), 4 + 8);
    assert!(a.problems().is_empty(), "{:?}", a.problems());
    // The last wall run met the first tower's south socket without being asked.
    let tower0_south = a.items[0].part.sockets.iter().position(|s| s.dir == 2).unwrap();
    assert_eq!(a.partner_of(0, tower0_south).map(|p| p.0), Some(last));
    // Every wall run is joined at both ends; only the towers' outer sockets are open.
    let open = a.open_sockets();
    assert_eq!(open.len(), 4 * 2, "two outer sides on each of four towers: {open:?}");
    assert!(open.iter().all(|(i, _)| a.items[*i].name == "tower"));
    // A tower of 5, two wall runs of 4 and a tower of 5 make 18 cells a side; the towers are 4 levels high.
    let (lo, hi) = a.bounds().unwrap();
    assert_eq!((hi.x - lo.x, hi.y - lo.y, hi.z - lo.z), (18, 18, 4));
    // And it bakes to one part that is a closed ring: the middle is untouched.
    let whole = a.flatten("curtain");
    assert!(whole.bp.get(9, 9, 0).is_none() && whole.bp.get(9, 2, 0).is_some() && whole.bp.get(9, 15, 0).is_some() && whole.bp.get(2, 9, 0).is_some() && whole.bp.get(15, 9, 0).is_some());
}

#[test]
fn a_gatehouse_takes_the_place_of_a_wall_run() {
    let mut a = Assembly::new("gate");
    a.add("tower", part("tower"), Pos::new(0, 0, 0), 0, false);
    let g = part("gatehouse");
    let s = a.snaps(&g, Some(0)).into_iter().find(|s| a.items[0].part.sockets[s.socket].dir == 1 && s.overlap == 0).unwrap();
    assert_eq!(s.at, Pos::new(5, 1, 0), "its middle row lines up with the tower's");
    a.add("gatehouse", g, s.at, s.rot, s.flip);
    assert!(a.problems().is_empty());
    let t = a.snaps(&part("tower"), Some(1)).into_iter().find(|s| s.item == 1 && s.overlap == 0 && a.items[1].part.sockets[s.socket].dir == 1).unwrap();
    assert_eq!(t.at, Pos::new(9, 0, 0), "a second tower, 4 cells on");
}

#[test]
fn an_assembly_stamps_into_a_world_in_one_go() {
    let mats = Materials::standard();
    let mut world = World::new(30, 12, 6, mats);
    let mut things = Things::new();
    let mut a = Assembly::new("x");
    let mut hut = Part::new("hut", 3, 3, 1);
    for i in 0..9 {
        hut.bp.cells[i] = Some(BpCell { tile: Tile::Wall, mat: "stone block".into(), things: vec![] });
    }
    a.add("hut", hut.clone(), Pos::new(0, 0, 0), 0, false);
    a.add("hut", hut, Pos::new(5, 1, 0), 0, false);
    let r = a.stamp(&mut world, &mut things, Pos::new(2, 2, 1));
    assert!(r.unknown_materials.is_empty(), "{r:?}");
    assert_eq!(r.cells, 18);
    assert!(world.tile(Pos::new(2, 2, 1)).is_wall());
    assert!(world.tile(Pos::new(8, 4, 1)).is_wall());
    assert!(!world.tile(Pos::new(6, 2, 1)).is_wall(), "the gap between the huts");
}

// ---- the starter kit ----------------------------------------------------------------------------

#[test]
fn the_starter_kit_reads_and_uses_only_what_the_seed_library_has() {
    let lib = parse_library(SEED_LIBRARY).unwrap();
    let t = kit();
    assert_eq!(t.parts.len(), STARTER_PARTS.len());
    for ((name, _text), p) in STARTER_PARTS.iter().zip(&t.parts) {
        assert_eq!(p.bp.name, *name);
        assert!(p.problems(&lib).is_empty(), "{name}: {:?}", p.problems(&lib));
        assert!(!p.meta.role.is_empty(), "{name} says what it is for");
        // Sockets are inside the part (the reader checks) and the file survives a write and a read.
        assert_eq!(Part::from_text(&p.text()).unwrap(), *p, "{name}");
    }
    assert_eq!(t.roles(), ["gate", "house", "tower", "wall"]);
    assert_eq!(part("cottage").bp.d, 3, "a house with floors");
    assert!(part("cottage").bp.cells.iter().flatten().any(|c| c.tile == Tile::StairUp));
    assert!(part("cottage").bp.cells.iter().flatten().any(|c| c.tile == Tile::StairDown));
}

// ---- what a generator asks ----------------------------------------------------------------------

#[test]
fn a_generator_picks_by_role_weight_and_tags_and_the_same_seed_picks_the_same() {
    let t = kit();
    assert_eq!(t.with_role("house").len(), 2);
    assert!(t.pick("nothing", &[], &mut Rng::new(1)).is_none());
    let mut rng = Rng::new(7);
    let (mut huts, mut cottages) = (0, 0);
    for _ in 0..4000 {
        match t.pick("house", &[], &mut rng).unwrap().bp.name.as_str() {
            "hut" => huts += 1,
            "cottage" => cottages += 1,
            other => panic!("{other}"),
        }
    }
    // Weights 3 and 1: three huts to every cottage, give or take dice.
    assert!((2.6..3.4).contains(&(huts as f32 / cottages as f32)), "{huts} huts, {cottages} cottages");
    // Tags narrow the choice; a weight of 0 is never chosen.
    assert_eq!(t.pick("house", &["two-storey"], &mut Rng::new(1)).unwrap().bp.name, "cottage");
    assert!(t.pick("house", &["thatch"], &mut Rng::new(1)).is_none());
    let mut off = kit();
    off.parts.iter_mut().for_each(|p| p.meta.weight = if p.bp.name == "hut" { 0 } else { 1 });
    assert!((0..50).all(|s| off.pick("house", &[], &mut Rng::new(s)).unwrap().bp.name == "cottage"));
    let a: Vec<String> = (0..20).map(|_| t.pick("house", &[], &mut Rng::new(9)).unwrap().bp.name.clone()).collect();
    assert!(a.windows(2).all(|w| w[0] == w[1]), "a fresh generator with one seed always picks the same");
}

#[test]
fn scatter_fills_a_plot_without_touching_and_the_same_seed_gives_the_same_village() {
    let t = kit();
    let village = |seed| scatter(&t, "house", 8, (60, 40), 2, &mut Rng::new(seed));
    let a = village(5);
    assert!(a.items.len() >= 6, "{} placed", a.items.len());
    for (i, p) in a.items.iter().enumerate() {
        let (w, h, _) = p.size();
        assert!(p.at.x >= 0 && p.at.y >= 0 && p.at.x + w <= 60 && p.at.y + h <= 40, "inside the plot");
        assert_eq!(p.at.z, 0);
        assert!(["hut", "cottage"].contains(&p.name.as_str()));
        for q in &a.items[..i] {
            let (qw, qh, _) = q.size();
            let apart = p.at.x + w + 2 <= q.at.x || q.at.x + qw + 2 <= p.at.x || p.at.y + h + 2 <= q.at.y || q.at.y + qh + 2 <= p.at.y;
            assert!(apart, "{} and {} are closer than the gap", p.name, q.name);
        }
    }
    assert!(a.problems().is_empty());
    assert_eq!(village(5), a, "same seed, same village");
    assert_ne!(village(6), a, "another seed, another village");
    assert!(a.items.iter().any(|p| p.rot != 0 || p.flip), "they are not all lined up the same way");
    // A plot too small for any house holds none; a part that may not turn is never turned.
    assert!(scatter(&t, "house", 5, (3, 3), 0, &mut Rng::new(1)).items.is_empty());
    let mut t2 = kit();
    t2.parts.iter_mut().for_each(|p| p.meta.fixed = true);
    assert!(scatter(&t2, "house", 6, (60, 40), 1, &mut Rng::new(2)).items.iter().all(|p| p.rot == 0 && !p.flip));
    // It can be baked and stamped like anything else.
    assert!(a.flatten("village").bp.w <= 60);
}

#[test]
fn a_whole_folder_of_parts_loads_and_a_bad_file_is_named_not_fatal() {
    let dir = std::env::temp_dir().join(format!("tachyon-templates-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in STARTER_PARTS.iter() {
        std::fs::write(dir.join(format!("{name}.tpart")), text).unwrap();
    }
    std::fs::write(dir.join("broken.tpart"), "tachyon-blueprint 1\nsize 2 2\nend\n").unwrap();
    std::fs::write(dir.join("notes.txt"), "not a part").unwrap();
    let (t, errors) = Templates::load_dir(&dir);
    assert_eq!(t.parts.len(), 5);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].starts_with("broken.tpart: line 2:"), "{errors:?}");
    let (none, errs) = Templates::load_dir(&dir.join("not-there"));
    assert!(none.parts.is_empty() && errs.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- stamping a template turned ------------------------------------------------------------------

#[test]
fn a_part_stamps_into_a_world_turned_and_mirrored() {
    let mats = Materials::standard();
    let mut p = Part::new("l", 3, 2, 1);
    let wall = |m: &str| Some(BpCell { tile: Tile::Wall, mat: m.into(), things: vec![] });
    // A row of stone along the top and one wood cell hanging under its left end.
    p.bp.cells[0] = wall("stone block");
    p.bp.cells[1] = wall("stone block");
    p.bp.cells[2] = wall("stone block");
    p.bp.cells[3] = wall("wood");
    let mut world = World::new(12, 12, 4, mats);
    let mut things = Things::new();
    let at = |world: &World, x, y| world.mats.get(world.mat[world.index(Pos::new(x, y, 1)).unwrap()]).name.clone();
    // As it is: wood under the left end.
    p.stamp(&mut world, &mut things, Pos::new(1, 1, 1), 0, false);
    assert_eq!((at(&world, 1, 2), world.tile(Pos::new(3, 1, 1)).is_wall()), ("wood".to_string(), true));
    // Turned a quarter clockwise it stands up: the row runs down, the wood sticks out to the left of its top.
    p.stamp(&mut world, &mut things, Pos::new(6, 4, 1), 1, false);
    assert!(world.tile(Pos::new(7, 4, 1)).is_wall() && world.tile(Pos::new(7, 5, 1)).is_wall() && world.tile(Pos::new(7, 6, 1)).is_wall());
    assert_eq!(at(&world, 6, 4), "wood");
    // Mirrored: the wood hangs under the right end.
    p.stamp(&mut world, &mut things, Pos::new(1, 8, 1), 0, true);
    assert_eq!(at(&world, 3, 9), "wood");
}
