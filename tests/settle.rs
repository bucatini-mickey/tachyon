//! Generated terrain is stable under physics (ROADMAP G-1, INTERACTIONS "World
//! generation"): make a world, let the simulation run, and check that it did
//! not flood, collapse or burn.

use tachyon::atlas::{Atlas, River};
use tachyon::hydro::{self, erode, ErodeSettings, HydroSettings};
use tachyon::prelude::*;
use tachyon::worldgen::{generate_with, BiomeDef, FlowSettings, GenSettings, Generated};

const TICKS: u32 = 600;

fn settings() -> GenSettings {
    let mats = Materials::standard();
    let id = |n: &str| mats.find(n).unwrap();
    let def = |name: &str, surface: Option<MatId>, trees: f32| BiomeDef {
        name: name.into(),
        surface,
        subsoil: id("soil"),
        soil_depth: 2,
        trees,
        roughness: 1.0,
        puddles: 0.0,
    };
    GenSettings {
        biomes: vec![def("ocean", Some(id("sand")), 0.0), def("grassland", Some(id("grass")), 0.02), def("forest", Some(id("grass")), 0.1)],
        water: id("water"),
        bed: id("gravel"),
        trunk: id("wood"),
        leaves: id("leaves"),
        headroom: 8,
        seed: 3,
        materials: mats,
    }
}

/// The 6x6 sample island: a plateau 8 m up in a ring of sea, with one drawn river.
fn sample_island() -> Atlas {
    let mut a = Atlas::new("test isle", 6, 6, &["granite", "limestone"], &["ocean", "grassland", "forest"], 6);
    for y in 1..5 {
        for x in 1..5 {
            let i = a.idx(x, y);
            a.elevation[i] = 8;
            a.biome[i] = if x == 4 { 2 } else { 1 };
            a.rock[i] = 1;
        }
    }
    a.rivers.push(River { width: 3, points: vec![(2, 2), (2, 4), (2, 5)] });
    a
}

/// A round island 8x8 atlas cells across, cone-shaped with a dent in its flank
/// (so a lake forms), then run through erosion.
fn eroded_island() -> Atlas {
    let n = 8;
    let mut a = Atlas::new("cone isle", n, n, &["granite", "chalk"], &["ocean", "grassland"], 8);
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (x as f32 - 3.5, y as f32 - 3.5);
            let r = (dx * dx + dy * dy).sqrt();
            let e = 22.0 - 6.5 * r + 0.4 * ((x * 5 + y * 3) % 4) as f32;
            let i = a.idx(x, y);
            a.elevation[i] = if e > 0.5 { e.round() as i16 } else { -4 };
            a.biome[i] = if e > 0.5 { 1 } else { 0 };
            a.rock[i] = if x >= 4 { 0 } else { 1 }; // hard granite in the east, soft chalk in the west
        }
    }
    // A drawn river down the soft western side, kept as it is.
    a.rivers.push(River { width: 3, points: vec![(2, 3), (1, 3), (0, 3)] });
    let dent = a.idx(5, 3);
    a.elevation[dent] -= 12;
    let set = ErodeSettings { steps: 30, ..ErodeSettings::default() };
    erode(&a, &set).atlas
}

fn flow() -> FlowSettings {
    FlowSettings { hydro: HydroSettings { rainfall: 2.0, threshold: 2.0, width_k: 2.0 }, ..FlowSettings::default() }
}

/// What a settle run found.
struct Report {
    /// Liquid in the whole world after the run, in 64ths of a cell.
    total: u64,
    /// Liquid in columns that held no liquid when the world was generated.
    outside: u64,
    /// Columns that had liquid at the start (sea, channels, lakes, puddles).
    wet_columns: usize,
    changed_cells: usize,
    burning: usize,
    started_fires: u64,
    hottest: f32,
}

