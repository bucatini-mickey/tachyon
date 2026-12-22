# Tachyon: material x process interactions

Audit of what the engine does (or should do) when a material meets a process. Engine rule: it knows nothing about any game, and elements behave like the real thing (fire not underwater, wind moves smoke, water quenches fire, stone shelters from blasts).

Status: **missing** = not in the engine; **impl-untested** = code exists, no test; **tested-pass** = a test exists and passes; **tested-fail** = a test exists and fails. Audited 2026-10-31 by reading `src/sim/*`, `src/grid/material.rs`, and running `cargo test --release` (all suites green, so no row is tested-fail today). Rows marked "should have" are proposals for later tasks, not requests.

Test files are in `tests/`. Sim files are in `src/sim/`.

## Liquids

| Interaction | Status | Lives in | Test / note |
|---|---|---|---|
| Liquid falls and levels out | tested-pass | fluid.rs `step` | physics.rs `liquid_falls_and_levels` |
| Liquid mass conserved | tested-pass | fluid.rs | physics.rs `liquid_mass_is_conserved` |
| Pressure: U-tube comes level, still lake costs nothing | tested-pass | fluid.rs `pressure` | pressure.rs (3 tests) |
| Viscosity (oil, lava slower than water) | tested-pass | material.rs `Liquid{viscosity}`, fluid.rs | interactions.rs `lava_spreads_more_slowly_than_water` |
| Water + lava: obsidian + steam | tested-pass | fluid.rs `react` | physics.rs `water_on_lava_makes_obsidian_and_steam` |
| Immiscible liquids (oil on water, layering by density) | missing | fluid.rs | liquids "simply do not mix"; no density, oil does not float |
| Thin film evaporation | tested-pass | fluid.rs trickle, `Material::evaporate` | interactions2.rs `a_thin_film_evaporates_when_warm_but_a_pool_does_not` |
| Flow field carries floating things | tested-pass | fluid.rs `record` | vessel.rs `current_carries_a_raft_downstream` |
| Raft floats, paddled raft conserves water | tested-pass | grid/vessel.rs | vessel.rs |
| Springs and drains (rivers, sea edge) | tested-pass | sim/mod.rs `Source` | interactions3.rs `a_spring_holds_its_cell_topped_up_and_a_drain_empties_it`; also worldbuild.rs river/sea, sea.rs |
| Liquid pours through a hole broken by a blast | tested-pass | fluid.rs + projectile.rs `explode` | interactions3.rs `water_pours_through_a_hole_a_blast_breaks_in_its_tank` (spilled thin films evaporate, so a little is lost); hull-leak tests are in vessel/sea layers |
| Liquid soaks into porous ground (soil, sand absorb) | missing | | water lies on soil forever |
| Liquid flows through doors, grates | missing | | |

## Gases

| Interaction | Status | Lives in | Test / note |
|---|---|---|---|
| Smoke rises, diffuses, decays (faster under open sky) | tested-pass | gas.rs `step` | interactions.rs `smoke_rises_decays_and_pools_under_a_ceiling`; interactions3.rs `gas_decays_faster_under_open_sky_than_under_a_roof` |
| Wind drifts gas under open sky | tested-pass | gas.rs | elements.rs `fog_drifts_downwind` |
| No wind indoors / under a roof | tested-pass | gas.rs, light.rs sky | elements.rs `no_rain_or_wind_under_a_roof` |
| Gas blocks sight above `opacity` | tested-pass (partly) | material.rs, sight | sight.rs `haze_fog_and_smoke_wash_her_out` (sea-scale only; per-cell opacity untested) |
| Gas conserved in diffusion | tested-pass | gas.rs | interactions.rs `gas_is_conserved_in_a_sealed_room` |
| Gas sealed by ceilings / pools under them | tested-pass | gas.rs | interactions.rs `smoke_rises_decays_and_pools_under_a_ceiling` |
| Steam from boiling water | tested-pass | heat.rs `phase` | physics.rs lava+water test checks steam |
| Steam condenses back to water on cold surfaces | missing | | no gas-to-liquid phase |
| Gas displaces / bubbles up through liquid | missing | gas.rs, fluid.rs | |
| Flammable gas (methane, fire damp) ignites and explodes | missing | | smoke is inert |
| Poison / suffocation by gas on creatures | missing | life/ | drowning is covered, gas is not |
| Fog forming from damp, cold air | missing | weather.rs | mist is a material, nothing makes it |

