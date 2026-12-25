# Tachyon: handoff notes

Mickey's game-agnostic engine for Dwarf-Fortress-style games that are real terminal games: pure ASCII on screen, real per-cell physics underneath, fast above all. Started 2026-10-07. Dated session notes are in `docs/HISTORY.md`.

## Goal
- One engine, several games: **Broadside** (naval, its own repo at `../Broadside`, depending on this one by path; the Python original is in `../Broadside/legacy`), a **gothic** Morrowind-like RPG, a **desert** Mad-Max-like wanderer, maybe a **spy** game. The engine knows about none of them.
- DF-style: a 3D grid of 1 m cells, shown one z-level at a time. A cell is drawn as its most important thing.
- Real per-cell physics: liquid in 64ths, heat, gas, light, fire; walls hide what is behind them.

## Decisions
- **Rust, crossterm the only dependency.** Mickey knows Python and is learning Rust: explain idioms when they come up. Barebones, easy to build, Linux-friendly; WASM/phones later.
- **Terminal-native output.** Games draw into `frame::Frame` with any glyphs and 24-bit colours; `display::Display` decides what reaches the screen: `Charset::Ascii` (default) folds everything to 7-bit ASCII, `Scheme` picks colours (`palette`, the default: every colour snapped to the nearest of 16 inks in `draw/palette.rs`; `natural` = the game's own colours; `terminal` = the terminal's own 16 colours and background; `phosphor`, `amber`, `paper`). Ctrl+T / Ctrl+G cycle them in any game; `TACHYON_SCHEME` / `TACHYON_CHARSET` set them. Only `backend/` touches crossterm.
- Backgrounds carry meaning only (classic roguelike): `MapView` draws floors and walls as coloured glyphs on black; liquid, fire, gas, blood, items on furniture, highlights and overlays colour the background.
- `MapView.parallax` > 0 turns the slice into terminal parallax (still one glyph a cell; see `draw/view/parallax.rs`). Mickey picked square parallax at low depth on 2026-12-06; hex cells are parked. Name what a cell shows with `MapView::shown`, draw over the view with `project`; `craft::draw` follows it.
- The main loop draws only after input or a tick (plus a 100 ms idle refresh), so a paused game costs next to nothing.
- World storage is structure-of-arrays in 16x16x1 chunks; only awake chunks simulate (`world::Wake`), a slow sweep wakes sleepers.
- Materials (liquids and gases too) live in one registry; `Materials::standard()` is an optional starter set. Registering one clamps `conduct` to `MAX_CONDUCT` (0.12) so heat stays stable.
- One gas per cell: when two meet, the smaller is pushed up or into the emptiest open neighbour; what fits nowhere is counted (`World::gas_lost`, `SimStats::gas_lost`).

## Layout
Folders are layers; each uses only those above it. Every module is re-exported at the crate root (`tachyon::world`, `tachyon::craft`), so games never name the folders.
```
src/
  base/     color geom rng noise                 maths, wyrand RNG, value noise
  grid/     material tile world things clock     the cell world; items/furniture/creatures (slot map + spatial index)
            movement vessel scene                walking/stairs/swimming; rafts; Scene = everything ticked together
  sim/      fluid gas heat light flames          cellular automata over awake chunks (+ liquid pressure)
            weather projectile sound             gusting wind and rain; things in flight, explode(); what is heard
  life/     body needs mind ai path species skills task job chore  creatures: tissue-layer bodies, needs, routines, A*, task time, jobs (eating, drinking, sleeping)
  sea/      field craft ballistics sight         the sea as fields (tachyon::sea::Sea); ships posed on it; shot; long sight
                                                 (+ sight::Field and ground_bands for first-person views)
  make/     atlas blueprint worldgen lang        authored world map + structures (text formats); generated names
            library hydro                        Tokamak's file formats (.tlib .tpart .tart); rivers and erosion on the atlas
            assembly templates place             parts snapped together (.tasm), a generator's choice of them, and
                                                 building atlas placements (`bp:`/`asm:` features) into a world
  draw/     frame view/ ui display palette       cell buffer (+ to_html/to_text); map view; widgets; ASCII + colour schemes; 16 inks, 4 shades
  backend/  term input app                       diffed terminal writer; input events; Game trait + main loop
examples/          sandbox (test map), editor (atlas + 1 m builder), tokamak (the asset, part and world
                   editor; its tests run with `cargo test`), seaway (two brigs on a modelled sea)
web/pterm.ts       the web pseudo-terminal, same palette as draw/palette.rs (Grimoire keeps its own copy)
tests/             one file per system; display.rs checks that what the engine draws reaches the screen as ASCII
```

## Who works where (parallel Claude sessions)
- Broadside sessions: `../Broadside`, `src/sea/`, `src/draw/ui.rs`, `src/make/lang.rs`, the pressure pass in `src/sim/fluid.rs`, `examples/seaway`.
- "Tachyon engine setup": `life/`, `examples/sandbox`, README.
- Message the owner before editing their files; append rather than rewrite.

## Checks
- `cargo test --release -p tachyon` (engine), `cargo test --release` in `../Broadside` (the game).
- `cargo run --release --example sandbox -- --bench 600`: ~4.2 ms/tick on 160x100x12 (fluid ~1.9, heat ~2.1, life ~0.04), draw ~1.6 ms. With `--fire`, life is the largest part (ROADMAP 4.4). `SimStats` has `life_us` and `things_us`, filled by `Scene::tick`.
- Tokamak (`examples/tokamak`): `flows.rs` drives it by keys and clicks on temporary project folders, including a random-input test. Nothing may be lost quietly: overwriting asks and backs up, unsaved work is copied to `recovery/`, deletes go to `trash/`.
- Snapshots: `--snapshot out.html` writes HTML + `.txt`; the sandbox applies `Display::from_env()`, so `TACHYON_SCHEME=terminal` shows that scheme. `snaps/` is gitignored; `../.claude/lum.js` reads a snapshot's brightness.
- Windows Terminal is the target. Running examples lock their .exe; close them before rebuilding.

## Working with Mickey
- Specific, efficient code that is easy to copy and paste.
- Be selective about markdown and docs; they cost credits.
- Main PC: Windows, "Rosemary". Rust via rustup (`~/.cargo/bin` may need adding to PATH in a new shell).