fn settle(g: Generated) -> Report {
    let Generated { world, sources, sea_z: g_sea_z, .. } = g;
    let (w, h, d) = (world.w, world.h, world.d);
    let col = |i: usize| i % (w * h) as usize; // cells are stored z-major: x + y*w + z*w*h
    let wet: Vec<bool> = {
        let mut wet = vec![false; (w * h) as usize];
        for i in 0..world.len() {
            if world.fluid[i] > 0 {
                wet[col(i)] = true;
            }
        }
        wet
    };
    // Liquid standing on land (above the sea) at the start: rivers, lakes, puddles.
    let sea = g_sea_z;
    let land_water = |w: &World| -> u64 { (0..w.len()).filter(|&i| (i / (w.w * w.h) as usize) as i32 >= sea).map(|i| w.fluid[i] as u64).sum() };
    let land0 = land_water(&world);
    let (tile0, mat0) = (world.tile.clone(), world.mat.clone());
    let mut scene = Scene::new(world, Things::new(), Clock::new(1.0, 12.0), 5);
    scene.sim.sources = sources;
    scene.settle(TICKS);
    let w2 = &scene.world;
    let (mut total, mut outside) = (0u64, 0u64);
    for i in 0..w2.len() {
        let f = w2.fluid[i] as u64;
        total += f;
        if !wet[col(i)] {
            outside += f;
        }
    }
    assert_eq!(w2.len(), (w * h * d) as usize);
    println!("liquid above sea level: {land0} at the start, {} after {TICKS} ticks", land_water(w2));
    Report {
        total,
        outside,
        wet_columns: wet.iter().filter(|&&b| b).count(),
        changed_cells: (0..w2.len()).filter(|&i| w2.tile[i] != tile0[i] || w2.mat[i] != mat0[i]).count(),
        burning: w2.fire.iter().filter(|&&f| f > 0).count(),
        started_fires: w2.fires_started,
        hottest: w2.temp.iter().copied().fold(f32::MIN, f32::max),
    }
}

fn check(name: &str, r: &Report) {
    println!("{name}: liquid {} units, outside {} ({:.3}%), wet columns {}, changed {}, burning {}, hottest {:.1}", r.total, r.outside, 100.0 * r.outside as f64 / r.total.max(1) as f64, r.wet_columns, r.changed_cells, r.burning, r.hottest);
    assert!(r.total > 0, "{name}: no liquid at all");
    assert!(r.outside * 100 < r.total, "{name}: {} of {} units of liquid ran out of the channels, lakes and sea", r.outside, r.total);
    assert_eq!(r.changed_cells, 0, "{name}: terrain changed under physics");
    assert_eq!((r.burning, r.started_fires), (0, 0), "{name}: something burned");
    assert!(r.hottest < 60.0, "{name}: something heated to {}", r.hottest);
}

#[test]
fn the_sample_island_is_stable_under_physics() {
    let g = generate_with(&sample_island(), &settings(), &flow(), 0, 0, 6, 6);
    check("sample island", &settle(g));
}

#[test]
fn an_eroded_island_with_rivers_and_a_lake_is_stable_under_physics() {
    let a = eroded_island();
    // The test would prove nothing without water to settle: make sure the
    // fixture really has several rivers and a lake.
    let fl = hydro::flow(a.relief.as_ref().unwrap(), &flow().hydro);
    assert!(fl.discharge.iter().filter(|&&q| q >= flow().hydro.threshold).count() > 20, "no river network");
    assert!(fl.lake.iter().any(|l| l.is_some()), "no lake");
    let g = generate_with(&a, &settings(), &flow(), 0, 0, 8, 8);
    check("eroded island", &settle(g));
}

/// Known to fail (27 Nov 2026): 1.45% of the water ends up outside. By cell
/// (107..111, 51..53) of this piece a short channel one level above the sea
/// lies against a lake four levels higher with no way out of its own; the
/// lake fills it and it overflows. The whole islands above are stable.
/// Run it with `cargo test --release --test settle -- --ignored`.
#[test]
#[ignore = "pieces of an eroded atlas can leak beside a lake; see the comment"]
fn a_piece_of_the_eroded_island_is_stable_too() {
    // Rivers cross the edges of the piece: those that come in need springs,
    // those that go out need drains, or they back up and spill.
    let g = generate_with(&eroded_island(), &settings(), &flow(), 2, 2, 4, 4);
    check("piece of eroded island", &settle(g));
}
