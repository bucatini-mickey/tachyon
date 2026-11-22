//! Third batch of docs/INTERACTIONS.md rows that had code but no test (tach-002, 22 Nov).
//!
//! Blast smoke, the sound of a blast, liquid pouring through a blast hole, gas
//! decaying faster under open sky, the deep-earth heat sink, burning cells
//! under rain, flowing water and wind lifting the noise floor, springs and
//! drains, and lava melting what it touches.

use std::collections::VecDeque;
use tachyon::prelude::*;
use tachyon::projectile::explode;
use tachyon::sim::{Sim, Source};
use tachyon::sound::{self, Noise};

/// A `w` x `h` x `d` world of open air over a solid granite floor at z = 0.
fn flat(w: i32, h: i32, d: i32) -> World {
    let mats = Materials::standard();
    let granite = mats.id("granite");
    let mut world = World::new(w, h, d, mats);
    for y in 0..h {
        for x in 0..w {
            world.set_tile(Pos::new(x, y, 0), Tile::Wall, granite);
        }
    }
    world
}

fn recompute_sky(world: &mut World) {
    tachyon::sim::light::compute_sky(world, &mut VecDeque::new());
}

fn gas_total(w: &World) -> u32 {
    w.gas.iter().map(|&g| g as u32).sum()
}

#[test]
fn a_blast_leaves_smoke_at_its_centre() {
    let mut world = flat(16, 16, 4);
    let smoke = world.mats.id("smoke");
    let mut things = Things::new();
    let blast = Blast { radius: 3.0, power: 40.0, heat: 0.0, ignite: 0.0 };
    let at = Pos::new(8, 8, 1);
    explode(&mut world, &mut things, at, &blast, &mut Rng::new(1));
    let i = world.index(at).unwrap();
    assert_eq!(world.gas_mat[i], smoke);
    assert!(world.gas[i] >= 200, "only {} smoke at the centre", world.gas[i]);
    let beside = world.index(at.offset(1, 0, 0)).unwrap();
    assert!(world.gas[beside] > 0 && world.gas[beside] < world.gas[i], "smoke beside the blast: {}", world.gas[beside]);
    let far = world.index(Pos::new(0, 0, 1)).unwrap();
    assert_eq!(world.gas[far], 0, "smoke far from the blast");
}

#[test]
fn a_shell_bursting_makes_a_blast_sound_of_100_plus_20_log_power() {
    let mats = Materials::standard();
    let granite = mats.id("granite");
    let mut world = World::new(30, 10, 3, mats);
    for y in 0..10 {
        for x in 0..30 {
            world.set_tile(Pos::new(x, y, 0), Tile::Wall, granite);
        }
    }
    world.set_tile(Pos::new(20, 5, 1), Tile::Wall, granite);
    let mut s = Scene::new(world, Things::new(), Clock::new(1.0, 12.0), 3);
    let bolt = s.things.add_kind(ThingKind::new("shell", '*', Rgb(255, 200, 90), Layer::Effect));
    let blast = Blast { radius: 1.0, power: 100.0, heat: 0.0, ignite: 0.0 };
    let p = Projectile::launch(&mut s.things, bolt, Pos::new(5, 5, 1), Pos::new(20, 5, 1), 1.0, blast, None);
    s.projectiles.push(p);
    let mut heard = None;
    for _ in 0..40 {
        s.tick();
        if let Some(b) = s.sounds.iter().find(|x| x.kind == SoundKind::Blast) {
            heard = Some(b.db);
            break;
        }
    }
    let db = heard.expect("a bursting shell made no sound");
    assert!((db - 140.0).abs() < 0.01, "a power-100 blast is {db} dB, not 100 + 20 log10(100) = 140");
    assert!((sound::blast_db(1.0) - 100.0).abs() < 0.01 && sound::blast_db(10.0) > sound::blast_db(5.0));
}

#[test]
fn water_pours_through_a_hole_a_blast_breaks_in_its_tank() {
    let mut world = flat(24, 14, 4);
    let (wood, water) = (world.mats.id("wood"), world.mats.id("water"));
    // A wooden tank, x 6..=12, y 4..=10, walls two levels high, full of water.
    for z in 1..=2 {
        for x in 5..=13 {
            for y in 3..=11 {
                if x == 5 || x == 13 || y == 3 || y == 11 {
                    world.set_tile(Pos::new(x, y, z), Tile::Wall, wood);
                }
            }
        }
    }
    for x in 6..=12 {
        for y in 4..=10 {
            world.set_fluid(Pos::new(x, y, 1), water, FULL);
        }
    }
    let before = world.total_fluid(water);
    let outside = |w: &World| -> u64 {
        (0..w.len()).filter(|&i| w.pos(i).x > 13).map(|i| w.fluid[i] as u64).sum()
    };
    let mut sim = Sim::new(5);
    for t in 0..60 {
        sim.step(&mut world, t);
    }
    assert_eq!(outside(&world), 0, "the sealed tank leaked");
    // A blast against the east wall breaks it (wood is 80, so power 200 does).
    let mut things = Things::new();
    let blast = Blast { radius: 2.0, power: 300.0, heat: 0.0, ignite: 0.0 };
    let report = explode(&mut world, &mut things, Pos::new(13, 7, 2), &blast, &mut Rng::new(2));
    assert!(report.broken > 0, "the blast broke nothing");
    assert_ne!(world.tile[world.idx(13, 7, 1)], Tile::Wall, "the wall at the blast is still standing");
    world.wake.wake_all();
    for t in 60..400 {
        sim.step(&mut world, t);
    }
    assert!(outside(&world) > 0, "no water came through the hole");
    // Thin films that spread out evaporate (by design), so some may be lost, but none appears.
    let after = world.total_fluid(water);
    assert!(after <= before && after * 100 >= before * 90, "water went from {before} to {after} while pouring");
}

