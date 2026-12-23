//! Parts and assemblies marked on an atlas, built into the world generated from it (`place`).

use std::fs;
use std::path::PathBuf;
use tachyon::atlas::{Atlas, Feature, GROUND, REGION};
use tachyon::geom::Pos;
use tachyon::library::{Part, STARTER_PARTS};
use tachyon::place::{self, Placement};
use tachyon::prelude::*;
use tachyon::worldgen::{generate, BiomeDef, GenSettings, Generated};

/// Grass flat 1 m above the sea; `trees` is the chance of one on each cell.
fn settings(trees: f32) -> GenSettings {
    let mut mats = Materials::standard();
    for name in ["oak", "pine plank"] {
        mats.add(Material { name: name.into(), ..Default::default() });
    }
    let id = |n: &str| mats.find(n).unwrap();
    let grass = BiomeDef { name: "grass".into(), surface: Some(id("grass")), subsoil: id("soil"), soil_depth: 2, trees, roughness: 1.0, puddles: 0.0 };
    GenSettings { biomes: vec![grass], water: id("water"), bed: id("gravel"), trunk: id("wood"), leaves: id("leaves"), headroom: 8, seed: 5, materials: mats }
}

fn things() -> Things {
    let mut t = Things::new();
    for name in ["door", "bed", "table", "chair", "chest", "ladder"] {
        t.add_kind(ThingKind::new(name, '?', Rgb(200, 200, 200), Layer::Furniture));
    }
    t
}

fn flat() -> Atlas {
    let mut a = Atlas::new("flat", 4, 4, &["granite"], &["grass"], 0);
    a.elevation.fill(1);
    a
}

/// A project folder with the starter hut and a two-hut assembly.
fn project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tachyon-place-{}-{tag}", std::process::id()));
    fs::create_dir_all(dir.join("parts")).unwrap();
    fs::create_dir_all(dir.join("assemblies")).unwrap();
    fs::write(dir.join("parts/hut.tpart"), STARTER_PARTS[0].1).unwrap();
    fs::write(dir.join("assemblies/pair.tasm"), "tachyon-assembly 1\nname pair\npart hut 0 0 0 0 no\npart hut 8 0 0 0 no\nend\n").unwrap();
    dir
}

fn stamp(dir: &std::path::Path, g: &mut Generated, things: &mut Things, features: &[Feature], trees: [MatId; 2]) -> place::Report {
    place::stamp_all(g, things, features, &trees, &mut |p| place::load(dir, p))
}

fn mat_at(g: &Generated, p: Pos) -> &str {
    &g.world.mats.get(g.world.mat[g.world.index(p).unwrap()]).name
}

fn kinds_at(things: &Things, p: Pos) -> Vec<String> {
    things.at(p).map(|(_, t)| things.kind_of(t).name.clone()).collect()
}

#[test]
fn a_placement_is_written_in_a_feature_and_read_back() {
    let p = Placement { assembly: false, name: "hut".into(), rot: 3, flip: true };
    let f = p.feature(1, 2, GROUND);
    assert_eq!((f.kind.as_str(), f.label.as_str()), ("bp:hut", "turn3 mirrored"));
    assert_eq!(Placement::of(&f), Some(p.clone()));
    // Other words in a label stay (an author's name for the place).
    assert_eq!(p.label("Old Mill turn1"), "Old Mill turn3 mirrored");
    let plain = Placement { rot: 0, flip: false, ..p };
    assert_eq!(plain.label("Old Mill turn1 mirrored"), "Old Mill");
    let town = Feature { x: 0, y: 0, z: GROUND, kind: "town".into(), label: "turn1".into() };
    assert_eq!(Placement::of(&town), None);
    assert_eq!(Placement::of(&Feature { kind: "bp:".into(), ..town.clone() }), None);
    assert_eq!(Placement::of(&Feature { kind: "asm:keep".into(), ..town }).map(|p| (p.assembly, p.rot)), Some((true, 1)));
    // The atlas file keeps it.
    let mut a = flat();
    a.features.push(Placement { assembly: true, name: "keep".into(), rot: 2, flip: false }.feature(3, 4, 7));
    assert_eq!(Atlas::from_text(&a.to_text()).unwrap().features, a.features);
}