## Heat and phase change

| Interaction | Status | Lives in | Test / note |
|---|---|---|---|
| Conduction, symmetric, heat conserved | tested-pass | heat.rs `step` | physics.rs `heat_is_conserved` |
| Sleeping chunks do not leak heat | tested-pass | heat.rs, world wake | physics.rs `heat_does_not_leak_into_sleeping_chunks` |
| Hot air rises | tested-pass | heat.rs | interactions.rs `hot_air_rises_faster_than_it_sinks` |
| Sky drift to outdoor temp, deep-earth sink | tested-pass | heat.rs | interactions.rs `open_air_drifts_to_the_outdoor_temperature_but_a_roofed_room_does_not`; interactions3.rs `buried_rock_drifts_to_the_deep_earth_temperature` |
| Ice melts to water | tested-pass | heat.rs `phase` | interactions.rs `ice_melts_to_water_when_warm` |
| Water freezes to ice | tested-pass | heat.rs `phase` | interactions.rs `water_freezes_to_ice_when_cold` |
| Water boils to steam, boiling soaks up heat | tested-pass (indirect) | heat.rs `phase` | via lava test |
| Lava holds its own temperature, glows | tested-pass | material.rs `self_temp`, `glow` | interactions.rs `lava_holds_its_temperature_and_glows` |
| Lava melts / ignites what it touches | tested-pass | heat.rs conduction + `ignite`, `phase` | interactions.rs `lava_sets_adjacent_wood_alight`; interactions3.rs `lava_melts_an_ice_wall_it_touches` |
| Rock melts to lava at high temperature | tested-pass | heat.rs `phase` (`melt`) | interactions.rs `rock_with_a_melting_point_turns_to_lava` (custom material; no standard rock has `melt`) |
| Different conductors (metal vs wood vs air) | tested-pass | material.rs `conduct`, heat.rs `thermal` | interactions.rs `metal_conducts_heat_far_better_than_wood` |
| Frostbite / heat damage to creatures from ambient temperature | missing | life/ | burns exist (see Life) |
| Snow/ice from weather when cold | missing | weather.rs | |

## Fire

| Interaction | Status | Lives in | Test / note |
|---|---|---|---|
| Flammable wall burns, leaves ash, gives smoke | tested-pass | heat.rs `burn`, `burn_out` | physics.rs `wood_wall_burns_to_ash` |
| Fire spreads along wood | tested-pass | heat.rs `burn` | physics.rs `fire_spreads_along_a_wooden_wall` |
| Wind fans fire and pushes it downwind | tested-pass | heat.rs | elements.rs `wind_drives_a_fire_downwind` |
| Water in cell or beside it quenches fire, and it stays out | tested-pass | heat.rs `burn`, `quench` | elements.rs `water_puts_out_fire_and_it_stays_out` |
| Fire cannot start in a wet cell (>= 8/64) | tested-pass | heat.rs `burn` | interactions.rs `fire_cannot_start_in_a_wet_cell` |
| Rain quenches exposed fire, not sheltered | tested-pass | heat.rs `burn` | elements.rs `rain_puts_out_open_flames` (carried flames); interactions3.rs `rain_puts_out_a_burning_floor_in_the_open_but_not_under_a_roof` (burning cells) |
| Torch / lantern goes out underwater, hard to light wet | tested-pass | flames.rs | elements.rs `torch_goes_out_underwater_and_is_hard_to_light_wet` |
| Gale blows out exposed flames, not lanterns | tested-pass | flames.rs | elements.rs `gale_blows_out_torches_but_not_lanterns` |
| Wet things dry out, faster when warm | tested-pass | flames.rs | interactions.rs `wet_flames_dry_faster_when_warm` |
| Fire relights a dry flame | tested-pass | flames.rs | interactions.rs `fire_relights_a_dry_flame_but_not_a_soaked_one` |
| Burning floor over empty space leaves a hole | tested-pass | heat.rs `burn_out` | interactions.rs `burning_floor_over_empty_space_leaves_a_hole` |
| Fire needs air (smothers when sealed, draught feeds it) | missing | | "no oxygen model" by design; a candidate if wanted |
| Fire jumps to flammable things (items, furniture, creatures) | missing | flames.rs / things | fire only lives in tiles; things only carry their own flame |
| Burning creature sets cells alight / runs to water | missing | life/ | |
| Fire on a liquid surface (oil burns on water) | missing | | blocked by lack of immiscible liquids |
| Dry vs green fuel (moisture state on tiles) | missing | material.rs | `spread` is per material only |

