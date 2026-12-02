# Natural-Looking Map Generation — Research Notes

Research survey on generating realistic continental structure, mountains, rivers, and
hills, oriented toward NEAT Xianxia's constraints: deterministic order-independent
terrain sampling, bounded rectangular worlds up to x100 (30720×19200 units),
`generator_version` in `MapSpec`, and a forward-compatible `XXV2` save container.

Contents:

1. Why pure noise looks unnatural — the core diagnosis
2. The three architectural families
3. Continental structure
4. Mountains
5. Hills and slopes
6. Rivers and hydrology
7. Erosion simulation
8. Climate, moisture and biome placement
9. Fit to NEAT Xianxia — constraints and a recommended pipeline
10. Reference implementation notes for Rust
11. Bibliography

---

## 1. Why pure noise looks unnatural

The current generator (`sim/crates/sim-core/src/map.rs`) is textbook fractal noise:
elevation and moisture are independent fbm fields, biomes fall out of threshold
crossings, and rivers are noise ribbons (`|fbm - 0.5| < 0.022`). The research
literature is unanimous about why this class of generator reads as fake:

- **No large-scale structure.** Martin O'Leary (mewo2, author of the Uncharted
  Atlas bot): fractal noise "produces lots of fine detail, but the large-scale
  structure always looks a bit off. Features are attached in random ways, with no
  thought to the processes which form landscapes." Real landscapes are the output
  of processes (tectonics, erosion, deposition), not distributions.
- **Statistical uniformity.** Plain fbm has the same character everywhere — every
  region is as rough as every other. Real continents have flat cratons, sharp young
  ranges, wide sedimentary plains. Minecraft's designers hit exactly this and
  solved it by *modulating* noise character with independent low-frequency fields
  (continentalness/erosion/weirdness) rather than adding more octaves.
- **Rivers don't drain.** A noise ribbon is a contour of a random field: it has no
  downhill direction, no confluence hierarchy, no source in highlands, no mouth at
  the sea, and it can climb over ridges or dead-end on plains. Rivers are the
  single strongest "aliveness" cue on a map; viewers read drainage consistency
  subconsciously even when they can't name it.
- **No relationships between features.** In reality: mountains force rain shadows;
  rain shadows place deserts; rivers run from wet highlands to the sea and gather
  tributaries; forests follow water. Independent noise fields produce deserts on
  the wet side of mountains and rivers that ignore climate entirely.

The universal fix across every successful generator is the same: **replace
independent noise fields with a causal chain** — crust → height → water flow →
climate → biomes — where each layer consumes the output of the previous one.

## 2. The three architectural families

### A. Bake-and-simulate (heightfield pipeline)

Generate a grid (or point mesh) once, simulate processes on it, use the result.
Used by mewo2, Azgaar's Fantasy Map Generator, WorldEngine, Dwarf Fortress.

Pipeline (mewo2, representative):
1. Irregular point set + Lloyd relaxation (or plain grid).
2. Proto-landscape from geometric primitives: constant slopes, cones, blobs.
3. Reshape operations: normalize, round (sqrt), relax (neighbor average), set sea
   level by quantile.
4. Fill depressions (Planchon-Darboux), compute flow directions, accumulate flux.
5. Erode proportional to slope × √flux, capped; drop sea level afterwards.
6. Coastline cleanup: flip cells whose neighbor majority disagrees with their
   land/water state, iterated 2–3 times.

Azgaar adds composable heightmap *templates*: Hill, Range (elongated blob),
Pit/Trough (negative), Strait, plus global Add/Multiply/Smooth steps — a
parameterized macro-language for continent shapes, plus a precipitation model
(march rain clouds downwind, they lose moisture over land and dump everything at
mountains), lakes with outlets/evaporation, and confluence-aware river widths.

**Pros:** best-looking results per unit of engineering; simulation gives you
drainage consistency for free. **Cons:** requires a bounded domain and a
precompute pass; the result is data, not a function, so it must be stored or
cached.

### B. Analytic/pointwise (sample-anywhere pipeline)

Terrain remains a pure function of (x, y): compositions of domain-warped noise,
shaping splines, and cellular/Voronoi structure. Minecraft 1.18+ is the flagship:

- Five independent low-frequency climate noises: temperature, humidity,
  **continentalness**, **erosion**, **weirdness** (peaks & valleys).
- Continentalness drives the ocean→coast→inland transition via a hand-tuned
  spline (not linearly — small spline spans create cliffs and plateaus).
