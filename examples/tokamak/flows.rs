//! The editor driven by keys and clicks, as a person would use it, on real files in a temporary
//! folder: making assets, choosing glyphs, building from parts, saving, loading, placing in a world.

use super::*;
use tachyon::atlas::GROUND;
use tachyon::geom::Pos;
use tachyon::rng::Rng;
use tachyon::things::{Layer, ThingKind, Things};

const SIZE: (u16, u16) = (110, 34);

/// A project of its own in the temporary folder.
fn shop(tag: &str) -> (Tokamak, PathBuf) {
    let root = std::env::temp_dir().join(format!("tokamak-{}-{tag}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    (reopen(&root), root)
}

/// The same project opened afresh, as after closing the window and starting again.
fn reopen(root: &Path) -> Tokamak {
    let mut t = Tokamak::blank("test", Vec::new());
    t.root = root.to_path_buf();
    t.import_from = root.to_path_buf();
    t.load_project("test").expect("project loads");
    t.screen(SIZE.0, SIZE.1);
    t
}

/// Plays a key script and hands back the screen.
fn play(t: &mut Tokamak, script: &str) -> Frame {
    let mut f = t.screen(SIZE.0, SIZE.1);
    t.run_script(script, &mut f).unwrap_or_else(|e| panic!("{script}: {e}"));
    f
}

fn click(t: &mut Tokamak, x: i32, y: i32, button: MouseButton) {
    for kind in [MouseKind::Down(button), MouseKind::Up(button)] {
        t.on_mouse(MouseEvent { kind, x, y, ctrl: false, shift: false, alt: false });
    }
    t.screen(SIZE.0, SIZE.1);
}

fn read(t: &Tokamak, path: &str) -> String {
    fs::read_to_string(t.dir.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn part(t: &Tokamak, name: &str) -> Part {
    Part::from_text(&read(t, &format!("parts/{name}.tpart"))).unwrap()
}

fn entry<'a>(t: &'a Tokamak, name: &str) -> &'a Entry {
    t.lib.iter().find(|e| e.name == name).unwrap_or_else(|| panic!("no entry {name}"))
}

/// Tabs, by presses of Tab from the Part tab.
const TO_ASSEMBLY: &str = "Tab";
const TO_WORLD: &str = "Tab*2";
const TO_LIBRARY: &str = "Tab*3";
const TO_ART: &str = "Tab*4";
const TO_ASSETS: &str = "Tab*5";

/// Back to the Part tab from wherever it is.
fn to_part(t: &mut Tokamak) {
    while t.mode != Mode::Part {
        play(t, "Tab");
    }
}

#[test]
fn a_glyph_found_by_name_goes_on_a_material_and_survives_a_reload() {
    let (mut t, root) = shop("glyph");
    play(&mut t, TO_LIBRARY);
    assert_eq!(t.lib[t.pick].name, "stone block");
    // Looking round the groups chooses nothing.
    play(&mut t, "g PgDn PgDn Enter");
    assert_eq!(entry(&t, "stone block").glyph, '#');
    // Search by what it looks like, not by its name in the catalogue.
    let f = play(&mut t, "g ^f word:tree");
    assert!(f.to_text().contains("Find a glyph: tree_"), "{}", f.to_text());
    assert!(f.to_text().contains("club"));
    play(&mut t, "Enter Enter");
    assert_eq!(entry(&t, "stone block").glyph, '♣');
    assert!(t.dirty[Mode::Library.i()]);
    // The floor glyph too, by its code; then an ink from the swatches.
    play(&mut t, "g Tab ^f word:2248 Enter Tab Right Enter ^s");
    assert!(!t.dirty[Mode::Library.i()], "{}", t.note);
    let e = entry(&t, "stone block").clone();
    assert_eq!(e.floor, '≈');
    let back = reopen(&root);
    let e2 = entry(&back, "stone block");
    assert_eq!((e2.glyph, e2.floor, e2.fg), (e.glyph, e.floor, e.fg));
    // Undo (before saving) takes the whole look back as one step.
    let mut t = back;
    play(&mut t, "Tab*3 g ^f word:heart Enter Enter");
    assert_eq!(entry(&t, "stone block").glyph, '♥');
    play(&mut t, "^z");
    assert_eq!(entry(&t, "stone block").glyph, '♣');
    assert!(!t.dirty[Mode::Library.i()], "undone back to what is saved");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_search_result_can_be_clicked() {
    let (mut t, root) = shop("click");
    play(&mut t, "Tab*3 g ^f word:water");
    // The first row of results: the glyph sits two cells in.
    let (x, y, ..) = *t.hits.iter().find(|h| h.3 == Hit::SearchHit(0)).expect("a result to click");
    click(&mut t, x + 2, y, MouseButton::Left);
    assert!(t.look.as_ref().is_some_and(|l| l.search.is_none()), "the search closes, the dialog stays");
    assert_eq!(t.look.as_ref().unwrap().glyph, '≈');
    play(&mut t, "Enter");
    assert_eq!(t.lib[t.pick].glyph, '≈');
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_building_with_two_floors_is_drawn_saved_and_loaded_again() {
    let (mut t, root) = shop("part");
    // A 6 x 5 house of two levels: a room, a door with a socket, stairs up, and the floor above.
    play(&mut t, "^n word:shed_6_5_2 Enter");
    assert_eq!((t.part.bp.w, t.part.bp.h, t.part.bp.d), (6, 5, 2));
    play(&mut t, "b Right*5 Down*4 b"); // walls round, floor inside
    play(&mut t, "Home Right*2 f k Space k"); // the door: floor with the first thing on it
    play(&mut t, "s word:door Enter s s"); // a socket facing south
    play(&mut t, "Up Left u Space"); // stairs up inside
    play(&mut t, "PgUp c"); // the floor above, from the one below
    play(&mut t, "i word:house Tab word:small_wood Tab Bksp word:3 Enter");
    assert_eq!(t.part.meta.role, "house", "{}", t.note);
    play(&mut t, "^s");
    assert!(t.note.starts_with("Saved test/parts/shed.tpart"), "{}", t.note);
    let saved = part(&t, "shed");
    assert!(saved.same_as(&t.part));
    assert_eq!(saved.meta.weight, 3);
    assert_eq!(saved.sockets.len(), 1);
    assert_eq!((saved.sockets[0].dir, saved.sockets[0].tag.as_str()), (2, "door"));
    let kinds: Vec<_> = saved.bp.cells.iter().flatten().flat_map(|c| c.things.clone()).collect();
    assert_eq!(kinds, ["door"]);
    assert_eq!(saved.bp.get(1, 3, 1).map(|c| c.tile), Some(Tile::StairDown), "the stair up below comes out above");
    assert_eq!(saved.bp.get(1, 3, 0).map(|c| c.tile), Some(Tile::StairUp));
    // Open something else, then this one again.
    play(&mut t, "^n word:other Enter ^o word:shed Enter");
    assert_eq!(t.part.bp.name, "shed");
    assert!(t.part.same_as(&saved));
    // And after a restart.
    let back = reopen(&root);
    assert!(back.part.same_as(&saved), "{}", back.note);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_rectangle_is_copied_cut_and_pasted() {
    let (mut t, root) = shop("copy");
    play(&mut t, "^n word:p_8_4 Enter b Right*2 Down*2 b"); // a 3 x 3 room at the left
    let at = |t: &Tokamak, x: i32, y: i32| t.part.bp.get(x, y, 0).map(|c| c.tile);
    play(&mut t, "Home Up*9 r Right*2 Down*2 C Up*9 End Left*2 P");
    assert_eq!((at(&t, 5, 0), at(&t, 6, 1), at(&t, 1, 1)), (Some(Tile::Wall), Some(Tile::Floor), Some(Tile::Floor)), "{}", t.note);
    play(&mut t, "^z");
    assert_eq!(at(&t, 6, 1), None);
    // Cut takes it away; paste near the edge says what did not fit.
    play(&mut t, "Home Up*9 r Right*2 Down*2 X");
    assert_eq!(at(&t, 0, 0), None);
    play(&mut t, "Up*9 End P");
    assert!(t.note.contains("outside"), "{}", t.note);
    assert_eq!(at(&t, 7, 0), Some(Tile::Wall));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_press_that_changes_nothing_is_not_unsaved_work() {
    let (mut t, root) = shop("noop");
    play(&mut t, "Del x o Space");
    // "open" painted on an empty cell is something (it digs); Del on an empty cell is not.
    assert!(t.dirty[Mode::Part.i()]);
    play(&mut t, "^z Del Del x");
    assert!(!t.dirty[Mode::Part.i()] || t.hist[Mode::Part.i()].0.is_empty());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn writing_over_another_file_asks_and_keeps_a_copy_of_it() {
    let (mut t, root) = shop("over");
    play(&mut t, "^n word:tower_4_4 Enter Space ^s");
    let first = read(&t, "parts/tower.tpart");
    // A new part of the same name must not take the old one's place unasked.
    play(&mut t, "^n word:tower_4_4 Enter");
    assert!(t.note.contains("already saved"), "{}", t.note);
    play(&mut t, "f Space ^s");
    assert!(matches!(t.confirm, Some(Act::Overwrite(Mode::Part))), "{}", t.note);
    play(&mut t, "n");
    assert_eq!(read(&t, "parts/tower.tpart"), first);
    play(&mut t, "^s y");
    let second = read(&t, "parts/tower.tpart");
    assert_ne!(second, first);
    let copy = |t: &Tokamak, n: &str| fs::read_to_string(t.dir.join("backup/parts").join(n)).unwrap_or_default();
    assert_eq!(copy(&t, "tower.tpart"), first, "backup holds the file that was written over");
    // The next session keeps what it found, beside the older copy rather than over it.
    let mut t = reopen(&root);
    play(&mut t, "Home Del ^s");
    assert_ne!(read(&t, "parts/tower.tpart"), second, "{}", t.note);
    assert_eq!((copy(&t, "tower.tpart"), copy(&t, "tower.tpart.2")), (first, second.clone()));
    // Writing another document over it takes a fresh copy too.
    let third = read(&t, "parts/tower.tpart");
    play(&mut t, "^n word:tower_3_3 Enter Space ^s y");
    assert_eq!(copy(&t, "tower.tpart.3"), third, "{}", t.note);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn work_not_saved_is_offered_back_after_the_window_is_closed() {
    let (mut t, root) = shop("recover");
    play(&mut t, "^n word:keep_5_5 Enter b Right*4 Down*4 b");
    play(&mut t, "Tab*4 Space"); // and a stroke of art
    let built = t.part.clone();
    t.tick(); // the copy is written a moment after the change
    assert!(t.dir.join("recovery/part.tpart").exists());
    drop(t); // the window closed
    let mut t = reopen(&root);
    assert_eq!(t.keep.found, [Mode::Part, Mode::Art]);
    let f = play(&mut t, "Tab x");
    assert!(f.to_text().contains("Unsaved work from last time"), "{}", f.to_text());
    assert!(!t.keep.found.is_empty(), "only y or n answers");
    play(&mut t, "y");
    assert!(t.part.same_as(&built), "{}", t.note);
    assert!(t.dirty[Mode::Part.i()] && t.dirty[Mode::Art.i()]);
    play(&mut t, "^a");
    assert!(!t.dirty.iter().any(|d| *d), "{}", t.note);
    assert!(part(&t, "keep").same_as(&built));
    assert!(!t.dir.join("recovery").exists(), "nothing left to recover");
    // Saying n puts the copy in the trash rather than erasing it.
    play(&mut t, "Tab*2 Right Space");
    to_part(&mut t);
    play(&mut t, "Down Right Right Space");
    assert!(t.dirty[Mode::Part.i()], "{}", t.note);
    t.tick();
    drop(t);
    let mut t = reopen(&root);
    play(&mut t, "n");
    assert!(t.keep.found.is_empty());
    assert!(t.dir.join("trash/part.tpart").exists());
    assert!(part(&t, "keep").same_as(&built), "the saved file is untouched");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn quitting_asks_and_a_second_ctrl_c_keeps_the_work() {
    let (mut t, root) = shop("quit");
    let flow = |t: &mut Tokamak, k: Key| t.on_key(KeyEvent::plain(k));
    assert_eq!(flow(&mut t, Key::Esc), Flow::Continue, "one Esc does not close a clean editor");
    assert_eq!(flow(&mut t, Key::Char('z')), Flow::Continue);
    assert_eq!(flow(&mut t, Key::Esc), Flow::Continue);
    assert_eq!(flow(&mut t, Key::Esc), Flow::Quit, "two do");
    play(&mut t, "Space");
    assert_eq!(flow(&mut t, Key::Esc), Flow::Continue);
    assert!(matches!(t.confirm, Some(Act::Quit)));
    assert_eq!(flow(&mut t, Key::Char('k')), Flow::Continue);
    assert_eq!(t.on_interrupt(), Flow::Continue, "Ctrl+C asks too");
    assert_eq!(t.on_interrupt(), Flow::Quit, "and twice means it");
    let back = reopen(&root);
    assert_eq!(back.keep.found, [Mode::Part], "nothing was lost");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn renaming_a_material_renames_it_in_every_part_and_undo_renames_it_back() {
    let (mut t, root) = shop("rename");
    play(&mut t, &format!("{TO_ASSETS} K"));
    let mats = |t: &Tokamak, p: &str| part(t, p).uses().0;
    let before = (mats(&t, "cottage"), read(&t, "parts/cottage.tpart"), read(&t, "library.tlib"));
    // Choose oak in the library and rename it: parts use it, so it asks.
    play(&mut t, "Tab*4"); // Assets -> Library
    assert_eq!(t.mode, Mode::Library, "{:?}", t.mode);
    t.pick = t.lib.iter().position(|e| e.name == "oak").unwrap();
    play(&mut t, "r ^u word:teak Enter");
    assert!(matches!(t.confirm, Some(Act::Rename(..))), "{}", t.note);
    assert!(t.warn.contains("cottage"), "{}", t.warn);
    play(&mut t, "y");
    assert!(mats(&t, "cottage").contains(&"teak".to_string()), "{}", t.note);
    assert!(!mats(&t, "cottage").contains(&"oak".to_string()));
    assert!(read(&t, "library.tlib").contains("material teak |"));
    // Swap the names of two materials: each cell keeps its own material.
    let pine = |t: &Tokamak| part(t, "hut").bp.get(1, 1, 0).unwrap().mat.clone();
    let wall = |t: &Tokamak| part(t, "hut").bp.get(0, 0, 0).unwrap().mat.clone();
    assert_eq!((wall(&t).as_str(), pine(&t).as_str()), ("teak", "pine plank"));
    let rename = |t: &mut Tokamak, from: &str, to: &str| {
        let i = t.lib.iter().position(|e| e.name == from).unwrap();
        t.rename_entry(i, to);
        if t.confirm.is_some() {
            play(t, "y");
        }
    };
    rename(&mut t, "teak", "spare");
    rename(&mut t, "pine plank", "teak");
    rename(&mut t, "spare", "pine plank");
    assert_eq!((wall(&t).as_str(), pine(&t).as_str()), ("pine plank", "teak"));
    // Undo every one of them.
    play(&mut t, "^z ^z ^z ^z");
    assert_eq!(mats(&t, "cottage"), before.0, "{}", t.note);
    assert_eq!(read(&t, "parts/cottage.tpart"), before.1);
    assert_eq!(read(&t, "library.tlib"), before.2);
    assert!(!t.dirty[Mode::Library.i()]);
    // A name already taken, or one that would break a part file, is refused.
    let n = t.lib.len();
    let chair = t.lib.iter().position(|e| e.name == "chair").unwrap();
    t.rename_entry(chair, "table");
    assert!(t.confirm.is_none() && t.note.contains("already"), "{}", t.note);
    t.rename_entry(chair, "arm,chair");
    assert!(t.note.contains(','), "{}", t.note);
    play(&mut t, "k word:bed Enter");
    assert_eq!(t.lib.len(), n, "{}", t.note);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn parts_snap_together_and_the_assembly_loads_again() {
    let (mut t, root) = shop("assembly");
    play(&mut t, &format!("{TO_ASSETS} K Tab*2"));
    assert_eq!(t.mode, Mode::Assembly);
    play(&mut t, "^n word:wall Enter a word:tower Enter Enter a word:wall-run Enter Enter");
    assert_eq!(t.board.asm.items.len(), 2, "{}", t.note);
    assert!(t.board.asm.problems().is_empty(), "snapped clean");
    assert!(!t.board.asm.open_sockets().is_empty());
    assert_eq!(t.board.asm.partner_of(0, 0).map(|p| p.0).or(t.board.asm.partner_of(0, 1).map(|p| p.0)).or(t.board.asm.partner_of(0, 2).map(|p| p.0)).or(t.board.asm.partner_of(0, 3).map(|p| p.0)), Some(1), "the run meets the tower");
    play(&mut t, "^s");
    let saved = read(&t, "assemblies/wall.tasm");
    let items = t.board.asm.items.clone();
    play(&mut t, "^n word:x Enter ^o word:wall Enter");
    assert_eq!(t.board.asm.items, items);
    let back = reopen(&root);
    assert_eq!(back.board.asm.items.len(), 2);

    // Taking a piece off to snap it on elsewhere, then undoing, puts it back where it was.
    let at = items[1].at;
    play(&mut t, "] s Space Enter"); // the second piece: the wall run
    assert_eq!(t.board.asm.items.len(), 2);
    assert_ne!(t.board.asm.items[1].at, at);
    play(&mut t, "^z");
    assert_eq!(t.board.asm.items.len(), 2, "the piece is not lost: {}", t.note);
    assert_eq!(t.board.asm.items[1].at, at);
    play(&mut t, "s Esc");
    assert_eq!(t.board.asm.items, items);
    // Saving while it is off the board still saves it.
    play(&mut t, "s ^s");
    assert_eq!(read(&t, "assemblies/wall.tasm"), saved);
    play(&mut t, "Esc");
    // A move can be called off, and a move made can be undone.
    play(&mut t, "m Right*3 Esc");
    assert_eq!(t.board.asm.items, items);
    play(&mut t, "m Right*3 Enter");
    assert_eq!(t.board.asm.items[1].at.x, at.x + 3);
    play(&mut t, "^z");
    assert_eq!(t.board.asm.items, items);
    // Baked, it is one part, which can be saved.
    play(&mut t, "B ^s");
    assert_eq!(t.mode, Mode::Part);
    assert!(part(&t, "wall").bp.h >= 8 || part(&t, "wall").bp.w >= 8);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn floors_snap_one_on_another_by_up_and_down_sockets() {
    let (mut t, root) = shop("floors");
    // Two storeys made as two parts: stairs up with an `up` socket, stairs down with a `down` one.
    for (name, stair, turns) in [("lower", "u", 4), ("upper", "n", 5)] {
        play(&mut t, &format!("^n word:{name}_5_5 Enter b Right*4 Down*4 b Home Right*2 Up*9 Down*2 {stair} Space s ^u word:floor Enter s*{turns} ^s"));
        let p = part(&t, name);
        assert_eq!((p.sockets.len(), p.sockets[0].dir), (1, if name == "lower" { 4 } else { 5 }), "{}", t.note);
    }
    play(&mut t, &format!("{TO_ASSEMBLY} ^n word:house Enter a word:lower Enter Enter a word:upper Enter Enter"));
    let items = &t.board.asm.items;
    assert_eq!(items.len(), 2, "{}", t.note);
    assert_eq!(items[1].at, items[0].at.offset(0, 0, 1), "one floor on the other");
    assert!(t.board.asm.open_sockets().is_empty() && t.board.asm.problems().is_empty());
    // Baked into one two-storey building, saved and placed in a world.
    play(&mut t, "B ^s");
    let house = part(&t, "house");
    assert_eq!((house.bp.w, house.bp.h, house.bp.d), (5, 5, 2));
    assert_eq!(house.bp.get(2, 2, 0).map(|c| c.tile), Some(Tile::StairUp));
    assert_eq!(house.bp.get(2, 2, 1).map(|c| c.tile), Some(Tile::StairDown));
    play(&mut t, "Tab*2 ^n word:town Enter a word:house Enter Enter PgUp");
    let b = t.world.built.as_ref().unwrap();
    let f = &t.world.atlas.features[0];
    let z = b.sea_z + b.ground_at(f.x, f.y);
    let at = |x: i32, y: i32, z: i32| b.scene.world.tile(Pos::new(f.x - b.origin.0 + x, f.y - b.origin.1 + y, z));
    assert_eq!((at(2, 2, z), at(2, 2, z + 1), at(0, 0, z + 1)), (Tile::StairUp, Tile::StairDown, Tile::Wall));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn saving_a_part_changes_the_copies_of_it_on_the_board() {
    let (mut t, root) = shop("refresh");
    play(&mut t, &format!("{TO_ASSETS} K Tab*2 ^n word:v Enter a word:hut Enter Enter"));
    let had = t.board.asm.items[0].part.content(0, 0, 0).unwrap().mat.clone();
    play(&mut t, "o"); // open it in the Part tab
    assert_eq!((t.mode, t.part.bp.name.as_str()), (Mode::Part, "hut"));
    play(&mut t, "] ] ] Home w Space ^s");
    let now = t.board.asm.items[0].part.content(0, 0, 0).unwrap().mat.clone();
    assert_ne!(had, now, "{}", t.note);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn parts_are_placed_in_a_world_saved_loaded_and_built_by_the_engine() {
    let (mut t, root) = shop("world");
    play(&mut t, &format!("{TO_ASSETS} K Tab*3"));
    assert_eq!(t.mode, Mode::World);
    play(&mut t, "^n word:isle_4_3 Enter");
    assert!(t.world.loaded);
    let (x, y) = (t.world.cx, t.world.cy);
    play(&mut t, "a word:cottage Enter Enter");
    play(&mut t, "Right*12 a word:hut Enter r Enter");
    assert_eq!(t.world.atlas.features.len(), 2, "{}", t.note);
    let f = &t.world.atlas.features[1];
    assert_eq!((f.kind.as_str(), f.label.as_str(), f.x, f.y, f.z), ("bp:hut", "turn1", x + 12, y, GROUND));
    // What is under the cursor: the engine's own cells, in the library's materials.
    play(&mut t, "Home");
    let b = t.world.built.as_ref().unwrap();
    let at = Pos::new(x - b.origin.0, y - b.origin.1, b.sea_z + b.ground_at(x, y));
    let w = &b.scene.world;
    assert_eq!((w.tile(at), w.mats.get(w.mat[w.index(at).unwrap()]).name.as_str()), (Tile::Wall, "lib:oak"));
    assert!(b.problems.is_empty(), "{:?}", b.problems);
    // The upper floor is a level up.
    play(&mut t, "PgUp");
    let f = play(&mut t, "");
    assert!(f.to_text().contains("level +1"), "{}", f.to_text());
    play(&mut t, "PgDn ^s");
    let saved = read(&t, "worlds/isle.atlas");
    assert!(saved.contains("bp:cottage") && saved.contains("bp:hut turn1"), "{saved}");

    // Move, call it off, move it for real, undo.
    play(&mut t, "[ m Right*5 Esc");
    assert_eq!(t.world.atlas.to_text(), saved);
    assert!(!t.dirty[Mode::World.i()]);
    play(&mut t, "m Down*9 Enter");
    assert!(t.dirty[Mode::World.i()]);
    assert_ne!(t.world.atlas.to_text(), saved);
    play(&mut t, "^z");
    assert_eq!(t.world.atlas.to_text(), saved);
    // Saving while one is picked up keeps it where it was.
    play(&mut t, "[ m ^s");
    assert!(t.world.ghost.is_some() && t.world.atlas.features.len() == 1);
    assert_eq!(read(&t, "worlds/isle.atlas"), saved);
    play(&mut t, "Esc Del");
    assert_eq!(t.world.atlas.features.len(), 1, "{}", t.note);
    play(&mut t, "^z");
    assert_eq!(t.world.atlas.features.len(), 2);

    // Opened again, it is as it was saved.
    let back = reopen(&root);
    assert_eq!(back.world.atlas.features, t.world.atlas.features, "{}", back.note);

    // A game builds the same from the file, with its own materials of the same names.
    let atlas = Atlas::from_text(&saved).unwrap();
    let mut set = atlas_palette::gen_settings(1805);
    for e in t.lib.iter().filter(|e| !e.kind) {
        if set.materials.find(&e.name).is_none() {
            set.materials.add(tachyon::material::Material { name: e.name.clone(), ..Default::default() });
        }
    }
    let mut things = Things::new();
    for e in t.lib.iter().filter(|e| e.kind) {
        things.add_kind(ThingKind::new(&e.name, e.glyph, e.fg, Layer::Furniture));
    }
    let mut g = tachyon::worldgen::generate(&atlas, &set, 0, 0, atlas.w, atlas.h);
    let report = tachyon::place::stamp_all(&mut g, &mut things, &atlas.features, &[set.trunk, set.leaves], &mut |p| tachyon::place::load(&t.dir, p));
    assert_eq!((report.built, report.problems.len()), (2, 0), "{:?}", report.problems);
    let corner = Pos::new(x, y, g.ground_at(x, y));
    assert_eq!(g.world.mats.get(g.world.mat[g.world.index(corner).unwrap()]).name, "oak");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_click_places_a_part_in_the_world_and_an_assembly_can_be_placed() {
    let (mut t, root) = shop("click-world");
    play(&mut t, &format!("{TO_ASSETS} K Tab*2 ^n word:castle Enter a word:tower Enter Enter a word:wall-run Enter Enter ^s Tab"));
    play(&mut t, "^n word:land Enter a word:castle Enter");
    assert!(t.world.ghost.as_ref().is_some_and(|g| g.what.assembly), "{}", t.note);
    // Click a spot, then click it again.
    let (vx, vy, vw, vh) = t.view;
    click(&mut t, vx + vw / 2 + 7, vy + vh / 2 + 3, MouseButton::Left);
    assert!(t.world.ghost.is_some(), "the first click only moves it");
    let (vx, vy, vw, vh) = t.view;
    click(&mut t, vx + vw / 2, vy + vh / 2, MouseButton::Left);
    assert!(t.world.ghost.is_none(), "{}", t.note);
    assert_eq!(t.world.atlas.features[0].kind, "asm:castle");
    // A right click lets one go.
    play(&mut t, "a word:hut Enter");
    let (vx, vy, ..) = t.view;
    click(&mut t, vx + 3, vy + 3, MouseButton::Right);
    assert!(t.world.ghost.is_none());
    assert_eq!(t.world.atlas.features.len(), 1);
    // Eyes, night and square cells draw.
    play(&mut t, "o t t v");
    assert!(t.world.wide && t.world.eyes);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn renaming_or_trashing_a_part_follows_what_names_it() {
    let (mut t, root) = shop("follow");
    play(&mut t, &format!("{TO_ASSETS} K Tab*2 ^n word:castle Enter a word:tower Enter Enter ^s Tab ^n word:isle Enter a word:tower Enter Enter ^s"));
    play(&mut t, "Tab*3"); // to Assets
    assert_eq!(t.mode, Mode::Assets);
    let tower = t.assets.rows.iter().position(|r| r.cat == assets::Cat::Part && r.name == "tower").unwrap();
    t.assets.sel = tower;
    play(&mut t, "r ^u word:keep Enter");
    assert!(read(&t, "assemblies/castle.tasm").contains("part keep "), "{}", t.note);
    assert!(read(&t, "worlds/isle.atlas").contains("bp:keep "), "{}", t.note);
    assert!(t.dir.join("trash/tower.tpart").exists());
    assert_eq!(t.board.asm.items[0].name, "keep");
    assert_eq!(t.world.atlas.features[0].kind, "bp:keep");
    assert!(t.assets.rows.iter().all(|r| r.bad.is_empty()), "{:?}", t.assets.rows.iter().filter(|r| !r.bad.is_empty()).collect::<Vec<_>>());
    // Trashing it says who will miss it.
    let keep = t.assets.rows.iter().position(|r| r.cat == assets::Cat::Part && r.name == "keep").unwrap();
    t.assets.sel = keep;
    let f = play(&mut t, "Del");
    assert!(t.warn.contains("assembly castle") && t.warn.contains("world isle"), "{}", t.warn);
    assert!(f.to_text().contains("assembly castle"), "{}", f.to_text());
    play(&mut t, "n");
    assert!(t.dir.join("parts/keep.tpart").exists());
    play(&mut t, "Del y");
    assert!(!t.dir.join("parts/keep.tpart").exists() && t.dir.join("trash/keep.tpart").exists());
    assert!(t.assets.rows.iter().any(|r| r.cat == assets::Cat::World && !r.bad.is_empty()));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn art_is_painted_resized_saved_and_loaded() {
    let (mut t, root) = shop("art");
    play(&mut t, &format!("{TO_ART} ^n word:sign_12_4 Enter Enter word:HI Enter"));
    assert_eq!((t.art.cells[0].ch, t.art.cells[1].ch), ('H', 'I'));
    play(&mut t, "g ^f word:heart Enter Enter Down Space");
    let at = |t: &Tokamak, x: i32, y: i32| t.art.cells[(y * t.art.w + x) as usize].ch;
    assert_eq!(at(&t, t.ax, t.ay), '♥', "{}", t.note);
    // Clearing gives the plain background whatever the brush paper is.
    play(&mut t, "v v v Del");
    assert_eq!(t.art.cells[(t.ay * t.art.w + t.ax) as usize], Cell::new(' ', PALETTE[1], PALETTE[0]));
    play(&mut t, "^z Z ^u word:8 Enter");
    assert_eq!((t.art.w, t.art.h), (8, 4), "{}", t.note);
    play(&mut t, "^s");
    let back = reopen(&root);
    assert_eq!((back.art.w, back.art.h, back.art.name.as_str()), (8, 4, "sign"));
    assert_eq!(at(&back, 0, 0), 'H');
    let _ = fs::remove_dir_all(root);
}

#[test]
fn an_atlas_from_the_atlas_editor_comes_in_as_a_copy() {
    let (mut t, root) = shop("import");
    let mut a = world::flat_world("mine", 3, 2);
    a.features.push(tachyon::atlas::Feature { x: 40, y: 40, z: GROUND, kind: "town".into(), label: "Home".into() });
    let original = a.to_text();
    fs::write(root.join("mine.atlas"), &original).unwrap();
    play(&mut t, &format!("{TO_WORLD} ^o word:mine Enter"));
    assert!(t.world.loaded && t.dirty[Mode::World.i()], "{}", t.note);
    play(&mut t, "^s");
    assert_eq!(read(&t, "worlds/mine.atlas"), original, "other features stay");
    assert_eq!(fs::read_to_string(root.join("mine.atlas")).unwrap(), original);
    // A file cut short is refused rather than half read.
    fs::write(root.join("bad.atlas"), &original[..original.len() / 2]).unwrap();
    play(&mut t, "^o word:bad Enter");
    assert!(t.note.contains("end"), "{}", t.note);
    assert_eq!(t.world.atlas.name, "mine");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn every_tab_and_dialog_draws_at_any_size() {
    let (mut t, root) = shop("sizes");
    play(&mut t, &format!("{TO_ASSETS} K Tab*2 ^n word:c Enter a word:tower Enter Enter Tab ^n word:w Enter a word:hut Enter"));
    let overlays = ["", "?", "? Down*40", "^o", "^p word:zz", "g ^f word:a", "i", "Z"];
    for (w, h) in [(20, 6), (40, 12), (80, 24), (110, 34), (250, 70)] {
        for tab in 0..NMODES {
            for o in overlays {
                let mut t2 = reopen(&root);
                while t2.mode != MODES[tab] {
                    play(&mut t2, "Tab");
                }
                if t2.mode == Mode::Assembly {
                    play(&mut t2, "a word:hut Enter");
                }
                if t2.mode == Mode::World {
                    play(&mut t2, "^n word:q Enter a word:hut Enter");
                }
                let mut f = t2.screen(w, h);
                t2.run_script(o, &mut f).unwrap();
                t2.screen(w, h);
            }
        }
    }
    let _ = fs::remove_dir_all(root);
}

/// Thousands of keys and clicks at random: nothing panics, and every file left behind still reads.
#[test]
fn random_input_never_panics_or_writes_a_file_that_will_not_read() {
    let keys: Vec<&str> = "Enter Esc Tab BackTab Space Bksp Del Up Down Left Right PgUp PgDn Home End F1 S-Right S-Down \
        a b c d e f g h i j k m n o p r s t u v w x y z A B C F G H I J K N R U V Z 0 1 2 3 4 5 6 + - = / ? [ ] { } | , . \
        ^a ^f ^n ^o ^p ^s ^u ^y ^z A-1 wheel:up wheel:down"
        .split_whitespace()
        .collect();
    let names = ["word:hut", "word:tower", "word:cottage", "word:x", "word:q_6_6_3", "word:castle", "word:house_4"];
    // `TOKAMAK_FUZZ=40` adds that many more seeds, for a longer soak.
    let more: u64 = std::env::var("TOKAMAK_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    for seed in (1..=4).chain(100..100 + more) {
        let (mut t, root) = shop(&format!("random{seed}"));
        play(&mut t, &format!("{TO_ASSETS} K ^n word:r_8_8_2 Enter b Right*7 Down*7 b"));
        let mut rng = Rng::new(seed);
        let mut f = t.screen(SIZE.0, SIZE.1);
        let mut log = Vec::new();
        for step in 0..2500 {
            let word = match rng.below(20) {
                0 => names[rng.below(names.len() as u32) as usize].to_string(),
                1 => format!("click:{},{}", rng.below(SIZE.0 as u32), rng.below(SIZE.1 as u32)),
                2 => format!("rclick:{},{}", rng.below(SIZE.0 as u32), rng.below(SIZE.1 as u32)),
                3 => "Enter".to_string(),
                4 => "Tab".to_string(),
                _ => keys[rng.below(keys.len() as u32) as usize].to_string(),
            };
            // Switching to a project of a random name is fine but not what this is for.
            if word == "^p" {
                continue;
            }
            log.push(word.clone());
            if let Err(e) = t.run_script(&word, &mut f) {
                panic!("{e}");
            }
            if step % 37 == 0 {
                t.tick();
            }
        }
        t.tick();
        check_files(&t.dir, &log);
        let _ = fs::remove_dir_all(root);
    }
}

/// Every saved file of a project parses (assemblies may name parts that were trashed).
fn check_files(dir: &Path, log: &[String]) {
    let tail = log.iter().rev().take(40).rev().cloned().collect::<Vec<_>>().join(" ");
    let each = |folder: &str, ext: &str, check: &dyn Fn(&str) -> Result<(), String>| {
        for name in list_files(&dir.join(folder), ext) {
            let path = dir.join(folder).join(format!("{name}.{ext}"));
            let text = fs::read_to_string(&path).unwrap();
            check(&text).unwrap_or_else(|e| panic!("{}: {e}\n{text}\nlast input: {tail}", path.display()));
        }
    };
    each("", "tlib", &|t| parse_library(t).map(drop));
    each("parts", "tpart", &|t| Part::from_text(t).map(drop));
    each("art", "tart", &|t| Art::from_text(t).map(drop));
    each("assemblies", "tasm", &|t| Assembly::from_text(t, &mut |_| Ok(Part::new("any", 1, 1, 1))).map(drop));
    each("worlds", "atlas", &|t| world::parse_world(t).map(drop));
}