## Light

| Interaction | Status | Lives in | Test / note |
|---|---|---|---|
| Sky exposure spreads, leaks through doorways | tested-pass | light.rs `compute_sky` | interactions.rs `sky_light_leaks_through_a_doorway_and_fades` |
| Walls stop light, transparent walls (glass, ice) pass it | tested-pass | light.rs, material.rs `transparent` | interactions.rs `glass_and_ice_roofs_pass_sky_light_but_stone_stops_it`, `dynamic_light_comes_from_flames_and_stops_at_walls` |
| Dynamic coloured light from torches, fire, lava | tested-pass | light.rs `LightMap`, `gather_sources` | interactions.rs `dynamic_light_comes_from_flames_and_stops_at_walls`, `lava_holds_its_temperature_and_glows` |
| FOV symmetric | tested-pass | grid sight | physics.rs `fov_is_symmetric` |
| Walls hide what is behind them | tested-pass (sea-scale) | sight | sight.rs `an_island_hides_what_is_behind_it` |
| Unlit or submerged flame gives no light | tested-pass | light.rs + flames.rs | interactions.rs `a_submerged_flame_goes_dark_and_gives_no_light`, dynamic light test (unlit) |
| Flicker | tested-pass | light.rs `flicker` | interactions2.rs `fire_light_flickers_in_steps_within_bounds` |
| Creatures need light to notice each other beyond arm's reach; the threshold is per species | tested-pass | light.rs `light_level`, ai.rs `notices`, species.rs `min_light` | darkness.rs `a_man_in_an_unlit_cellar_is_noticed_only_with_a_lamp_or_close_by`, `a_cat_notices_a_rat_that_a_man_does_not`, `a_hungry_cat_hunts_only_the_rat_it_can_make_out` |
| Lamps and fires light a spot for creature eyes, walls shade it | tested-pass | light.rs `light_level` (straight lines, same level; closed doors do not shade it) | darkness.rs `a_wall_keeps_lamplight_off`, `firelight_shows_what_is_near_it` |
| Water dims light with depth | missing | | |
| Smoke dims light | missing | | smoke blocks sight, not light |

## Weather

| Interaction | Status | Lives in | Test / note |
|---|---|---|---|
| Wind gusts and veers, deterministic | tested-pass | weather.rs | interactions2.rs `wind_gusts_and_veers_but_is_deterministic` |
| Rain adds water to floors and puddles | tested-pass | sim/mod.rs `rain` | interactions2.rs `rain_adds_water_to_open_floors` (puddle merging not tested) |
| No rain or wind under a roof | tested-pass | sim/mod.rs, open_sky | elements.rs `no_rain_or_wind_under_a_roof` |
| Rain washes blood | tested-pass | life | life.rs `bleeding_stains_the_floor_and_rain_washes_it` |
| Rain slants with wind | missing | sim/mod.rs `rain` | weather.rs doc says it slants; drops fall straight down |
| Wind pushes vessels | tested-pass | grid/vessel.rs, sea | sea.rs beam-wind test; vessel.rs has no wind case |
| Wind fans fire, drifts smoke, blows out flames | tested-pass | see Fire and Gases | |
| Rain soaks carried flames and puts out exposed ones | tested-pass | flames.rs | elements.rs |
| Snow, hail, lightning (lightning ignites trees, strikes high points) | missing | weather.rs | |
| Temperature from weather (cold rain, frost, seasons) | missing | weather.rs, heat.rs | outdoor temperature is one number |
| Rain fills puddles; rivers rise with runoff | missing | | no catchment |

## Life, growth and creatures