#[test]
fn a_placement_is_built_turned_where_the_atlas_says() {
    let dir = project("turned");
    let set = settings(0.0);
    let mut g = generate(&flat(), &set, 0, 0, 2, 2);
    let mut t = things();
    let f = Placement { assembly: false, name: "hut".into(), rot: 1, flip: false }.feature(10, 10, GROUND);
    let report = stamp(&dir, &mut g, &mut t, &[f], [set.trunk, set.leaves]);
    assert_eq!((report.built, report.problems.len()), (1, 0), "{:?}", report.problems);
    let z = g.ground_at(10, 10);
    assert_eq!(z, g.sea_z + 1);
    // The hut is 7 x 6 and its door in the middle of the south wall; a quarter turn puts it west.
    assert_eq!(kinds_at(&t, Pos::new(10, 13, z)), ["door"]);
    assert_eq!(g.world.tile(Pos::new(10, 10, z)), Tile::Wall);
    assert_eq!(mat_at(&g, Pos::new(15, 16, z)), "oak", "6 wide and 7 deep once turned");
    assert_ne!(g.world.tile(Pos::new(16, 10, z)), Tile::Wall);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn assemblies_and_heights_above_the_sea() {
    let dir = project("asm");
    let set = settings(0.0);
    let mut g = generate(&flat(), &set, 0, 0, 2, 2);
    let mut t = things();
    let f = Placement { assembly: true, name: "pair".into(), rot: 0, flip: false }.feature(4, 4, 3);
    let report = stamp(&dir, &mut g, &mut t, &[f], [set.trunk, set.leaves]);
    assert_eq!(report.built, 1, "{:?}", report.problems);
    for x in [4, 12] {
        assert_eq!(mat_at(&g, Pos::new(x, 4, g.sea_z + 3)), "oak");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn what_reaches_into_the_area_is_built_and_what_is_far_off_is_not() {
    let dir = project("area");
    let set = settings(0.0);
    let mut g = generate(&flat(), &set, 1, 1, 2, 2);
    let mut t = things();
    let hut = Placement { assembly: false, name: "hut".into(), rot: 0, flip: false };
    // Three metres of it lie inside the area (which starts at region 1,1).
    let over = hut.feature(REGION - 4, REGION + 2, GROUND);
    let far = hut.feature(0, 0, GROUND);
    let report = stamp(&dir, &mut g, &mut t, &[over, far], [set.trunk, set.leaves]);
    assert_eq!(report.built, 1);
    assert_eq!(mat_at(&g, Pos::new(2, 2, g.ground_at(2, 2))), "oak");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_missing_part_or_material_is_reported_and_the_rest_is_built() {
    let dir = project("missing");
    let mut part = Part::from_text(STARTER_PARTS[0].1).unwrap();
    part.rename_material("oak", "moonstone");
    fs::write(dir.join("parts/moon.tpart"), part.text()).unwrap();
    let set = settings(0.0);
    let mut g = generate(&flat(), &set, 0, 0, 2, 2);
    let mut t = things();
    let features = [
        Placement { assembly: false, name: "gone".into(), rot: 0, flip: false }.feature(2, 2, GROUND),
        Placement { assembly: false, name: "moon".into(), rot: 0, flip: false }.feature(20, 20, GROUND),
    ];
    let report = stamp(&dir, &mut g, &mut t, &features, [set.trunk, set.leaves]);
    assert_eq!(report.built, 1);
    assert_eq!(report.problems.len(), 2, "{:?}", report.problems);
    assert!(report.problems[0].starts_with("gone:"));
    assert!(report.problems[1].contains("moonstone"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn trees_are_taken_off_a_building_site() {
    let dir = project("trees");
    let set = settings(0.2);
    let mut g = generate(&flat(), &set, 0, 0, 2, 2);
    let trees = [set.trunk, set.leaves];
    let count = |g: &Generated, x0: i32, y0: i32, w: i32, h: i32| {
        let mut n = 0;
        for z in 0..g.world.d {
            for y in y0..y0 + h {
                for x in x0..x0 + w {
                    let i = g.world.idx(x, y, z);
                    n += (g.world.tile[i] != Tile::Open && trees.contains(&g.world.mat[i])) as usize;
                }
            }
        }
        n
    };
    assert!(count(&g, 16, 16, 7, 6) > 0, "a wood to build in");
    let outside = count(&g, 32, 32, 30, 30);
    let mut t = things();
    let f = Placement { assembly: false, name: "hut".into(), rot: 0, flip: false }.feature(16, 16, GROUND);
    stamp(&dir, &mut g, &mut t, &[f], trees);
    assert_eq!(count(&g, 16, 16, 7, 6), 0);
    assert_eq!(count(&g, 32, 32, 30, 30), outside, "the rest of the wood stands");
    fs::remove_dir_all(dir).unwrap();
}
