# NEAT Xianxia v2 Continuation Plan (M7–M12)

Continuation of [V2_ARCHITECTURE_PLAN.md](V2_ARCHITECTURE_PLAN.md) (M0–M6, all implemented). Covers the feature areas agreed with the player: one-click build reload inside the running viewer (developer loop), drag-directed movement, deep inspection, visible building squares with a legend explaining every color and shape, difficult terrain (water, hills, mountains, forests) with obvious speed effects and agent awareness of the ground they travel, roads (organic first, constructed second), full water gameplay, and a new largest map tier with water-separated continents built on research-grade causal worldgen (plate margins, real downhill rivers, erosion, climate-coherent biomes — see [WORLDGEN_RESEARCH.md](WORLDGEN_RESEARCH.md)).

Status note: the “Current state evidence” table is a planning-time baseline, not a current inventory. M7–M10 have since been implemented; their sections retain the original designs and acceptance criteria for context. M11–M12 remain roadmap proposals. See the [root README](../README.md) and [testing guide](../testing/README.md) for current entry points and commands.

## Agreed scope decisions

| Question | Decision |
|---|---|
| "Drag on move" | Drag a path on the map that the selected/watched agent is nudged to follow — a player interaction feature, not camera panning. |
| "Double map size" | A new largest tier beyond x100: double x100 linear dimensions to 61440×38400 (x400 by area), generated as water-separated continents. |
| Roads model | Both, phased: organic traffic-emergent footpaths first (building on the existing `road_cells` census and the path-network-lab research), then constructed town-to-town roads as a second phase. |
| Water scope | Full water gameplay: routing around water, swimming/drowning risk, working ferries and ships, fishing boats, sea trade lanes. |
| Difficult terrain | Water, hills, mountains and forests must genuinely affect travel speed — and the effect must be **obvious** to the player: readable map rendering, a catalog-driven terrain legend, cursor hover readouts and visibly slower movement. |
| Build reload | One-click reload of the new build from inside the running Godot viewer. Explicitly scoped: **no need to preserve world state across the reload** — a fresh world is acceptable, which removes all checkpoint-handoff complexity. |
| Worldgen architecture | Adopt the research-backed hybrid: **bake once at world creation** (plate-informed analytic base → priority-flood → flux → stream-power erosion → extract real rivers) **and store as a new `terrain` XXV2 chunk**; `sample()` becomes bilinear interpolation + analytic detail noise. Fallback if baking proves too invasive: analytic-only upgrade behind the next `generator_version`. Implement with HAPIV parallel execution, including a parallel-prototype comparison of the two paths. |

## Planning-time state evidence