| Interaction | Status | Lives in | Test / note |
|---|---|---|---|
| Creatures drown, burn, fall | tested-pass | life/, movement.rs | life.rs `creatures_drown_burn_and_fall` |
| Swimming vs walking by liquid depth | tested-pass | movement.rs `SWIM_DEPTH` | interactions2.rs `swimming_starts_at_half_depth_and_costs_more_to_path_through` |
| Pathing avoids hazards (fire, deep water, lava) | tested-pass | life/path.rs `hazard` | interactions2.rs `paths_go_round_fire_and_scalding_air_and_fail_when_walled_in` (fire and heat; deep water is only costed, not avoided) |
| Wounds: bruise, bleed, sever, fatal | tested-pass | life/body.rs | life.rs |
| Blood stains floor | tested-pass | life | life.rs |
| Hunger and thirst: find food and water | tested-pass | life/needs.rs | life.rs |
| Hunters kill prey and eat | tested-pass | life/ai.rs | life.rs |
| Plants grow (grass spreads, saplings, crops) | missing | | grass and trees are placed by worldgen only |
| Plants burn and regrow; ash fertilises | missing | | |
| Plants need water and light | missing | | |
| Wood rots when wet; metal rusts | missing | | |
| Corpses decay, attract scavengers, rot into soil | missing | | |
| Footprints in mud or snow | missing | | |
| Items float or sink; wet items; fire damage to items | missing | things.rs | only flames carry a wet state |
| Heat/cold stress on creatures | missing | life/ | |

## Projectiles and explosions

| Interaction | Status | Lives in | Test / note |
|---|---|---|---|
| Stone shelters wood from a blast | tested-pass | projectile.rs `shielding`, `explode` | elements.rs `stone_shelters_wood_from_a_blast` |
| Firebolt bursts at a wall, fizzles in water | tested-pass | projectile.rs `step` | elements.rs `firebolt_bursts_at_a_wall_and_fizzles_in_water` |
| Shell bursts on impact | tested-pass | projectile.rs | ballistics.rs `a_shell_bursts_on_impact` |
| Heavy ball penetrates oak, light one lodges | tested-pass | sea/ballistics.rs | ballistics.rs |
| Enough shot breaks a wall | tested-pass | projectile.rs / ballistics | ballistics.rs `enough_shot_breaks_a_wall` |
| Shot strikes people in its path | tested-pass | projectile.rs `pass` | ballistics.rs |
| Ball skips on water; plunging ball is spent in metres | tested-pass | sea/ballistics.rs | ballistics.rs |
| Blast sets flammables alight, makes smoke | tested-pass | projectile.rs `explode` | interactions.rs `a_blast_sets_nearby_wood_alight`; interactions3.rs `a_blast_leaves_smoke_at_its_centre` |
| Blast on water: spout, wave, no fire | missing | projectile.rs | |
| Blast in a sealed room: pressure, gas pushed out | missing | | |
| Wind deflects arrows and bolts | missing | projectile.rs | gale does not move shots |
| Fire arrow lights thatch; rain douses it in flight | missing | | |
| Projectile through glass breaks it | tested-pass | material.rs `strength`, `transparent` | interactions2.rs `a_blast_breaks_glass_that_granite_survives` (a blast; a bolt in flight is untested) |

## Sound

| Interaction | Status | Lives in | Test / note |
|---|---|---|---|
| Walls soak up sound by material (wood 22 dB, stone 50, capped at 60 per line) | tested-pass | sound.rs `wall_loss`, material.rs `sound_loss` | sound.rs `a_shout_is_heard_through_one_wooden_wall_but_not_four_stone_ones` |
| A closed door takes 18 dB off, an open one nothing | tested-pass | sound.rs `wall_loss`, things.rs `sound_loss` | sound.rs `closing_a_door_between_two_rooms_drops_the_level_by_at_least_15_db` |
| Rain and wind lift the noise floor outdoors, muffled indoors | tested-pass | sound.rs `Noise` | sound.rs `rain_drowns_a_whisper_outdoors_but_not_indoors`, `a_full_storm_outdoors_reads_about_60_db`; interactions3.rs `wind_lifts_the_noise_floor_in_the_open_and_less_indoors` |
| Burning cells lift the floor; a new fire makes a sound | tested-pass | sound.rs `Noise`, scene.rs `tick` | sound.rs `a_fire_starting_is_heard_and_burning_lifts_the_floor` |
| Flowing water (`flow_x/flow_y`) lifts the floor | tested-pass | sound.rs `Noise` | interactions3.rs `flowing_water_lifts_the_noise_floor_and_still_water_does_not` (flow set by hand; a real weir not run) |
| A blast makes a sound of `100 + 20 log10(power)` dB | tested-pass | scene.rs `tick`, sound.rs `blast_db` | interactions3.rs `a_shell_bursting_makes_a_blast_sound_of_100_plus_20_log_power` |
| Sound goes round corners through open doors | tested-pass | sound.rs `Router` | sound.rs `a_scream_in_a_stone_room_is_heard_down_the_corridor_from_the_open_door` |
| Floors between levels soak up sound (35 wood, 45 stone) | tested-pass (straight line) | sound.rs `slab_loss` | sound.rs `a_floor_slab_muffles_footsteps_overhead`; the corner search stays on one level |
| Footsteps by mass and floor (sand quiet, wood loud), only near a listener | tested-pass | scene.rs `footsteps`, sound.rs `footstep_db`, material.rs `footfall` | sound.rs `a_footstep_wakes_a_sleeping_dog_but_not_a_sleeping_person` |
| A sleeper wakes above its species' hearing + 12 dB (dog -20, human -10); its own faction's footsteps don't wake it | tested-pass | ai.rs `react`, species.rs `hearing` | same test |
| A scream or blast turns AI toward it; it walks up to 4 cells to look unless fleeing or fighting | tested-pass | ai.rs `react`, `Goal::Look` | sound.rs `villagers_walk_toward_a_scream` |
| Blows, screams at bad wounds (severity 0.4+), falls, deaths, walls giving way, doors opening make sounds | impl-untested | life/mod.rs `sounds`, scene.rs `gather_sounds` | seen in `sandbox --watch` |
| Sound through water | missing | | out of scope for now |