- Erosion modulates roughness: high erosion = flat plains regardless of other
  noises; low erosion lets peaks-and-valleys noise carve dramatic terrain.
- Biomes are chosen by nearest-match in the 5-D climate space, so biome borders
  are coherent and terrain-correlated instead of arbitrary.

**Pros:** infinite resolution, order-independent, no storage, chunk-parallel.
**Cons:** cannot express flow accumulation — no true rivers, no real drainage.
Minecraft famously still doesn't have flowing rivers that make hydrologic sense.

### C. Hybrid: analytic base + baked feature layers (the frontier)

A 2026 arXiv paper (Davis, *Plate-Local River Generation*, arXiv:2610.00301)
addresses exactly our problem: deterministic infinite/large worlds that need
coherent downhill rivers without global preprocessing. Architecture:

1. Deterministic jittered-lattice tectonic plate seeds (one per integer lattice
   cell, hash-offset bounded to r = 1/3 so a 3×3 neighborhood search provably
   finds the true nearest plate — no iteration, no storage).
2. Analytic terrain from plate fields: distance margin to plate borders, per-plate
   drift direction, beta-shaped border profiles raising mountains/plateaus at
   convergent boundaries, all domain-warped.
3. Per-plate lazy river precomputation: the first time a plate is touched, sample
   its analytic terrain on a coarse grid (100×100), trace rivers downhill,
   monotonically re-fit heights, cache nodes/segments/Strahler orders.
4. Final sampling is still pointwise: height = blend of analytic terrain with the
   cached river network's carved channels, weighted by exact distance-to-river.

This is the only published design that keeps order-independent sampling *and*
delivers true drainage networks. Its trick — using plates as bounded preprocessing
domains — maps cleanly onto our bounded rectangular world, where the global
precompute objection mostly disappears.

## 3. Continental structure

### Tectonic plate simulation (full)

The physically-motivated end of the spectrum. Key references: Cortial et al. 2019
(*Procedural Tectonic Planets*, Computer Graphics Forum), SecondSystem's plate
series, Nick McDonald's *Clustered Convection*, tectonics.js, platec/WorldEngine.

Common structure:
- Seed N plates (~7–20 for Earth-like variety), random subset oceanic vs
  continental crust. Oceanic crust is dense/thin/low, continental buoyant/high.
- Grow plates by flood fill over vertices or Voronoi cells; assign each plate a
  velocity vector. McDonald's clustered convection instead tracks plates as point
  clouds re-clustered each step, allowing deformable non-uniform plates.
- Step time: at boundaries, classify convergence/divergence/transform from
  relative velocity.
  - Continent–continent convergence → fold mountain ranges (Himalayas).
  - Ocean–continent convergence → subduction: coastal range + trench (Andes).
  - Divergence → rift valleys on land, mid-ocean ridges at sea.
  - Continental interiors stay flat and low (cratons).
- Crust age matters: young crust near ridges is high, old crust cools and sinks —
  produces realistic ocean bathymetry and continental shelves.
- Interleave erosion/sedimentation steps: sediment eroded from ranges fills
  foreland basins and coastal plains.

tectonics.js notes a cheap alternative for initial crust: iteratively split the
domain along random axes and raise one side (10+ iterations) — produces Earth-like
hypsography (the bimodal elevation distribution real planets have: one peak for
abyssal plains, one for continental platforms). **Matching the hypsometric curve
is a strong realism cue**: real Earth is ~29% land with most land in a narrow
elevation band just above sea level, not a smooth gradient.

Cost verdict: full plate sims are research-grade complexity for marginal in-game
gain over the analytic approximation (below). Worth it only if geology itself is
gameplay.

### Analytic plate fields (the practical version)

From the arXiv paper, directly implementable in `map.rs` style:

- Plate centers: `c_i = i + 0.5 + r·hash(i)` per lattice cell, jitter r ≤ 1/3.
- Sample in warped plate space: `x̃ = s_p·x + w(x)` where w is two channel noise
  warp of amplitude a_w.
- Owning plate = nearest center; boundary proximity = margin
  `d_j(x) = |x̃ − c_j| − |x̃ − c_i|` against second-nearest plate. Small margin =
  near a boundary.
- Each plate gets a deterministic drift direction and type from its hash.
  Convergent boundaries (drift dot-products pointing at each other) raise
  mountain weights following a normalized beta profile in the margin:
  `W = A·C·D(x)·z^p·(1−z)^q` with `z = d/ω` inside border width ω.