#[test]
fn gas_decays_faster_under_open_sky_than_under_a_roof() {
    // A gas that only decays: it neither rises nor is blown, so decay is all that acts.
    let build = |roofed: bool| -> World {
        let mut world = flat(12, 12, 6);
        let inert = world.mats.add(Material { name: "vapour".into(), kind: MatKind::Gas { rise: 0.0, decay: 0.01, opacity: 0 }, ..Default::default() });
        if roofed {
            let granite = world.mats.id("granite");
            for x in 0..12 {
                for y in 0..12 {
                    world.set_tile(Pos::new(x, y, 3), Tile::Wall, granite);
                }
            }
        }
        recompute_sky(&mut world);
        for x in 3..9 {
            for y in 3..9 {
                world.add_gas(Pos::new(x, y, 1), inert, 200);
            }
        }
        world
    };
    let (mut open, mut roofed) = (build(false), build(true));
    let probe = Pos::new(5, 5, 1);
    assert!(open.open_sky[open.index(probe).unwrap()] && !roofed.open_sky[roofed.index(probe).unwrap()]);
    let (start_open, start_roofed) = (gas_total(&open), gas_total(&roofed));
    assert_eq!(start_open, start_roofed);
    let mut sim = Sim::new(9);
    sim.heat = false;
    for t in 0..60 {
        sim.step(&mut open, t);
        sim.step(&mut roofed, t);
    }
    let (left_open, left_roofed) = (gas_total(&open), gas_total(&roofed));
    // Open: about 0.96^60 = 9% is left (a little more where it spreads under the roof edge); roofed: 0.99^60 = 55%.
    assert!(left_roofed > start_roofed * 4 / 10, "the roofed gas thinned to {left_roofed} of {start_roofed}");
    assert!(left_open * 2 < left_roofed, "open sky left {left_open}, a roof left {left_roofed}: it should be much less");
}

#[test]
fn buried_rock_drifts_to_the_deep_earth_temperature() {
    let mut world = flat(12, 12, 8);
    let granite = world.mats.id("granite");
    for z in 1..=3 {
        for x in 0..12 {
            for y in 0..12 {
                world.set_tile(Pos::new(x, y, z), Tile::Wall, granite);
            }
        }
    }
    recompute_sky(&mut world);
    world.ambient = 0.0;
    world.ground_temp = 30.0;
    for t in world.temp.iter_mut() {
        *t = 0.0;
    }
    let deep = world.index(Pos::new(6, 6, 1)).unwrap();
    let mut sim = Sim::new(1);
    sim.fluids = false;
    sim.gases = false;
    for t in 0..3000 {
        world.wake.wake_all(); // a drift this slow would otherwise let the chunk sleep
        sim.step(&mut world, t);
    }
    let t = world.temp[deep];
    // 30 * (1 - 0.9996^3000) = about 21, less what leaks up into the cold air above.
    assert!(t > 8.0 && t < 30.5, "buried rock reached {t:.1} C, ground temperature 30");
}

#[test]
fn rain_puts_out_a_burning_floor_in_the_open_but_not_under_a_roof() {
    let mut world = flat(24, 12, 6);
    let (wood, granite) = (world.mats.id("wood"), world.mats.id("granite"));
    for x in 1..=20 {
        for y in 1..=10 {
            world.set_tile(Pos::new(x, y, 1), Tile::Floor, wood);
        }
    }
    // A roof over the east half.
    for x in 12..=21 {
        for y in 0..=11 {
            world.set_tile(Pos::new(x, y, 3), Tile::Wall, granite);
        }
    }
    recompute_sky(&mut world);
    let open: Vec<usize> = (2..=8).map(|x| world.idx(x, 5, 1)).collect();
    let covered: Vec<usize> = (14..=20).map(|x| world.idx(x, 5, 1)).collect();
    assert!(open.iter().all(|&i| world.open_sky[i]) && covered.iter().all(|&i| !world.open_sky[i]));
    for &i in open.iter().chain(&covered) {
        world.fire[i] = 250; // long enough to outlast the test
        world.touch(i);
    }
    world.rain = 1.0;
    let mut sim = Sim::new(4);
    for t in 0..150 {
        sim.step(&mut world, t);
    }
    let lit = |w: &World, v: &[usize]| v.iter().filter(|&&i| w.fire[i] > 0).count();
    assert_eq!(lit(&world, &open), 0, "{} exposed cells are still burning in a downpour", lit(&world, &open));
    assert!(lit(&world, &covered) >= 5, "only {} of 7 roofed cells are still burning", lit(&world, &covered));
}