## World generation

| Interaction | Status | Lives in | Test / note |
|---|---|---|---|
| Deterministic from atlas and seed | tested-pass | make/worldgen.rs | worldbuild.rs `generation_is_deterministic_and_regions_line_up` |
| Sea below sea level, held by springs and drains | tested-pass | worldgen.rs | worldbuild.rs `generated_island_has_sea_land_river_and_features` |
| Rivers flow downhill from a spring | tested-pass | worldgen.rs | same test |
| Biome surface (grass, sand, snow); steep slopes bare rock | tested-pass | worldgen.rs | interactions2.rs `each_biome_gets_its_own_surface_and_steep_ground_shows_rock` |
| Trees and marsh puddles per biome | tested-pass | worldgen.rs | interactions2.rs `forest_gets_trees_and_marsh_gets_shallow_puddles_and_nothing_else_does` |
| Ramps join every step | tested-pass | worldgen.rs | interactions2.rs `ramps_join_every_one_level_step_on_dry_land` |
| Blueprints stamp structures | tested-pass | make/blueprint.rs | worldbuild.rs `blueprint_round_trip_and_stamp` |
| Generated terrain is stable under physics (no spurious flooding, collapse, fire) | tested-pass | worldgen.rs | settle.rs: sample island and a whole eroded island, 600 ticks, under 1% of the liquid outside channels, lakes and sea |
| A piece (window) of an eroded atlas is stable under physics | tested-fail | worldgen.rs `carve_channels` | settle.rs `a_piece_of_the_eroded_island_is_stable_too` (ignored): 1.45% escapes where a low dead-end channel lies against a higher lake |
| Eroded atlas: river width, depth, lakes, springs and drains come from discharge | impl-untested | worldgen.rs, hydro.rs `flow` | only the settle test exercises it; an atlas without relief is unchanged (worldbuild.rs golden fingerprints) |
| Caves, ore veins, aquifers, lava layer | missing | worldgen.rs | |
| Temperature by altitude and biome | missing | worldgen.rs, heat.rs | |
| Soil moisture / water table | missing | | |

## Notes for later tasks

- One row is tested-fail (a piece of an eroded atlas, tach-022, 27 Nov). tach-002 added tests/interactions.rs on 31 Oct, tests/interactions2.rs on 15 Nov and tests/interactions3.rs on 22 Nov, 40 tests in all. Biggest untested clusters: light (all of it), gas decay and rise, phase changes other than water-lava, weather generators, worldgen detail.
- Cheapest high-value tests to write first: ice melt and water freeze, gas conservation, smoke rises and is sealed by a ceiling, blast ignites wood, burning floor under rain, sky light through a doorway.
- Still impl-untested: blows, screams at bad wounds, falls, deaths, walls giving way and doors opening making sounds (needs a creature scene). Partly tested, next to cover: per-cell gas opacity, puddle merging in rain, a bolt (not a blast) through glass, wind pushing vessels in vessel.rs, deep water avoided (not just costed) in pathing.
- Biggest missing behaviours: immiscible liquids (oil), flammable gas, plant growth, condensation, lightning, porous ground.