- Because features key off *margins*, mountains form long sinuous ranges along
  boundaries — the single biggest continental-realism win available analytically.

### Distance-field shaping (Amit Patel / mapgen4)

Amit's key inversion, hard-won across mapgen2–4: **use noise for shapes, distance
fields for elevation, then refine with noise.**

1. Low-frequency noise decides land vs water (coastline shape only).
2. Elevation = monotone function of distance-to-coast (and distance-to-mountain-
  range shapes), so coasts are low, interiors rise, and the gradient structure
  guarantees downhill paths to the sea everywhere — rivers can't deadlock.
3. A small amount of higher-frequency noise is added back for variety — noise as
   seasoning, not as the meal.

Amit also noted fractal noise never produces believable continental mountain
ranges on its own; his ranges come from user-painted or noise-generated *line
shapes* convolved with distance falloff, plus Worley-noise distance fields for
individual peaks (`elevation = 1 − distance` over blue-noise points).

## 4. Mountains

- **Ridged multifractal noise** is the standard mountain texture:
  `1 − |noise|` per octave, sharp crests, with each octave weighted by the
  previous so detail concentrates along ridges. Good texture, but uniform ridged
  noise everywhere looks like crumpled paper — it must be *masked*.
- **Masking is the real technique.** Minecraft: ridged ("peaks & valleys") noise
  contributes only where erosion noise is low and continentalness is high.
  ArXiv paper: mountain weight lives only within width ω of convergent plate
  margins. Both produce ranges-with-gaps instead of uniform roughness.
- **Domain warping** (Íñigo Quílez): displace noise input coordinates by two
  independent low-frequency noise channels (`q = fbm(p)…`, then `fbm(p + q)`).
  Cheap, analytic, and the single highest-value trick for breaking the "noise
  blob" look — warped ridge noise naturally forms curved arcs and branching
  ranges. Double warping (`fbm(p + q)` where q is itself warped) adds further
  organic curling.