#[test]
fn flowing_water_lifts_the_noise_floor_and_still_water_does_not() {
    let mut world = flat(48, 16, 3);
    let water = world.mats.id("water");
    // A weir on the left chunk (x < 16); still water on the right chunk (x >= 32).
    for x in 2..8 {
        for y in 2..8 {
            world.set_fluid(Pos::new(x, y, 1), water, FULL);
            let i = world.idx(x, y, 1);
            world.flow_x[i] = 4.0;
        }
    }
    for x in 34..40 {
        for y in 2..8 {
            world.set_fluid(Pos::new(x, y, 1), water, FULL);
        }
    }
    recompute_sky(&mut world);
    world.wake.wake_all();
    let mut noise = Noise::new();
    noise.update(&world, 0.0);
    let (weir, pond) = (noise.floor(&world, Pos::new(5, 5, 1)), noise.floor(&world, Pos::new(36, 5, 1)));
    assert!((pond - sound::QUIET).abs() < 0.01, "still water made the floor {pond} dB");
    assert!(weir > sound::QUIET + 10.0, "a weir only lifted the floor to {weir} dB");
    assert!(weir <= sound::QUIET + sound::WATER_LIFT + 0.01, "water lifted the floor past its cap: {weir} dB");
}

#[test]
fn wind_lifts_the_noise_floor_in_the_open_and_less_indoors() {
    let mut world = flat(24, 12, 4);
    let granite = world.mats.id("granite");
    for x in 12..=20 {
        for y in 2..=8 {
            world.set_tile(Pos::new(x, y, 3), Tile::Wall, granite); // a roof
        }
    }
    recompute_sky(&mut world);
    let (out, under) = (Pos::new(4, 5, 1), Pos::new(16, 5, 1));
    assert!(world.open_sky[world.index(out).unwrap()] && !world.open_sky[world.index(under).unwrap()]);
    let mut noise = Noise::new();
    noise.update(&world, 0.0);
    assert!((noise.floor(&world, out) - sound::QUIET).abs() < 0.01, "a calm day is not quiet");
    noise.update(&world, 12.5);
    let (o, u) = (noise.floor(&world, out), noise.floor(&world, under));
    assert!(o > sound::QUIET + 5.0, "a 12.5 m/s wind only lifted the open floor to {o} dB");
    assert!(u < o - 3.0, "indoors is {u} dB against {o} dB outside");
    noise.update(&world, 40.0);
    let gale = noise.floor(&world, out);
    assert!(gale > o && gale <= sound::QUIET + sound::WIND_LIFT + 0.01, "a gale made it {gale} dB");
}

#[test]
fn a_spring_holds_its_cell_topped_up_and_a_drain_empties_it() {
    let mut world = flat(12, 12, 4);
    let water = world.mats.id("water");
    // A walled pit, so water cannot wander off.
    let granite = world.mats.id("granite");
    for (x, y) in [(5, 5), (7, 5), (6, 4), (6, 6)] {
        world.set_tile(Pos::new(x, y, 1), Tile::Wall, granite);
    }
    let pit = Pos::new(6, 5, 1);
    let mut sim = Sim::new(3);
    sim.heat = false;
    sim.sources.push(Source { pos: pit, mat: water, rate: 20 });
    for t in 0..10 {
        sim.step(&mut world, t);
    }
    assert_eq!(world.fluid[world.index(pit).unwrap()], FULL, "a spring did not fill its cell");
    let held = world.total_fluid(water);
    for t in 10..60 {
        sim.step(&mut world, t);
    }
    assert_eq!(world.total_fluid(water), held, "a spring overflowed instead of holding its level");
    sim.sources[0].rate = -30;
    for t in 60..100 {
        sim.step(&mut world, t);
    }
    assert_eq!(world.total_fluid(water), 0, "a drain left {} water", world.total_fluid(water));
}

#[test]
fn lava_melts_an_ice_wall_it_touches() {
    let mut world = flat(12, 12, 4);
    let (lava, ice, water) = (world.mats.id("lava"), world.mats.id("ice"), world.mats.id("water"));
    world.set_fluid(Pos::new(5, 5, 1), lava, FULL);
    let wall = Pos::new(6, 5, 1);
    world.set_tile(wall, Tile::Wall, ice);
    world.set_temp(wall, -5.0);
    let i = world.index(wall).unwrap();
    let mut sim = Sim::new(4);
    sim.fluids = false; // keep the lava where it is
    let melted = (0..100u64).find(|&t| {
        sim.step(&mut world, t);
        world.tile[i] != Tile::Wall
    });
    assert!(melted.is_some(), "ice beside lava never melted (temp {})", world.temp[i]);
    assert_eq!(world.mat[i], AIR);
    assert!(world.total_fluid(water) > 0, "the melted ice left no water");
}