| Feature | What exists today | Gap |
|---|---|---|
| Movement | Straight-line steering in `phase_movement_and_actions` (`sim-core/src/lib.rs`); blocked steps report `urban.report_water_block` but the agent does not reroute. | No pathfinding, no detour, no terrain cost. |
| Terrain speed | `speed_mult` is defined per terrain in `world/catalog.json` (water 0.0, river 0.6, rock 0.65, marsh 0.72, forest 0.88, fertile/grass 1.0) and parsed in `sim-catalog/src/lib.rs`. | **Never consumed** — movement is flat `28.0 * DT * scale` for all terrain. Catalog truth and simulation behavior diverge. |
| Elevation & slope | Elevation is sampled everywhere and used for terrain classification (rock above 0.78) and viewer shading. No hills band exists — elevation jumps from fertile/grass straight to mountain rock. | Elevation and slope have **zero effect** on movement; a cliff and a plain walk identically. |
| Agent terrain awareness | `SensorId(u16)` semantic sensors 0–28 of 128 slots (`neat-core`); adding sensors never renumbers hidden/output nodes — zero genome migration by design. `decide.rs` already samples terrain at each agent's position every decision tick (for `QI_PRESSURE`). | **No terrain sensor exists** — genomes cannot perceive ground, water or slope at all, so no amount of evolution can produce terrain-aware behavior today. |
| Terrain readability | Viewer terrain raster uses catalog colors with slight elevation shading (`map_renderer.gd`); water/rock/marsh/forest are distinguishable by color alone. | No legend, no hover readout, nothing tells the player what is slow or impassable; river and deep water colors are close; marsh vs forest greens are close. |
| Water | Deep water (`TerrainId(0)`) is unwalkable; shallow river terrain exists; repeated water-block reports unlock port planning (`urban.rs`). | Water is a wall, not a gameplay space. |
| Ports & ships | `BuildingKind::Port` construction creates a `Ship` record (`urban.rs`). | Ships never move, ferry, or carry cargo — data-only stubs. |
| Roads | `road_cells` daytime traffic census graduates cells at 40 visits (`urban.rs`); count is exposed in debug output. Path-network-lab (`labs/path-network-lab/`) holds min-cover and slime-mold trail research with an integration note. | Census is never consumed: no speed effect, no wire export, no rendering. |
| Inspection | `inspect_agent` RPC returns vitals, cargo, genome stats, two-stage family scores and `last_decision`; sim tracks happiness, traits (guild), aspiration/education, qi, country membership. | Inspector panel shows only a fraction of what the sim tracks; no relationships/history depth. |
| Player nudges | `qi.nudge_agent_to_vein` (M5) is the only player influence channel, exposed via `--dev` panel. | No movement nudge channel exists in the wire protocol. |
| Viewer input | Wheel zoom, middle/right-drag pan, left-click pick (`map_renderer.gd`). | No drag-path input, no path preview rendering. |
| Buildings | Six kinds exist in sim with positions and districts (`urban.rs`: Home, Shop, Workshop, Bank, Port, GuildHall); markets report only homes/shops/workshops *counts* in frame meta. | Individual buildings are **not on the wire** (`sim-wire` meta carries only markets + patches) and nothing renders them — towns are invisible except as a single market glyph. |
| Legend | Nothing. Agents are action-colored circles, wildlife are species-shaped circle/diamond/triangle fallbacks (#100), markets are glyphs, patches are glyphs — all catalog-driven but explained nowhere. | Players cannot decode what any color or shape means without reading the source. |
| Map generation | `generator_version: 2` radial single landmass with homeland ring, edge-drop water rim, river ribbons (`map.rs`). Sizes: classic 3072×1920 through x100 30720×19200. | One continent per map; no ocean separation; no x400 tier. Per [WORLDGEN_RESEARCH.md](WORLDGEN_RESEARCH.md): pure-fbm generation has **no causal feature relationships** — noise-ribbon rivers have no downhill direction, confluence hierarchy or sea mouth; mountains don't shape climate; roughness is statistically uniform everywhere. |
| Worldgen research | Full survey completed in [WORLDGEN_RESEARCH.md](WORLDGEN_RESEARCH.md) (13-item bibliography): bake-and-simulate vs analytic vs hybrid pipelines, priority-flood rivers, stream-power erosion, orographic climate, plate-margin mountains. Key find: `XXV2` forward-compatible chunks make a **bake-and-store architecture** viable without breaking saves; sizing math shows even x100 bakes to ~5–15 MB zstd. | Not yet represented in any milestone — integrated below in M11. |
| Scale infrastructure | M6 tiered chunk scheduler: full-tick for active/observed chunks, stride-8 conserved macro-ticks for wilderness (`scheduler.rs`). | Currently enabled only for x25/x100. |
| Build/reload loop | `play` copies the backend binary into the run dir before launching (so `cargo build` never fights a running executable — rebuild-while-playing already works). The python launcher owns the server subprocess and blocks on the Godot process; the viewer connects once to `XIANXIA_PORT` at startup. | No reconnect logic in `sim_client` (a dropped backend is a dead session), no way to swap the running server for a newer build, no in-viewer reload trigger — every Rust or GDScript iteration is a manual full relaunch. GDScript itself cannot hot-reload inside a running Godot process at all. |

## Cross-cutting constraints (apply to every milestone)

- **Determinism**: parallel Rayon evaluation over an immutable view, deterministic ordered application. Pathfinding must be deterministic: stable tie-breaking, no hashmap iteration order, no floating-point accumulation order dependence across parallel lanes.
- **Conservation**: any new resource flow (ferry fares, road tolls, fish catches, construction materials) goes through the integer-accounted `Ledger` with reservations, verified by `audit_goods`/`audit_coins`.
- **Contracts**: wire and save changes follow the additive-first boundary process — land the additive example plus compatibility check, update producer and consumer, retire old shapes only at an explicit boundary (see `contracts/README.md` and `docs/INFRASTRUCTURE_PLAN.md`). New persistent state goes in new optional `XXV2` chunks (`navigation.v1`, `roads.v1`, `ships.v1`) so existing saves keep loading.
- **Catalog truth**: terrain `speed_mult` and any new terrain types live once in `world/catalog.json` and ship in the handshake — no hand-mirrored constants in Rust or GDScript (#99/#100 pattern).
- **Scale**: x400 makes the map 400× the classic area. Anything O(agents × cells) or O(map area) per tick is disqualified at design time; use the chunk scheduler and incremental/spatial structures.
- **Verification evidence**: every milestone exits with the runner-owned evidence under `.work/`: suite, seed, command, observed result. Interactive claims need a graphics-machine capture.

## Milestones

### M6.5 — Developer loop: one-click build reload from the viewer

*Numbered between M6 and M7 because it is developer tooling, not gameplay: it exists to accelerate every milestone below and should land before the feature waves start. The player has explicitly scoped it: reloading does **not** need to preserve world state — a fresh world after reload is acceptable, which eliminates all checkpoint-handoff and save-compatibility complexity.*

**Player-visible outcome**: while a game is running, click **Reload build** in the viewer toolbar. Within seconds the toolbar shows the new commit: the sim backend was rebuilt from the current checkout, the old server replaced by the fresh binary, and the viewer reconnected on its own — same map scenario, fresh tick 0. No terminal, no manual relaunch, no lost window state (camera, zoom, selection UI survive; the world itself restarts fresh). During GDScript iteration a **Reload viewer** variant restarts the Godot process itself with the same effect.

**Design**:
- The `play` launcher becomes a lightweight *supervisor* instead of blocking on the Godot process: it owns the server lifecycle across reload generations and a small control channel in the run directory. The viewer learns the channel path from a new `XIANXIA_RUN_DIR` env var passed at launch.
- Reload flow (backend): viewer toolbar button writes `reload-request` into the run dir → supervisor notices (poll interval ~1s is fine, this is a dev tool) → `cargo build --release` (already fast no-op when unchanged) → copy binary under a **generationed name** (`sim-runner.gen<N>.exe` — required on Windows because the running executable is locked; the existing copy-into-run-dir pattern is what makes rebuild-while-playing possible at all) → spawn the new server on a fresh port with a fresh checkpoint path → await `ready.json` → write `current.json {port, generation, commit}` → viewer polls `current.json` every second or two, sees the generation change, reconnects → supervisor terminates the old server only after the new one is ready, so a failed rebuild or failed boot never kills the running game.
- Build/boot failure is first-class UX: supervisor writes `reload-error` with the tail of the build log; the viewer surfaces it in the status line and the old world keeps running. Fix the code, click again.
- Viewer reconnect in `sim_client`: teardown the dead TCP peer, connect to the new port, replay the existing `_on_connected` handshake (catalog arrives fresh on connect anyway; re-request map_layers, re-issue watch/inspect for the retained selection id). The store resets world/frame state; camera position, zoom and the selected agent id are UI-local and survive.
- GDScript truth: Godot cannot hot-reload scripts inside a running process — no design escapes this. The honest answer is the **Reload viewer** variant: supervisor restarts the Godot process itself after rebuild, same generationed-server flow. Nearly the same click cost for the dev, fully automatic.
- Non-goals: no world-state handoff (per the player's scoping), no checkpoint migration, no multi-client fan-out. The persistent-profile player semantics (`Save`/`Load`, resume) are untouched; reload simply starts the scenario fresh — note that seeded scenarios mean the *same initial world*, so iteration on generation/migration behavior still compares like with like.

**Work items**:
- tools/dev.py: supervisor restructure of `play` (server generations, control channel files, rebuild trigger, ordered restart, error surfacing); pass `XIANXIA_RUN_DIR`; keep `server()` context semantics for all the test harness users unchanged — the supervisor is play-only.
- viewer: toolbar **Reload build** button (+ dev-only **Reload viewer**), `current.json` watcher, reconnect logic in `sim_client`/`main.gd`, reload-error display, state reset on catalog re-receipt.
- sim-runner: unchanged — fresh launch per generation is exactly today's startup path.

**Verification**: scripted end-to-end fixture: launch play-style supervisor headlessly, trigger reload, assert old-server termination happens only after new `ready.json`, viewer-visible `current.json` generation increments, reconnect handshake completes (extend the connection suite with a two-generation variant); failure-path fixture: poison the build, assert the old server survives and `reload-error` appears; interactive evidence: one capture showing the commit hash in the window title changing across a reload with the camera unmoved.

**Exit**: one click in a running game rebuilds, swaps and reconnects against a modified checkout in under ~30s when Rust changed and ~5s when nothing changed; failed builds never lose the running world; `test all` unaffected.

### M7 — Observatory interaction: drag-directed movement, deep inspection, buildings & legend

**Player-visible outcome**: click an agent to select it, then drag a path on the map; a visible path preview follows the cursor, and on release the agent visibly reorients and walks the dragged route. The inspector shows who they are in depth — not just vitals, but traits, aspiration, education, guild, country, happiness and their recent decision trace. Towns finally look like towns: individual buildings appear as squares around their market — homes, shops, workshops, banks, ports, guild halls distinguishable at a glance — and a legend panel explains every color and shape on the map, so the player never has to guess what anything means.

**Interaction design** (resolves the autonomy conflict): agents remain NEAT-autonomous. The dragged path is a *bounded override*: a `player_directive` with a per-agent cooldown and expiry (proposed: up to 30 in-game minutes or path completion, whichever first), implemented like the M5 qi nudge as a strong scored candidate inside the two-stage decision engine rather than a hardcoded action hijack. While active it outranks non-critical families; critical needs (starvation, collapse) still interrupt. This preserves the observatory-and-nudge identity of the game and stays honest to the NEAT premise. Input split: left-click selects, left-drag with a live selection draws a directive, middle/right-drag pans (unchanged), drag with no selection pans (matches v1 muscle memory).

**Work items**:
- sim-core: `player_directive` per-agent optional state (path polyline, expiry tick); decision-engine candidate injected in `decide.rs`; deterministic path-following in movement; saved in `agents.v1` chunk revision (additive field — check save-compat path with `review-save-migration`).
- sim-wire/sim-runner: new Lane 3 RPC `direct_agent {id, path:[[x,y]...]}` with validation (length cap, walkable snap); expose directive state in `inspect_agent`. Additive `buildings` array in frame meta (id, kind, x, y, market — small and slow-changing; measure payload before deciding whether it ships per-frame or on-demand/delta).
- catalog: new `building_kinds` section (key, name, color, size, optional glyph) so building appearance is data-driven once, shipped in the handshake — same #99/#100 single-source pattern as terrains and species; sim-catalog parses it, viewer legend and renderer both consume it.
- viewer: drag capture with 5px click/drag threshold in `map_renderer.gd`, path preview draw, directive send on release; inspector panel rework with catalog-driven sections for traits/aspiration/education/guild/country/happiness. Render buildings as zoom-scaled squares colored by catalog kind, anchored on their market footprints; building picking optional stretch (v1 roads/buildings were clickable).
- viewer legend panel: one collapsible panel generated entirely from catalog + store data — action colors (what each agent dot color means), species shapes and colors (circle/diamond/triangle fallbacks), building squares, market glyphs, resource patch glyphs. Structured in sections so M8 can append its terrain speed entries without new panel infrastructure.
- contracts: document the additive RPC and meta fields; viewer tolerates their absence on older backends.

**Verification**: `verify-viewer-fixture` for input fidelity (drag threshold, click still selects, pan unaffected) plus legend and building-layer headless rendering — fixture asserts every legend entry traces to catalog data (no literals); sim test: directed agent reaches the path end within tolerance unless interrupted, directive expiry restores autonomous behavior, replay digest stable; connection suite exercises the new RPC; protocol suite validates the additive meta shape.

**Exit**: drag-direct an agent in a live game across 500+ world units; inspector renders all catalog-driven sections headlessly without script errors; buildings visible as kind-colored squares in a mature-town fixture with correct positions relative to their market; legend panel renders every color/shape section from catalog data headlessly.

### M8 — Difficult terrain, obvious travel speed & deterministic water routing

**Player-visible outcome**: people visibly slow down slogging through marsh, forest and river crossings, labor uphill and over rocky ground, and hurry on open grassland — and the player can *tell why at a glance*: the map reads clearly (water is unmistakably water, mountains look hard, forest looks dense), a terrain legend names each terrain with its speed cost, and hovering the map or a walking person shows the terrain and the live speed multiplier. People are *aware* of the ground they travel: their brains sense the terrain beneath and ahead of them, and over generations they visibly learn to prefer dry, flat, fast routes on their own — the inspector's decision trace shows terrain sensors feeding their choices. On top of that, agents no longer grind shorelines: an agent whose straight line crosses water walks around the obstacle along the shore.

**Work items**:

*Consume and extend terrain speed truth:*
- Consume catalog `speed_mult` in movement (water 0.0, river 0.6, rock 0.65, marsh 0.72, forest 0.88, fertile/grass 1.0 already exist as dead data; measurable behavior change — treat as its own commit with a migration note since it alters replay digests).
- Add a **hills** terrain band to generation and catalog: mid-elevation slopes (proposed elevation 0.62–0.78, below mountain rock) with intermediate cost, so difficult terrain is a gradient grass/forest → hills → mountain rather than a cliff-edge binary. Because this changes terrain classification it changes world generation — decide explicitly whether it folds into `generator_version: 2` with a replay-breaking migration note, or seeds `generator_version: 3` early (M11 will version the generator anyway; aligning avoids two migration waves). Forward note: the research pipeline in M11 generates hills and scree slopes *causally* (thermal erosion/talus relaxation) rather than as a classification band — the M8 band is the cheap interim for gen-v2 worlds, not a competing mechanism; when M11 lands, hill cost derives from slope regardless of band.
- Slope-aware cost: derive slope from the deterministic elevation field (finite differences of `WorldMap::sample`, pure function of position) and apply a catalog-parameterized uphill penalty / modest downhill bonus, capped; multiplicative with terrain `speed_mult`. Cliffs (slope above threshold) become effectively impassable for walking, matching player intuition and giving mountains real mass.
- Forest density: forest speed cost may scale with the moisture/elevation-derived canopy density already implicit in generation — only if it can stay a pure deterministic function of position; otherwise keep uniform per-terrain cost. Decide at brief time, document the choice.

*Agent terrain awareness (NEAT sensors):*
- New semantic `SensorId`s in the free slots (29+): proposed set `TERRAIN_COST_HERE` (effective speed multiplier underfoot, terrain × slope), `TERRAIN_COST_AHEAD` (sampled a short fixed distance along current heading), `TERRAIN_COST_TOWARD_TARGET` (sampled along the bearing to the current action target), `WATER_AHEAD` (deep water within the probe distance, binary/graded), `SLOPE_AHEAD` (steepness of the ground ahead, cliff warning). Exact set and probe distances fixed at brief time; all values normalized to 0.0–1.0 like existing sensors.
- Sampling is cheap and already half-built: `decide.rs` samples the map at the agent's position every decision tick for `QI_PRESSURE`; the ahead-probes add a fixed small number of `WorldMap::sample` calls per agent per decision tick inside the existing parallel immutable-read phase — measure the cost in bench before committing to probe counts.
- Zero genome migration by design: existing genomes have no connections from the new sensor IDs and behave bit-identically; mutations wire the new inputs in over generations. This is exactly the extension case `SensorId(u16)` was built for (same pattern as guild/country/qi sensors in M4/M5) — state this in the save-compat notes rather than writing any migration.
- Decision integration: sensors feed stage-1 family scoring as usual; also expose terrain cost as a documented input to the stage-2 target picker tie-breaking so a nearer-but-cheaper target can genuinely win — keep tie-break ordering deterministic.
- Inspector: surface the live terrain sensor values in the decision-trace section, so awareness is visible and debuggable rather than implicit — a player can watch `WATER_AHEAD` fire as someone approaches a shore.
- Honest expectations: sensors make terrain-aware behavior *evolvable*, not guaranteed. The hard routing below remains the correctness floor (nobody walks into deep water regardless of genome quality); learned preference is the evolutionary layer on top. Evidence of learning is validated in M8's soak, not assumed.

*Make it obvious (viewer + wire):*
- Terrain section appended to the M7 legend panel, generated entirely from the catalog handshake: color swatch, name, speed multiplier as plain language ("impassable", "very slow 60%", "slow 72%", "open 100%"). No hand-written literals (#87/#99 pattern); M7 builds the panel infrastructure, M8 only contributes entries.
- Hover readout: terrain name, elevation band and effective speed multiplier at the cursor, plus slope indicator ("steep — impassable"); cheap since `map_layers` already ships terrain/elevation rasters.
- Inspector shows the selected person's current terrain and live effective speed, so a player can watch someone slow down entering a marsh and understand why.
- Rendering clarity pass: strengthen water/river contrast (deep vs shallow), give hills/mountains readable shading bands, differentiate marsh from forest greens; verify against the committed Xianxia textures with procedural fallbacks (#100 pattern). Include a static visual fixture capture in evidence.
- Wire impact check: legend/hover need nothing new — terrain raster + catalog already ship in Lane 1. Inspector additions extend `inspect_agent` additively.

*Routing (unchanged core):*
- Navigation grid: derive a deterministic coarse walkability/cost grid (chunk-aligned, e.g. 32-unit cells) from terrain + slope at world init; deterministic multi-source hazard marking for deep water and cliff faces.
- Hierarchical pathing: straight-line when clear (cheap raycast on the nav grid); otherwise deterministic A* over the coarse grid with stable tie-breaking (ordered costs, index-ordered open list), then straight-line refinement within walkable cells. Cost-aware: prefer fast terrain when detour cost is small — the first place terrain cost becomes *strategic*, before roads exist. No agent ever enters deep water unintentionally.
- Cache per (chunk-pair) or per origin-chunk paths where profiling justifies it; all caches must be deterministic pure functions of map + seed, never iteration-order dependent.
- `water_block` reporting keeps working, now fed by genuine unreachable-target detection rather than shoreline grinding.

**Verification**: synthetic worlds with a moved hill / water barrier (existing `shifted-hill.json` pattern); terrain speed fixture: cross terrain boundaries and assert per-terrain transit times rank exactly as catalog multipliers rank; slope fixture: uphill slower than downhill on the same hill; sensor correctness fixture: an agent standing in marsh reads `TERRAIN_COST_HERE` matching the catalog value, facing open water fires `WATER_AHEAD`, facing a cliff reads high `SLOPE_AHEAD` — each asserted headlessly with exact positions; mutation integration test: genomes can wire the new sensors and compiled inference still matches the reference evaluator; migration proof: a pre-M8 save replays bit-identically with the sensors present-but-unwired; contested case: target fully enclosed by water or cliffs → agent idles/fails the action cleanly instead of grinding; determinism: two runs same digest; `verify-replay` after save/load mid-path; `verify-viewer-fixture` for legend/hover rendering headlessly plus interactive capture for the readability claims; bench: routing + probe sampling cost at 4096 agents stays inside the 100 ms tick budget.

**Exit**: catalog `speed_mult` honored in sim per terrain with ranking evidence; hills terrain present and priced; slope measurably affects transit time; terrain sensors live with fixture-verified values and inspector visibility; zero water-block reports caused by grindable shorelines in a 5-seed x4 soak; agents demonstrably detour a barrier lake in a fixture; legend and hover readouts render from catalog data in the headless viewer fixture. Stretch evidence, reported honestly either way in the milestone closeout: compare early-generation vs late-generation route terrain costs in a multi-seed soak for a measurable learned preference.

### M9 — Organic footpaths & traffic trails (roads phase 1)

**Player-visible outcome**: heavily walked routes visibly darken into trails on the map, and people walking them move faster — the town's real desire lines emerge on screen.

**Work items**:
- Promote `road_cells` census into a persistent trail field (per coarse cell intensity with decay — the slime-mold deposit/decay model validated in `labs/trail-lab` and `labs/path-network-lab`).
- Apply trail speed bonus in movement (stacking multiplicatively with terrain `speed_mult`, capped; values in catalog rules, not literals — #87 pattern).
- Wire: export trail layer in `map_layers` (Lane 1, coarse base64 raster — cheap, rare) plus dirty-cell deltas in frame meta when budget allows; save in a new optional `roads.v1` chunk.
- Viewer: render trails as an overlay on the terrain raster.
- Integrate the path-network-lab min-cover findings for which trails graduate (see `labs/path-network-lab/INTEGRATION.md`); keep the lab harness runnable for A/B evidence.

**Verification**: `verify-world-rules` extended: seeded traffic scenario produces trails on the walked corridor and nowhere else; conservation unaffected; ledger still audits; frame-time capture for overlay rendering on a graphics machine.

**Exit**: in a mature-town fixture, the market↔forest corridor develops a visible trail within one in-game week across 3 seeds, with measurable travel-time reduction.

### M10 — Water transport & sea gameplay: ferries, ships, fishing, swimming risk

**Status (2026-12-02)**: COMPLETE — all mechanisms merged (PRs #121, #122, #124, #125, #126, #127). Ships sail deterministic routes, full boarding loop, fares through the ledger, swimming risk with positional state, demand-driven water detection, fishing boats (craftable, triple yield, halved swim burn), sea lanes. Sea lanes required zero new transport code: TRADE_ROUTE composes through positional resolution + action-agnostic movement + demand-driven ferry routing — proven by composition test. Ferry routing gates on home-market port ownership, relevant for M11 multi-market worlds. **Exit-criteria note**: the #123 berry conservation fix unblocked zero-error soaks, but natural ferry utilization requires cross-water *demand* that classic-seed geography doesn't generate (resources well-distributed, A* circumnavigates) — genuine demand is an M11-continents property. Design insight for M11: ferries need 2+ ports and the second port needs overseas presence; multi-market worlds solve this when water separates markets, single-market worlds need a pioneer mechanism (swimming pioneers or camp-seeded ports) — decide at M11 brief.

**Player-visible outcome**: repeated water blocks lead to a real port; a ship visibly ferries people and cargo across the water on a schedule; fishing boats work the shallows; desperate or daring agents risk a swim — sometimes fatally.

**Work items**:
- Ships become entities: position, route (home port ↔ destination port), capacity, deterministic schedule; extend the `XNV2` animal-record lane with a ship-record lane or reuse agent lane flags — decide at the contract boundary, additive either way.
- Ferry mechanics: agents with a water-separated destination path to the port, queue, board (reservation on ship capacity), ride, disembark; fare in copper through the `Ledger` where a market operates the ferry.
- Fishing boats: new action family + catalog entries; boats work shallow water cells for fish stocks (finite, conserved, renewing per ecology rules); interact with existing carcass/meat conservation.
- Swimming risk: agents may enter shallow water slowly; deep-water swimming possible with stamina drain and drowning risk scaled by `TRAIT_DARING`/health — deterministic outcome rolls through `Rng`.
- Sea lanes: DONE — `TRADE_ROUTE` crosses water through ferry composition (evidence PR #127). Prerequisite for inter-continent trade in M11 satisfied at mechanism level.
- Save: optional `ships.v1` chunk; wire: ship positions and port metadata in frame meta.

**Verification**: fixture: two shores separated by a water band, market on one side, resources on the other — port is founded, ferry runs, ledger balances, no agent teleports; drowning risk test: deterministic seeds produce reproducible outcomes; `verify-replay` across save/load mid-voyage.

**Exit**: multi-seed soak shows ferry utilization > 0 with balanced ledger; fishing sustains measurable food flow; zero conservation errors.

### M11 — Continents: research-grade worldgen, x400 tier with water-separated continents

**Player-visible outcome**: a new Frontier scenario on a 61440×38400 world (double x100 linear, x400 area) that finally *looks like a world* — continents with flat cratons and sinuous young mountain ranges along plate margins, rivers that originate in wet highlands, gather tributaries and reach the sea through carved valleys, rain-shadow deserts behind ranges and forests on the windward side. 2–5 distinct continents separated by real ocean; the homeland continent is safe and low-qi, distant continents richer in qi and rare resources — reachable only by sea. Every visual feature has a causal reason a player can learn to read.

**Architecture** (from [WORLDGEN_RESEARCH.md](WORLDGEN_RESEARCH.md) §9 — the recommended hybrid, adopted per the decisions table): replace pure-fbm sampling with **bake-once + store + interpolate**. The research diagnosis applies directly: independent noise fields cannot express drainage or causal structure, and no analytic trick fully can either (even Minecraft's rivers are hydrologically fake). Because our world is a bounded rectangle, the global-precompute objection to baking mostly disappears.

**Work items**:

*Bake pipeline (deterministic, once per world creation, inside the runner — the sim loop never pays for it):*
- Plate skeleton: jittered-lattice tectonic plate seeds (hash-bounded r=1/3 so exact nearest-plate lookup is a 3×3 cell search), per-plate type/drift from hash; continent count emerges from plate typing rather than fixed radial centers. Deep-ocean separation channels are guaranteed by construction where oceanic plates adjoin — assert minimum width at generation time anyway as a verification net.
- Bake pass at target grid resolution (8 units/cell baseline): sample the plate-informed analytic base (domain-warped ridged fbm *masked* by convergent-margin weights — masking is the realism key, uniform ridged noise reads as crumpled paper), continentalness-spline shelf/interior shaping, distance-to-coast elevation structure (the Amit inversion: noise for shapes, distance fields for elevation — guarantees downhill paths to sea everywhere).
- Hydrology: Priority-Flood +ε depression fill (Barnes 2014) → D8 flow directions → descending-order flux accumulation → stream-power erosion `E ∝ slope·√flux` iterations + thermal talus relaxation (Musgrave) → sea-level readjustment + coastline majority-filter cleanup. Real depressions below evaporation become lakes with outlets.
- River extraction: flux threshold, Strahler orders, widths; store cell-polylines. This replaces the noise-ribbon rivers entirely — the single biggest realism lever per the research.
- Climate: orographic precipitation march (wet windward / leeward deserts), latitude-ish temperature axis + lapse rate, continentality; biomes classified Whittaker-style onto the existing catalog TerrainIds (extended with the M8 hills band or its erosion-driven successor). The homeland gameplay ring is re-applied afterwards as a separate explicit mask — it's a design constraint, not geology, and must survive as one.
- Qi: stays metaphysics-independent, but concentrate qi vents at subduction zones and mountain ranges — xianxia-appropriate and gives distant continents their draw.

*Storage & sampling architecture (the wide-blast-radius change — integration owner territory):*
- New `terrain` XXV2 chunk (versioned, zstd): height/flux/moisture/class grids + river table. Forward-compatible by container design; absent chunk = analytic fallback path for old saves.
- `sample()` becomes bilinear interpolation of baked grids + analytic high-frequency detail noise for sub-cell resolution — remains pure, order-independent, nanoseconds-cheap, replay-safe. **Every consumer (movement, decide sensors, nav grid, raster export, is_walkable/is_buildable) keeps its interface** — this is why the bake is compatible with M8/M9/M10 landing first.
- Bake determinism: single-threaded or chunked with fixed reduction order; integer-hash lattice noise (existing `hash2` style) for anything that stays analytic, ordered-f32 wrappers or integer-scaled heights in the Priority-Flood heap. Cross-platform replay validation required before merge.
- Sizing at 8 units/cell, ~5 bytes/cell raw: x100 ≈ 9.2M cells → ~46 MB raw / ~5–15 MB zstd; **x400 ≈ 36.9M cells → ~184 MB raw / est. 20–60 MB zstd** — acceptable but visible in save size and bake time (seconds-to-minutes once per world); decide at brief time whether x400 bakes at 8 or 16 units/cell (halving resolution quarters storage; rendering recovers detail via the analytic layer).
- Version chain: this pipeline is the next `generator_version` after whatever M8 seeds (v3 or v4). `generator_version: 2` stays frozen for existing saves — old worlds keep their analytic sampling forever.

*Fallback path (risk mitigation, decided in the parallel prototype — see HAPIV note):* if the bake proves too invasive, the analytic-only subset still delivers a large win: domain-warped plate-margin ranges + continentalness/erosion multi-noise + climate-coherent biomes, noise-ribbon rivers retained as a known-fake placeholder. Pure `map.rs` change behind the next `generator_version`, no storage architecture change.

*Scale, spawn and presentation:*
- New `MapSize::X400` tier (or dedicated `continents` generator flag — decide at brief); `frontier-continents` scenario entries in `scenarios.toml`.
- Extend the M6 chunk scheduler: macro strides tiered by distance/activity beyond stride 8; verify x400 profiling stays in the 100 ms p95 budget at target population.
- Spawn logic: all initial settlements on the home continent; `EXPLORE_FRONTIER`/migration driven by qi/resource gradients toward coasts; guild expeditions and country expansion naturally reach for other continents once ferries exist (M10 hard prerequisite — continents are frustrating decoration without ferries).
- Wire/viewer: the Lane 1 terrain raster can ship the *baked* class/elevation grids directly — a free fidelity upgrade over re-sampling; confirm resolution budget at x400 (per-continent raster chunks or raised caps); rivers render as polylines from the stored river table with width by Strahler order — the strongest single visual cue in the whole milestone; minimap becomes close to necessary — evaluate restoring v1's (`labs/legacy-v1/viewer/minimap.gd`).

**HAPIV execution note** (the player has directed hapiv for this work): the bake-vs-analytic-fallback decision is made by *parallel prototype*, not in advance — two worktrees, one building the analytic-only path, one the minimal bake chain (priority-flood + flux + erosion, no rivers rendering yet), both behind the same feature flag, compared on identical seeds with side-by-side captures and bake-time/storage measurements. That comparison is itself a HAPIV job set: per-candidate multi-seed generation-validation jobs in parallel background runs, determinism digests across platforms where hardware allows, and visual A/B captures as the advisory evidence. Loser path is retired or kept as the documented fallback; the comparison evidence goes in the milestone closeout either way. Once the winner merges, the remaining M11 work (rivers, climate, spawn logic, presentation) proceeds as one implementation with the standard Level-1 loop — multi-seed validation is embarrassingly parallel and should run as many small background jobs rather than one monolith.

**Verification**: `verify-world-rules` multi-seed generation assertions (continent count in range, ocean separation width, rivers flow monotonically downhill to sea/lake — a property noise-ribbons cannot pass, assert it directly, no spawn in water — regression of #36/#27 class bugs); bake determinism: same seed → identical bake bytes across two runs; replay: save/load mid-game preserves the baked terrain exactly (byte-compare the terrain chunk); cross-seed variety with determinism per seed; hypsometry sanity: land fraction in the target band, most land just above sea level (research-backed realism cue); 100k-agent profile evidence on the new tier; interactive frame-time capture at full zoom-out plus side-by-side old-generator/new-generator visual captures as headline evidence.

**Exit**: multi-seed soak reaches a second continent by ferry and founds an overseas camp; rivers demonstrably drain downhill to the sea in every validated seed; no water-spawned agents in any seed; tick budget holds; bake time and save size measured and within the budgeted bounds on the x400 tier.

### M12 — Constructed roads & sea trade completion (roads phase 2)

**Player-visible outcome**: towns invest in paving their busiest trails into real roads with visible roadbeds, construction crews, and faster carts; inter-port sea trade becomes a visible cargo network like v1's teal-line cargo visualization.

**Work items**:
- Graduation: top-traffic trail cells (min-cover selection from M9 research) become constructible road segments; construction action family with material/labor costs through `Ledger` reservations.
- Road network semantics: connected graph between settlements; speed bonus above trail tier; wear/maintenance sink so conservation has a cost side.
- Sea trade routes rendered: cumulative cargo intensity per lane, echoing v1 `cached_footpaths`/teal-lines rendering (`labs/legacy-v1/viewer/field.gd:554,837`).
- Viewer: road rendering layer, construction states; road picking/inspection (v1 had clickable roads — `field.gd:413`).

**Verification**: fixture: two towns with sustained trade traffic graduate a constructed road within N in-game days; ledger shows construction cost and maintenance flow; travel time measurably lower than trail tier; rendering verified headlessly for layer presence plus interactive capture for appearance.

**Exit**: constructed road appears organically (no scripted placement) in a mature-town soak across 3 seeds; sea lane cargo visualization matches backend counters.

## Implementation plan — HAPIV-native execution

The milestones above are the *what*; this section is the *how*, organized around the hapiv skill (read it first: `hapiv` — parallel asynchronous verification, budget-based waits, revision-scoped evidence, verdict aggregation). Implementation is not a sequence of milestones with tests at the end — it is a continuous flow of revisions through parallel verification waves, with the plan's structure dictated by three hard constraints discovered during counseling of the original draft: file-ownership collision domains, per-suite input inventories, and measured job budgets.

### Workstreams, owners and collision domains

Work is decomposed into workstreams (WS) that own disjoint file sets wherever possible. Every cross-cutting file has exactly one coordinating owner per wave, agreed before the wave opens (per AGENTS.md: player-visible outcome, affected data, owner, small example — agreed *before* cross-domain work starts).

| WS | Milestones | Owns outright | Must coordinate on | Owner role |
|---|---|---|---|---|
| **WS-DX** dev loop | M6.5 | `tools/dev.py` (play/supervisor), `viewer/net/sim_client.gd` reconnect, toolbar buttons | `viewer/main.gd` (toolbar layout) | integration owner for control-channel protocol |
| **WS-VW** viewer interaction | M7 | `viewer/render/map_renderer.gd` input, `viewer/ui/inspector_panel.gd`, legend panel, `direct_agent` RPC | `world/catalog.json` (building_kinds section), `sim-wire` meta, `inspect_agent` fields | integration owner for Lane 3 RPC additions |
| **WS-TR** terrain & routing | M8 | `sim-core/src/movement`-adjacent code, nav module, sensors in `decide.rs` | `world/catalog.json` (speed_mult semantics — no new keys), replay digests (alters them — merge first) | integration owner for tick-order touchpoints |
| **WS-RD** roads | M9, M12 | `sim-core` urban/traffic census consumers, roads wire chunk | `urban.rs` (shared with WS-WT — split below), map raster export | — |
| **WS-WT** water | M10 | ships/ferry/fishing modules, swimming risk, sea lanes | `urban.rs` (shared with WS-RD — split below), nav graph water edges (depends on WS-TR) | — |
| **WS-WG** worldgen | M11 | `map.rs` v3 generator, bake pipeline, `terrain` chunk | `sim-wire` save container (new chunk type), raster export read path | integration owner for generator_version registry |

**The M9∥M10 urban.rs split — decided now, not at brief time:** `urban.rs` is internally sectioned; WS-RD owns the traffic-census/road-graduation sections and their tick insertion points, WS-WT owns the port/ship construction sections. Both insert into the tick pipeline at *adjacent but distinct* points: roads consume the census at end-of-day rollover (already existing hook), water consumes water-block reports in the existing planner step. The shared struct `Urban` gains additive fields only, each namespaced (`roads_v1`, `ships_v1`) so serde stays additive. If either side needs to *modify* the other's section, that change serializes: it lands in its own revision before parallel work resumes.

**catalog.json conflict protocol for Wave 1:** WS-VW adds the `building_kinds` section; WS-TR consumes existing keys and adds nothing structural. Sections are disjoint by construction, so both may edit catalog.json in the same wave with a trivial rebase resolution (non-overlapping hunks). The one genuinely shared file pair — `inspect_agent` producer/consumer — is partitioned in advance: WS-VW owns it entirely during Wave 1 (WS-TR's sensor exposure ships in Wave 2's first revision instead).

### Dependency DAG and waves

```
Wave 0:  WS-DX (M6.5) ────────┐  solitary: everything afterwards depends on the dev loop
                              ▼
Wave 1:  WS-VW (M7) ∥ WS-TR (M8)     merge order: WS-TR first (alters replay digests — wider blast radius)
                              │
Wave 2:  WS-RD-p1 (M9) ∥ WS-WT (M10) per the urban.rs split above
                              │
Wave 3:  WS-WG (M11) ── opens with the parallel-prototype shootout (see M11), then solitary implementation
                              │      nothing else merges while its soak evidence is in flight
Wave 4:  WS-RD-p2 (M12)        reassembles organic paths + constructed roads + sea trade
```

Cross-workstream hard dependencies: WS-WT routing depends on WS-TR nav graph; WS-RD-p2 speed bonuses depend on WS-TR terrain cost being live; WS-WG replaces the sampling foundation beneath everyone — which is exactly why it is solitary and last-but-one.

### Verification job catalog — input inventories and budgets

The carry-forward rule is only executable with this table. `reads` lists what a passing result depends on; a carry is legal only when the diff since the tested revision touches **none** of them. Durations are placeholders — **the first action of Wave 0 is measuring them** on a clean machine and writing observed values into `.work/hapiv-ledger.md`; budget per job = 3× observed duration.

| Scope | Command | reads (carry-relevant inputs) | Expected class | Required for |
|---|---|---|---|---|
| `fmt` | cargo fmt --check | `sim/**/*.rs` | seconds | every merge |
| `sim` | dev.py test sim | `sim/**`, `world/catalog.json`, `world/scenarios.toml` | minutes | WS-TR, WS-RD, WS-WT, WS-WG merges |
| `viewer` | dev.py test viewer | `viewer/**`, `world/catalog.json` | ~1 min | WS-DX, WS-VW merges |
| `connection` | dev.py test connection | `sim/**`, `viewer/net+state/**`, `world/*` | ~1 min | any wire/RPC change |
| `protocol` | dev.py test protocol | `sim/**`, `testing/protocol/**`, `world/*` | minutes | wire/save/catalog change |
| `isolation`+`replay` | dev.py test isolation/replay | `sim/**`, `tools/dev.py` | minutes | WS-TR digest changes |
| `bench`/`soak` | dev.py bench/soak variants | nearly all of `sim/**` | tens of minutes–hours | wave exits, WS-WG |
| interactive captures | dev.py play --background | everything | minutes of wall-time attention | visual claims per milestone |

The **verification queue** (`dev.py queue edit`) is for jobs that *should* serialize — CPU-pinning soaks and benches, exactly one drainer. Do not queue independent light suites behind a soak; submit them in parallel instead.

### The operating loop — applied per revision, per workstream

1. **Before writing code**: open the workstream branch/worktree; implement the smallest runnable vertical slice; commit. *The working tree is the shared resource — every submission names a commit, so commit before every submission.*
2. **Write the failing fixture first** while baselines run: suite fixtures from the milestone's verification section exist and fail for the right reason *before* the first slow submission, so slow evidence is never wasted on a broken fixture.
3. **Submit in widening rings**: fmt/sim scope first (fast, catches most breakage), then connection/protocol if wire-touching, then soak/bench/graphics. Slow jobs are never submitted twice for the same revision.
4. **While jobs run**: implement the next slice *in the same workstream* or a non-colliding one — never idle-wait. Waits use pid-wait with capped backoff (this harness's documented Notify gap); budget = 3× catalog duration.
5. **On new revision**: amend queued-but-unstarted jobs via `queue edit` (this repo has a genuine Amend — rare, use it). For running jobs decide by the catalog: diff intersects the job's `reads` → cancel and resubmit; disjoint → let it finish and carry with the input-file list recorded in the ledger.
6. **On failure**: repair the root cause (not the assertion), resubmit only the affected scope, record in ledger.
7. **Wave exit**: all required-for-merge rows green on the *same* revision + interactive capture evidence where the milestone claims visuals. Aggregate one verdict per wave in the ledger: revision, scenario, commands, observed results — then merge wider-blast-radius-first, rebase the other workstreams, apply carry honestly file-by-file.

### Decision register — consolidated

Every "decide at brief time" from the milestone specs, with its deadline. Nothing outside this table is allowed to be punted.

| # | Decision | Must be made by | Blocks | Proposed default |
|---|---|---|---|---|
| D1 | `player_directive` expiry: 30 in-game min vs path completion | WS-VW first commit | M7 sim work | path completion OR 30 min, whichever first |
| D2 | Buildings on wire: per-frame meta vs on-demand/delta | after payload measurement | M7 wire work | measure first; delta if >5% frame overhead at x25 |
| D3 | Hills band as own terrain vs pure slope cost | WS-TR brief | M8 terrain classification (gen versioning!) | own band in v2 gen only — v3 derives from slope |
| D4 | Forest density scaling | WS-TR brief | M8 | only if pure function of position |
| D5 | Exact terrain sensor set + probe cost | WS-TR brief, bench-measured | M8 awareness | the five proposed, drop any costing >2% tick time |
| D6 | generator_version numbering: hills v3 vs jump to v4 | D3 consequence | save-compat tests | whichever ships first takes v3 |
| D7 | Trail speed bonus magnitude | WS-RD brief | M9 | catalog-driven, start at 1.15 |
| D8 | Ferry fare model | WS-WT brief | M10 Ledger integration | flat integer fare, ledger-accounted |
| D9 | Bake resolution: 8 vs 16 units/cell at x400 | prototype shootout data | M11 bake | whatever the shootout measures within storage budget |
| D10 | Analytic fallback retention | shootout outcome | M11 closeout | keep behind feature flag only if it wins on some seed class |
| D11 | x400 memory ceiling for bake structures | WS-WG brief | M11 | hard cap 2 GB resident during bake |

### Wave 0 day-one actions — concrete, no ambiguity

1. Measure and record catalog durations: run each suite once on `main` clean, write observed seconds into `.work/hapiv-ledger.md` (this *is* the baseline evidence).
2. In parallel background: advisory multi-seed isolation + short soak on `main` — establishes the digest baseline every later digest-change is compared against.
3. WS-DX opens its branch; implement the supervisor control channel first (smallest testable slice: generationed binary copy + `current.json` write, no viewer changes yet).
4. While the first WS-DX revision verifies, pre-write Wave 1 fixtures: legend-catalog-trace assertion (WS-VW) and per-terrain transit-time ranking fixture (WS-TR) — both fail correctly against `main`, proving they test what they claim.

### Anti-patterns specific to this repo

- Queueing two x100 soaks back-to-back and calling the second one "slow" — it is *serialized*, not slow; one drainer means one at a time, plan for it.
- Re-running a passing soak because "the diff was tiny" — apply the carry rule file-by-file or don't carry at all; never re-run on vibes.
- Submitting a 4-hour soak before the fixture that gates it has ever run — fixtures first, always.
- Editing the shared working tree while a snapshot job is mid-build — commit first; the snapshot freezes source, but your *next* diff measurement is meaningless against a dirty tree.
- Claiming visual evidence from headless tests — headless proves logic, graphics-machine captures prove appearance; the milestone exit criteria say which is which.
- Letting a wave's two workstreams both "temporarily" own the same file — the split table above is the agreement; violations serialize by definition.
- Treating the decision register as optional — a decision made implicitly in code is a verdict that can never be aggregated honestly.

## Explicitly out of scope (for these milestones)

- World-state preservation across build reloads (explicitly scoped out by the player)
- Multiplayer/multi-client fan-out
- Full plate-tectonics simulation (Cortial/WorldEngine-grade flood-fill with velocity vectors — the jittered-lattice analytic plates are the chosen investment level)
- Infinite/unbounded worlds (the world is a bounded rectangle by design; arXiv:2610.00301's lazy infinite-world machinery is unnecessary)
- GPU-side erosion or compute-shader worldgen
- Combat, cultivation combat mechanics, character models (v1 parity items unrelated to these milestones)