- **Slope-damped erosion noise** (Quílez's noise derivatives): scale each
  octave's contribution by `1/(1 + |accumulated slope|²)` so detail settles into
  valleys and steep faces stay smooth — an eroded look without simulation.
- **Range structure**: real ranges are arcs hundreds of km long with a spine,
  parallel ridges, and drainage gaps. Either plate margins or explicit range
  splines (Azgaar's "Range" primitive is just an elongated blob) beat isotropic
  noise every time.

## 5. Hills and slopes

Hills are the erosion-equilibrium landform, and the literature offers two cheap
treatments:

- **Thermal erosion / talus relaxation** (Musgrave 1989): wherever slope exceeds
  the talus angle T (30–45° for Earth materials), move material downhill:
  `if d_i > T: h_i += c·(d_i − T)`, iterated as a cellular automaton. Produces
  the constant-angle scree slopes and soft colluvial footslopes of real hills.
  A few iterations over a baked heightfield dramatically improves believability;
  costs nothing analytically if baked.
- **Diffusive smoothing as a mask-aware filter**: mewo2's `relax` operation
  (neighbor averaging) and slope²-proportional erosion damping. On the analytic
  side, Quílez's slope-damped fbm approximates the same look.
- Rolling-hill texture itself is just low-frequency fbm at modest amplitude —
  hills read as natural when they sit inside correct valley/drainage structure,
  which is again the hydrology layer doing the work.

## 6. Rivers and hydrology

The most-studied layer, and the most important one to get right.

### Why ribbons fail, and the replacement

Noise-ribbon rivers (our current approach) violate every invariant viewers
expect: downhill flow, confluence-only merging, highland sources, sea/lake
mouths, width growing downstream. The replacement is flow routing over the
heightfield:

1. **Depression filling.** Raw terrain has pits where flow dead-ends. Two
   standard algorithms:
   - Planchon-Darboux: start with the surface at infinity except edges, iterate
     "lower any point that can't drain" until fixpoint. Simple, O(n·iter).
   - **Priority-Flood** (Barnes 2014): flood inward from the domain edge with a
     priority queue; optimal O(n) for integer / O(n log n) float data, ~20 lines
     of pseudocode. Use the +ε variant so filled flats retain a drainage
     gradient. This is the production-standard choice (RichDEM, GRASS).
   - Optionally *don't* fill everything: real landscapes have endorheic basins
     and lakes. Azgaar keeps depressions as lakes with defined outlets when inflow
     exceeds evaporation — a nice fantasy-map touch.
2. **Flow direction + accumulation.** D8 (each cell drains to steepest of 8
   neighbors) is the standard cheap choice. Then process cells in strictly
   descending height order, passing each cell's precipitation + inherited flux to
   its downhill neighbor — this is mewo2's method and it's a topological sort,
   so it's one pass, deterministic, no iteration. Output: flux at every cell.
3. **River extraction.** Cells with flux above a threshold are rivers; threshold
   sets network density. Compute **Strahler stream order** (leaf streams order 1;
   order increments when equal orders join) for width hierarchy. Width ∝ k·flux^b
   with b ≈ 0.5; Azgaar recalculates width at confluences and shifts tributary
   endpoints by half the width delta for smooth junctions.
4. **Carve the channels back into the terrain.** Either erode during simulation
   (mewo2/Azgaar bake it in) or blend at sample time (arXiv paper:
   `H_final = λ·H_terrain + (1−λ)·H_river` within a blending width of the channel,
   with inverse-distance-weighted river heights to avoid discontinuities at
   bends/confluences). Carving is what creates valleys, and valleys are what make
   the terrain around rivers look right.

### Meanders, braids, deltas

Second-order polish, rarely needed at gameplay zoom: river centerlines get gentle
deterministic sinusoidal/noise offsets, lower slope → larger meander wavelength.
Deltas split (the one nature-true exception to merge-only) near sea level on
high-flux rivers; most generators skip this.

### River-first inversion

An alternative family (Génevaux et al., mapgen4's experiments): generate the
river network as a binary-tree *first* — starting at coastal mouths, growing
uphill with bends and forks, then simulating rainfall leaves-to-roots — and
build elevation around it so everything drains correctly by construction.
Guarantees perfect drainage but constrains terrain to serve the rivers. mapgen4
ultimately represents rivers as binary trees over the Delaunay dual mesh with
triangle-type rendering (source/bend/fork/ocean) — worth reading for any
vector-river rendering work.

## 7. Erosion simulation

### Hydraulic, particle-based (the pragmatic favorite)

Beyer 2015 / Sebastian Lague's implementation: drop water droplets at random
points; each has position, direction, speed, water volume, sediment. Per step:
descend the heightfield gradient with inertia, accelerate by gravity, evaporate;
carrying capacity = f(speed, slope, water); erode (within a precomputed radial
brush, weighted) when under capacity, deposit when over. Reference parameters
(SebLague): inertia 0.05, sedimentCapacityFactor 4, minCapacity 0.01,
erode/deposit speed 0.3, evaporate 0.01, gravity 4, lifetime 30, radius 3.

Tens of thousands of droplets transform noise into terrain with dendritic valley
networks, sediment fans at valley mouths, and correct V-shaped cross-sections.
Deterministic given a seeded PRNG and fixed iteration count — but only ever
applicable as a bake step, never analytically. Cost: roughly milliseconds-to-
seconds per 512² heightfield for 50k–200k iterations on CPU.

### Hydraulic, grid-based (shallow water)

Eulerian cells exchange water and sediment with neighbors each timestep
(Musgrave/Benes). More physical, can form meanders, but: cost scales with whole
grid per step, mass conservation is fiddly, and naive versions produce
grid-axis-aligned ravines. Generally not worth it vs. particles for worldgen.

### Stream power law (the workhorse approximation)

`erosion_rate ∝ slope · flux^0.5` — mewo2 uses exactly slope × √flux plus a small
slope² term to suppress unrealistically deep gorges, capped per iteration. This
one formula, applied over a few dozen iterations after flux computation, is
responsible for most of the "real geology" look in fantasy map generators.
General form in the literature: E = K·A^m·S^n, m ≈ 0.4–0.6, n ≈ 1.

### Practical notes

- Cap erosion per step; a little goes a long way (mewo2).
- Erosion only removes material, so drop sea level afterwards to restore the
  land/water balance.
- Eroded coastlines shatter into noisy micro-islands; run the majority-filter
  coastline cleanup afterwards.

## 8. Climate, moisture and biome placement

- **Latitude bands**: temperature falls toward poles; classic Earthly zonation —
  wet tropics near equator, subtropical deserts near ±25°, temperate mid-latitude
  rain, polar deserts. Even a flat world benefits from treating one axis as
  latitude.
- **Lapse rate**: temperature drops ~6.5°C per 1000 m of elevation — snowcapped
  peaks in the tropics come free.
- **Orographic precipitation / rain shadows** (the highest-value climate
  effect): pick prevailing wind direction(s); march moisture-bearing air across
  the map. Windward slopes of ranges force air up, cool it, dump rain; leeward
  sides get deserts. Azgaar implements this literally as marching cloud particles
  that lose moisture over land and dump everything when they hit mountains;
  analytic versions sample upwind elevation along the wind vector over a fixed
  window and subtract a shadow term.
- **Continentality**: interiors are drier and more extreme than coasts; distance-
  to-coast (already computed for elevation shaping) is the input.
- **Biome selection**: once temperature + moisture exist, biomes fall out of a
  Whittaker diagram (tundra/taiga/forest/grassland/desert/rainforest axes).
  Minecraft's nearest-in-5D-climate-space matching or Azgaar's moisture/heat
  matrix both work; either beats independent noise thresholds because neighbors
  share climate and transitions are gradual. River corridors and lake edges
  should locally boost moisture (riparian strips).

## 9. Fit to NEAT Xianxia

### Constraints found in the codebase

- `WorldMap::sample(x, y)` is pure, order-independent, deterministic — required
  for replay and parallel use (`decide.rs` samples per agent).
- Worlds are **bounded rectangles**: Classic 3072×1920 up to x100 = 30720×19200.
- `MapSpec.generator_version` already exists (currently 2) — versioning is
  designed-in.
- `XXV2` saves are forward-compatible: unknown chunks skip cleanly, absent chunks
  default-init. **A baked worldgen chunk can be added without breaking old or
  new readers.**
- Gameplay masks exist: homeland ring (habitable, low-qi center), edge drop, qi
  fields growing with distance — these must survive any redesign.

### Sizing a bake step

Storage math for a baked height+flux+moisture grid at 8 world-units/cell:

| Map | Cells | Bytes/cell (class u8 + height u8 + flux u16 + moisture u8 ≈ 5) | zstd-compressed (est.) |
|---|---|---|---|
| Classic 3072×1920 | 384×240 = 92k | ~460 KB | trivial |
| X4 | 768×480 = 368k | ~1.8 MB | trivial |
| X25 | 1920×1200 = 2.3M | ~11.5 MB | a few MB |
| X100 | 3840×2400 = 9.2M | ~46 MB | ~5–15 MB |

All sizes are viable in the zstd save container; erosion/flow compute time for
the largest grid is seconds-to-minutes once per world creation, not per tick.

### Recommended pipeline (hybrid bake + analytic detail)

1. **Plate skeleton (analytic, cheap).** Jittered-lattice plate seeds with
   r = 1/3 hashing; per-plate type and drift from hash. This replaces the
   circular homeland/edge mask as the continent-scale organizer — though the
   homeland gameplay ring should be re-applied afterwards as a separate explicit
   mask on top (it's a design constraint, not geology).
2. **Bake pass at worldgen (deterministic, single-threaded or chunked with fixed
   reduction order):**
   a. Sample analytic plate-informed base height on the grid (domain-warped
      ridged fbm masked by convergent-margin weights for ranges, continentalness
      spline for shelf/interior, distance-to-coast shaping).
   b. Priority-Flood +ε depression fill (Barnes 2014, ~100 lines).
   c. Descending-order flux accumulation with precipitation field (constant or
      simple orographic model); keep real depressions below evaporation as lakes.
   d. Stream-power erosion iterations + thermal talus relaxation; adjust sea
      level; coastline majority-filter cleanup.
   e. Extract river network (flux threshold), Strahler orders, widths; store as
      cell-polylines in the bake.
3. **Store in save** as a new `terrain` XXV2 chunk (versioned, zstd): grids +
   river table. `sample()` becomes bilinear interpolation of the baked grid plus
   analytic high-frequency detail noise layered on top (keeps sub-cell
   resolution infinite for rendering, exactly how Minecraft stitches baked
   coarse climate noise with detail).
4. **Biomes**: moisture = orographic model + riparian boost near stored rivers;
   temperature = latitude-ish axis + lapse rate; Whittaker-style classification
   with the existing catalog TerrainIds. Qi overlays stay independent (they're
   metaphysics, not climate) but can be spicier: qi vents at subduction zones and
   mountain ranges is very xianxia-appropriate.
5. **Fallback**: if baking is too invasive for a first step, the analytic-only
   subset still delivers a large win: domain-warped plate-margin mountain ranges
   + continentalness/erosion multi-noise + Minecraft-style climate-coherent
   biomes, keeping noise-ribbon rivers as a known-fake placeholder. This is a
   pure `map.rs` change behind `generator_version = 3`, fully replay-compatible
   for old saves.

### Determinism notes

- Keep using f32 arithmetic with fixed operation order (as now); avoid threading
  reductions with nondeterministic ordering during the bake — or use fixed-order
  accumulation. Drop-in replacements like fastnoise-lite (f32) are deterministic
  across platforms for integer-heavy noise but validate cross-platform replay
  before adopting transcendental-heavy transforms.
- The bake runs once at world creation inside the runner, so the sim loop never
  pays for it; sampling stays nanoseconds-cheap for agents.

## 10. Rust implementation notes

- **fastnoise-lite** (crates.io, v1.1.x, MIT): OpenSimplex2, cellular/Worley,
  built-in domain warp, FBm/Ridged/PingPong fractal types, `f32`/`f64`,
  `no_std`-capable. The pragmatic noise upgrade: better isotropy than the current
  hand-rolled value noise, plus free cellular noise for plate distance fields.
- **noise** crate: alternative with composable NoiseFn graph (terrace, curves,
  ridged multifractal built-in); heavier and slower but expressive.
- **noise-functions** crate: lightweight modern option with OpenSimplex2s and
  composeable transforms (`translate_xy` warping built in).
- Hand-rolled value noise is fine to keep for the bake inputs — since bake output
  is stored, noise-library determinism across platforms only matters for any
  residual analytic detail layer. Prefer integer-hash lattice noise (like the
  existing `hash2`) for anything analytic; it is bit-exact portable by
  construction.
- Priority-Flood needs a binary heap (`std::collections::BinaryHeap` suffices);
  use ordered-f32 wrappers or integer-scaled heights to keep ordering total and
  deterministic.

## 11. Bibliography

Foundational reading, in recommended order:

1. Martin O'Leary — *Generating fantasy maps* (mewo2.com/notes/terrain,
   archived): primitives+erosion pipeline, Planchon-Darboux, flux erosion,
   coastline cleanup. Best single read; interactive demos.
2. Amit Patel — *Polygonal Map Generation for Games* (redblobgames, 2010/2025)
   and the mapgen4 blog series (simblob.blogspot.com, 2018): noise→shapes→
   distance-fields inversion, dual-mesh rivers as binary trees.
3. Davis — *Plate-Local River Generation* (arXiv:2610.00301, 2026): analytic
   tectonic plate fields, lazy per-plate downhill river caching, monotone river
   height refitting. Directly matches our sampling architecture; C++ reference
   implementation on GitHub (Davismk3/plate-local-river-generation).
4. Azgaar — *River systems* and *Confluences* (azgaar.wordpress.com, 2017) plus
   Fantasy-Map-Generator source: cloud-marching precipitation, lakes with
   outlets, flux-based widths, heightmap template algebra.
5. Barnes et al. 2014 — *Priority-Flood* depression filling (richdem); optimal
   hydrologic conditioning.
6. Beyer 2015 / SebLague — particle hydraulic erosion; reference parameter set
   and brush precomputation (github.com/SebLague/Hydraulic-Erosion).
7. Cortial et al. 2019 — *Procedural Tectonic Planets* (Computer Graphics
   Forum): full plate simulation with subduction/collision landforms.
8. SecondSystem — *Plate Tectonics 1–3* (second-system.de, 2022): flood-fill
   plates on sphere meshes, crust typing, velocities.
9. Nick McDonald — *Clustered Convection* (nickmcd.me, 2020): deformable point-
   cloud plates; GPU-heavy but conceptually rich.
10. Íñigo Quílez — domain warping and noise-derivative articles
    (iquilezles.org): warped fbm, slope-damped eroded fbm.
11. Minecraft wiki / "Minecraft terrain generation in a nutshell" (Höglund):
    continentalness/erosion/weirdness multi-noise and spline shaping.
12. Musgrave et al. 1989 — thermal erosion/talus original formulation;
    MIT *Realtime Procedural Terrain Generation* (web.mit.edu/cesium/Public/terrain.pdf)
    for implementation detail.
13. tectonics.js (davidson16807.github.io) — random-axis-split crust generation
    and Earth-like hypsography notes.
