# Salient: rules and architecture

This is the build contract. It turns the notes in `~/Notes/StrategyGame` and
April's follow-up decisions into precise rules. Numbers are starting points
for tuning and live in one file, `crates/sim/src/balance.rs`.

Items marked **[April]** were decided explicitly. Change the others when
play-testing shows a better answer, and update this file in the same change.

## 1. Principles

- Single-player against AI nations **[April]**. The AI must be good enough to be fun.
- The simulation is deterministic: same seed, settings and commands give the
  same match. No wall-clock time, no hash-map iteration order, no threads
  affecting results. This makes replays, tests and tuning possible.
- Player and AI act only through `Command`. The AI gets no hidden bonuses or
  information. Difficulty changes how well it plays.
- 10 simulation ticks per second at 1x. The player can pause or run at 1x, 2x, 4x.
- Native executable. Plotting-table look: poles and counters, never models of
  soldiers or tanks. Borders are the main character.

## 2. Map

| Size | Cells | Nations (default) |
| --- | --- | --- |
| Small | 640 x 400 | 12 |
| Medium | 960 x 600 | 22 |
| Large (default) | 1280 x 800 | 32 |

Maximum 60 nations. Every map comes from a `u64` seed and a setting. A random
seed is chosen when none is given, and is always shown so a map can be shared.

- **Taiga**: mountains, plains, dense forest patches, common rivers and seas.
- **Desert**: dunes, flat sandstone pockets, scarce vegetation, a rare small
  lake. No rivers. Seas common.
- **Tundra**: very flat with small hills, green and reddish grass, snow
  pockets. Rivers mostly frozen (frozen river = land in every rule), a few
  unfrozen ones reaching the sea.

Generation guarantees: 45-75% of cells are land; no land components under 60
cells; no water components under 40 cells; rivers run downhill to a sea or lake; spawn
points sit on land, well separated, each with enough nearby land to expand;
at least 70% of land is in components holding a spawn. Most maps also have
several **islands without a spawn [April]**, from small to mid-sized, off coasts
that more than one nation can reach, as early objectives for boats.

Terrain effects on capture speed / attacker losses: plains and grass 1.0/1.0,
sand 0.9/1.0, forest 0.75/1.2, hills 0.75/1.2, mountains 0.45/1.5,
snow 0.85/1.1, ice (frozen river) 0.8/1.2.

Water belongs to nobody, ever.

## 3. Nation stats

- **Gold / storage.** Income is automatic, including a small base income.
  Storage caps gold; income above the cap is lost. Storage should be generous
  enough not to block normal progress, but stop a tiny nation hoarding.
- **Troops / population.** Population is a **cap [April]**, not a live
  quantity. It comes from land and buildings, mostly cities.
- **Availability** (50% to 100%) is the share of the population cap that may
  be troops. Bases raise it. `max_troops = population * availability`.
- **Replenishment** adds troops towards `max_troops`: quick at mid level, slow
  when nearly empty or nearly full. Bases and hospitals raise it. The notes'
  "population regrowth" is folded into this rate because population is a cap.
- Troops above `max_troops` (after losing land) drain away gradually.

## 4. Commitment slider [April]

One slider per nation, 1% to 100%, adjustable at any time, used for **both**
attack and defence. At 70% a nation is willing to lose 70% of its troops and
keeps the other 30% intact.

- `baseline`: the troop count when the nation went from peace to war. It rises
  if replenishment takes troops above it. It clears after 5 s with no fighting.
- `reserve = (1 - slider) * baseline`. Fighting never takes troops below it.
- `committed = max(0, troops - reserve)`, shared between all active fronts,
  offensive and defensive, by the number of contested border cells (weighted,
  so that every front receives something).
- When the committed pool is empty, that nation's attacks stop, and its land
  falls with only token resistance. The reserve survives, so 100% holds ground
  at the risk of being left with nothing.

## 5. Territory, expansion and war

- Each nation picks a spawn and starts with a small disc of land.
- **Expansion into neutral land is automatic**: cheap, fast, uneven at the
  edges, stops at other nations, water and wasteland. Speed scales with border
  length and is slowed by terrain.
- **Invasion is explicit.** An attack order opens a front along the whole
  shared border. It may be cancelled.
- Front resolution per tick compares committed troops per contested border
  cell, with terrain, outposts and the surround bonus applied. The attacker
  advances in proportion to its superiority; both sides lose troops, the
  weaker proportionally more. Attacks in both directions net out.
- A front that captures nothing for 8 s **settles**: the attack ends and needs
  a new order. The interface announces it.
- **Capture order** should look like a swarm: ragged, organic fronts with
  tongues and salients, not a uniform offset. Prefer cells with more captured
  neighbours, plus seeded noise. Small cut-off pockets collapse quickly.
- **Surrounded**: if every non-owned neighbour of a nation's border cells is
  the same enemy nation's land, that enemy gets +80% attack strength against
  it. Any contact with water or the map
  edge prevents it.
- **Supply**: during war, land that is cut off from its nation's largest territory and
  from any port or city of its own defends at 50%. A deep, narrow salient is
  therefore worth pinching off.
- **Pace**: being attacked must leave time to react. An equal nation at the
  default slider, attacked by one at 75%, should hold for 2 to 3 minutes and
  be able to turn it by raising its slider. A clearly weaker one (half the
  troops) falls in 45 to 90 s. An attack needs a clear edge to move at all.
- Replenishment is reduced during war, so winning also costs something.
- **Comeback**: defending against a nation with more than 2x the land gives up
  to +50% defence. Everyone is alerted when a nation reaches 60% of the land.
- **Homeland**: ground near a nation's starting place is much slower and dearer
  to take, so nations are pushed back quickly but finished slowly. The pace
  targets above are for the open front. The interface marks and names it.
- A nation with no land is eliminated. Its conqueror takes part of its gold.

**Victory**: at least 80% of all land, counting wasteland in the total, and
more troops than all other living nations combined. Holding the last living
nation also wins. The player may keep watching after defeat.

## 6. Buildings

Placed on owned, non-wasteland land for gold, after a short build time.
Buildings of any nation need minimum spacing (5 cells). Ports need a coast on
a sea or navigable river within 2 cells. Upgrade cost **rises with each
level**, with no level limit. Build cost of a type also rises with the number
owned.

**Clusters**: three of the same type within 14 cells of each other make a
cluster: +50%, once, without stacking for more members.

| Building | Main effect | Upgrade | Cluster of three |
| --- | --- | --- | --- |
| Factory | Gold income | More income | Industrial complex: +50% income |
| Port | Sea trade | More boats | Allows warships |
| Market | Land trade, cheap, weaker | More traders | +50% throughput for nearby markets |
| Bank | Storage | More storage | None |
| City | Population | More population | Metropolis: +50% for nearby cities |
| Base | Availability, replenishment | Replenishment | None |
| Hospital | Replenishment | Replenishment | None |
| Outpost | +defence in a radius | Three levels, see section 17 | Allows tanks |
| Silo | Missiles | More range | Allows nukes and MIRVs |

Every exploration building also adds a little to both income and storage, and
every populational building adds a little to population, availability and
replenishment. "Treasury" in the notes is the bank.

**Capture**: a building changes hands with its cell and loses one level; at
level 1 it survives with a 50% chance. A captured bank also transfers part of
the loser's gold.

## 7. Units and strikes

- **Tanks**: bought at an outpost cluster, at most 5 per nation, no upgrades.
  Moved by order on land. Damage nearby enemy tanks, outposts and territory.
  Struck land becomes neutral.
- **Warships**: bought at a port cluster, at most 5 per nation, no upgrades.
  Moved by order, staying near a coast. Attack enemy trade boats, troop boats and
  warships, and turn enemy coast neutral.
- Both have health, repair slowly at home, and are bought again when lost.
- **Expedition boats [April]**: a nation with at least one finished port can
  send troops by sea; without a port it cannot. One boat type does both jobs:
  - on **neutral** shore it lands a colony, which then expands by itself
    under the normal neutral-land rules;
  - on **another nation's** shore it opens a beachhead attack.
  - The player picks a shore and the boat leaves from the best-placed own port.
    It carries part of the troops the slider allows, follows a water path
    within the port's connected water, and can be sunk by warships.
  - Each port supports a small number of boats at sea; upgrades raise it.
  - If the shore changed hands on the way, the landing fights whoever holds
    it. If it now belongs to the sender or an ally, the troops return home.
  - Boats cost troops, not gold, so the port is the real investment. A first
    port must be affordable early, soon after the first frontiers form.
- **Islands** are the early objective this creates: unclaimed land, port sites
  and longer trade routes. Several nations should race for the same ones.
- **Missile**: any silo, limited by range and reload. Leaves *wasteland*.
- **Nuke**: silo cluster, expensive, large radius. Leaves *nuclear wasteland*
  and kills troops in proportion to land hit.
- **Wasteland** must be invaded by order and is slow to clear; buildings are
  not allowed until it has been cleared. **Nuclear wasteland** is slower and kills
  the troops that enter. Both fade over several minutes.
- Strikes can target land, buildings, tanks or warships. The holder of the
  target gets a warning. Missiles also kill some troops.
- Outposts shoot at hostile tanks in reach.
- **MIRV [April]**: the all-in option. Needs a silo cluster and a very large
  bank. It splits over the target nation and carpets its land with nuclear
  warheads, leaving it crippled.
  - Price: the greater of a very high fixed floor and 90% of the launcher's
    gold storage cap, so it always drains nearly everything saved, however
    rich the nation is. The floor keeps it out of reach until late in a match.
  - The launching silos are spent: long reload for the whole cluster.
  - Launch is announced to everyone with a visible flight time. AI nations
    treat the launcher as a threat and may take advantage of its empty purse.
  - It weakens a nation; it does not hand over the land. The launcher still
    has to win what is left, against anyone else who wants it.
  - The interface asks for confirmation and shows the gold left afterwards.

## 8. Diplomacy and trade

- Any number of pairwise alliances and trade bans. No blocs.
- Alliances are offered and accepted, last 5 minutes, and may be renewed.
- Allies cannot be attacked by accident: the interface asks first.
- **Leaving** takes 30 s notice and has no penalty.
- **Attacking an ally**, including with units or strikes, ends the alliance at
  once and marks the attacker a **traitor** for 90 s: -50% trade income, and
  AI nations trust it less for longer.
- Trade: ports send boats, and markets send traders, to partners' ports and
  markets. On arrival both sides earn gold, more for longer routes, and +50%
  between allies. Bans stop new trade both ways. Boats and traders already en
  route complete their trip. Land traders need a land path.
- An attack between two nations suspends their mutual trade.

## 9. AI

No bonuses. Each nation has a personality (expansionist, merchant, defender,
opportunist) that weights a shared utility model, and thinks at staggered
intervals. Difficulty (Easy, Normal, Hard) changes thinking interval, noise in
estimates and which tactics are available.

A good opponent:

- expands well, spends rather than sitting at its storage cap, balances
  income against population and builds clusters on purpose;
- picks targets by strength, exposure, value and border length; attacks
  nations already at war or with spent troops, and avoids even fights;
- sets the slider for the situation, and keeps enough back for its neighbours;
- reacts to an invasion: raises commitment, builds outposts, asks for help;
- allies with strong neighbours, honours alliances mostly, betrays rarely and
  for a visible reason, remembers betrayals;
- gangs up on a runaway leader from about 45% of the land;
- builds an early port when islands are in reach and races rivals for them;
- uses boats, tanks, warships and missiles when they help, and a MIRV only as
  a deliberate gamble, usually against a runaway leader;
- makes legible choices: a player should be able to guess why it acted.

## 10. Architecture

```
crates/sim      salient-sim: no dependencies, no GPU, no I/O
  rng           deterministic generator
  map           Map, Terrain, Setting, generation, spawns
  balance       every tuning constant
  state         World, Nation and read-only queries
  command       Command and validation
  event         Event, produced by each tick
  systems       territory, combat, economy, buildings, units, trade,
                diplomacy, victory (one file each)
  ai            decisions: reads &World, returns Vec<Command>
src             salient: the application
  render        terrain, territory, borders, markers (game-owned wgpu passes)
  ui            Atomos interface
  game          match session: ticking, speed, camera, selection, input
  cli           --capture, simulate and other headless tools
vendor/atomic   engine snapshot, unmodified
```

### Shared types

The simulation and renderer are built in parallel against these signatures.

```rust
// salient_sim::map
pub enum Setting { Taiga, Desert, Tundra }
#[repr(u8)]
pub enum Terrain { DeepWater, ShallowWater, River, Plains, RedGrass, Sand,
                   Sandstone, Forest, Hills, Mountain, Snow, Ice }
impl Terrain { pub fn is_water(self) -> bool }
pub struct MapConfig { pub width: u32, pub height: u32, pub seed: u64,
                       pub setting: Setting, pub nations: usize }
pub struct Map {
    pub width: u32, pub height: u32, pub seed: u64, pub setting: Setting,
    pub terrain: Vec<Terrain>,   // row-major, y * width + x
    pub elevation: Vec<f32>,     // sea level 0.0, land up to 1.0, water < 0
    pub spawns: Vec<[u32; 2]>,   // map cells
    pub land_cells: u32,
}
impl Map { pub fn generate(config: &MapConfig) -> Map;
           pub fn index(&self, x: u32, y: u32) -> usize; }

// salient_sim::state
pub type NationId = u8;          // 0 = nobody, 1..=60 = nations
#[repr(u8)] pub enum Waste { None, Wasteland, Nuclear }
pub struct World { /* map, owner: Vec<NationId>, waste: Vec<Waste>, nations,
                      buildings, units, attacks, tick ... */ }
impl World {
    pub fn new(map: Map, config: MatchConfig) -> World;
    pub fn step(&mut self, commands: &[(NationId, Command)]);
    pub fn events(&self) -> &[Event];         // from the last step
    pub fn changed_cells(&self) -> &[u32];    // owner or waste changed last step
}
```

### Performance budgets (Large map, 32 nations, release build)

- Map generation under 2 s. Simulation step under 4 ms average, 12 ms worst,
  AI included. Work per tick follows borders and changes, never the full grid;
  full scans run rarely or spread over ticks.
- Rendering at 60 fps at 1080p on an integrated GPU, with headroom on a
  discrete one. Upload only changed texture regions.

## 11. Rendering

- World units: one cell = 1 unit, map centred on the origin, Y up.
- **Terrain**: chunked height mesh with levels of detail, cartoon-realistic
  shading, texture detail and small instanced vegetation that appear when
  zooming in. Zoomed out it reads as a printed geography map on the table.
- **Territory**: owner texture tints the terrain with nation colours; waste
  has its own look. Terrain stays readable underneath.
- **Borders**: smoothed contour lines traced from the owner grid and draped on
  the terrain. Dashes alternate the two nations' colours along the line; allied borders are
  continuous. Coasts get a thin line.
- **War**: no soldiers. A fading heat value on recently captured and contested
  cells drives swarm-like motion, embers and pushing dashes at active fronts.
- **Markers**: round or square base, pole and sign plate with a flat icon in
  the nation's colours, with level pips. Same family for buildings, tanks and
  warships; boats and traders are small counters. Constant-ish size on screen.
- **Labels**: nation name, troops and status icons over the territory's visual
  centre, sized by territory, fading when they would clutter.
- Missiles draw an arc and leave a mark. Icons are drawn in code or committed
  as original assets.

## 12. Interface

Drag pans, wheel zooms towards the pointer, click selects.

**Character [April].** The interface must have a personality of its own. It is
the staff officers' equipment around the plotting table, not an app overlay.

- Physical things with a job: typed and stamped paper dossiers, ledger strips
  for gold and troops, a brass throw lever for commitment, counters in a
  wooden tray for buildings, a teleprinter tape for events, pinned
  telegrams for alliance offers, index tabs, wax-pencil ticks, rubber stamps
  for states such as TRAITOR, ALLIED and EMBARGO, a guarded red key for MIRVs.
- Material and wear: paper grain, ink bleed, uneven stamps, brass edges, real
  shadows. Slight rotation and overlap where it does not hurt reading.
- Type: a period mix of stencil or condensed headings, typewriter body text
  and clear tabular figures. Fonts must be licensed for redistribution.
- Motion with weight: levers catch, stamps land, paper slides, tape feeds.
- Wording in a dry staff-room voice, short and always clear.
- Ruled out: flat rounded cards, glass blur, pill buttons, thin grey
  sans-serif minimalism, generic Material styling, default dark dashboards,
  gradient accents, emoji and stock icon sets.
- Character never costs legibility: numbers read at a glance, controls look
  usable, disabled actions explain themselves, contrast holds at every size.

- **Start**: setting, size, nations, difficulty, seed; then pick a spawn pole.
- **Match**: gold `CURRENT/MAX`, troops `CURRENT/MAX`, land share, commitment
  slider, build bar with costs, leaderboard, event feed, speed controls,
  minimap.
- **Selecting** a nation offers attack, boat, alliance, trade ban and strikes;
  a building offers upgrade and details; a unit offers orders. Disabled actions
  say why.
- **End**: victory or defeat, statistics and a sped-up replay of borders.

## 13. Sound [April]

The game is mostly silent. The player stands in the map room: zoomed out, only
the table is heard; leaning in, the place itself. Silence makes events count.

**Ambience follows zoom.** Layers mix by what is under the camera and fade over
1 to 2 s as it moves.

- Whole map: silence. Mid zoom: silence, except a low distant rumble near an active front.
- Close, by terrain: taiga (wind in pines, sparse birds), desert (dry wind,
  hissing sand), tundra (thin wind, creaking ice by frozen rivers), rivers,
  coasts (waves, gulls).
- Close, by building: faint life, such as factory hum, harbour bell, market murmur.
- Wasteland: almost nothing. Nuclear wasteland: a sparse Geiger crackle.

**Events are objects in the room.**

| Event | Sound |
| --- | --- |
| Building placed / finished | Wooden counter set down / small brass tick |
| Player attacks | Stamp, then a short snare tap |
| Player is attacked | Field telephone ringing, unmistakable |
| Losing land fast, committed pool exhausted | The telephone, more insistent |
| Alliance offered / made | Telegram bell / wax seal and paper |
| Betrayal involving the player | Paper tearing, then a heavy stamp |
| Player's boat lands | Distant ship's horn |
| Missile or nuke heading for the player | Hand-cranked siren |
| MIRV launched by anyone | All other sound cuts out, one low tone, then the impacts |
| Nation eliminated | Its counter knocked over |
| A nation nears victory | A single low bell |
| Victory / defeat | Short brass phrase / the room lamp clicking off |

**Rules**

- Only events involving the player sound, except MIRVs, eliminations and a
  nation nearing victory.
- Repeats merge: trade arrivals are silent, and several fronts opening
  together make one call. Limit simultaneous voices; alarms take priority.
- Off-screen events are muffled and panned towards their direction.
- The interface has only small physical sounds: lever ratchet, brass keys, paper.
- **No music during a match.**
- Separate volumes for ambience, events and alarms, plus mute. Pausing fades
  ambience out. At 2x and 4x, sounds keep their pitch and merge more.
- Sound is never the only signal: everything audible is also shown.

**Sources.** Freely licensed recordings for nature and physical objects;
generated in code for the siren, rumble, Geiger crackle, low tone and similar.
Every recording needs a licence that allows redistribution, kept with its
source in `assets/sounds`, and April's approval before download.

**Architecture.** Sound lives in the application, driven by simulation events
and the camera, and never affects the simulation. Mixing decisions (which
layers, how loud, what merges) are plain functions with tests, separate from
playback. The game runs normally with no audio device. Playback needs a small
Rust audio crate, since Atomic has none.

## 14. Play-test decisions, first match [April]

These come from April's first full match and **override earlier sections** where
they differ. Fold each into its section once it is built.

**Wars have stakes.** Troop counts must visibly fall in every war, for both
sides, and recover afterwards.
- Losses from fighting clearly outweigh replenishment during war. Hospitals and
  bases shorten recovery afterwards; they cannot make an army immortal.
- A decisive war against a peer costs the winner about 25 to 40% of its army
  and the loser most of its committed troops. A won war leaves a window in
  which a third nation can strike.

**A clear advantage wins, visibly.**
- With no special ground, 1.25x committed strength advances steadily, 1.5x
  wins, 2x overruns. Winning a front builds momentum; it does not stall at the
  same odds that started it.
- No invisible walls. Homeland and outpost effects shrink to what a player can
  feel and plan for (homeland about 2x, outpost about 2x, not multiplied
  together), and the comeback bonus is at most +20%.
- Destroying a city or base also kills the troops it housed. Destroying an outpost opens
  the front there at once. Missiles then push are a reliable combination.
- Mid-game peers can be broken without a MIRV: second fronts, tanks,
  missiles and allies each measurably turn an even fight.
- The interface explains any front: both committed forces, every modifier by
  name, the current verdict, losses so far, and why it has stalled.

**The opening is calm, not slow.** Expansion into neutral land keeps the speed it
had in the first play-test. What changes is the AI: early on it expands, builds,
trades, allies and races for islands instead of going to war.
- While neutral land is still in reach, and for the first few minutes, AI
  nations almost never attack. Aggression then ramps up gradually.
- Exceptions are few and have a visible reason: an opportunist beside a badly
  exposed neighbour, a nation boxed in with no land left, or an answer to an
  attack. The same restraint applies towards the player.
- Alive of 32: at least 28 at minute 6, about 22 at 10, about 12 at 20, still
  ending between 30 and 45.

**Population is predictable.** No hidden ceiling. Each city level adds a stated,
undiminished amount; rising prices are the only brake. The interface shows what a
city or upgrade will add, and where the current cap comes from (land, cities,
clusters, availability).

**Wasteland clears fast.** A missile crater in about 5 s, a nuke in 15 to 20 s,
a whole MIRV field in 30 to 45 s, for a nation working on it with a healthy
army. Nuclear ground still costs troops.

**Tanks are a spearhead.**
- Around a tank (a visible radius of about 18 cells) its nation takes ground much
  faster and cheaper, and outposts and homeland count for little. On its own land the
  same radius holds much harder. So a tank protects or attacks what it stands by.
- Ordering a tank onto an enemy target drives it there and pulls the front
  towards it. If there is no war yet, the interface asks, and the order starts one.
- A tank always does something visible and never sits idle silently: it says
  what it is doing or why it cannot.

**Warships from one port.** One port of level 2 can launch warships, with a limit of
2 per nation. A cluster of three ports raises the limit to 5. They patrol their coast
by themselves until given orders, and AI nations with ports use them.

**AI nations sign treaties.** They hold up to three alliances, fewer late on. A
nation that is losing, invaded or worried accepts readily, including peace with
its invader. A refusal gives a short reason, and the dossier shows beforehand how a nation
feels about an offer and why.

**Reading the table.**
- Clusters: linked buildings are visibly tied together. While placing or
  selecting a building, the map shows the reach of others of its kind, which would
  join, and progress such as "2 of 3" or "completes an industrial complex".
  The cluster radius grows to 18 cells.
- Units never look like buildings: bigger, a different silhouette, always drawn above
  signs, with their radius, orders and health readable, and a roster on screen
  that jumps to each one.

## 15. Flak Tower [April]

A building that shoots down incoming strikes to protect what matters.

| Level | Missile stopped | Nuke stopped | MIRV |
|---|---|---|---|
| 1 | 75% | never | never |
| 2 | 90% | 25% | never |
| 3 | 100% | 75% | never |

- No cluster. The areas of a nation's towers merge into one, shown as a single
  outline when a tower is selected.
- Chances never add up or combine: a strike is rolled for once, by the best
  tower whose area it threatens.
- Details chosen by us: radius 24 cells at every level; first price 1,500 gold,
  rising like other buildings; about 12 s to build. A tower engages a strike whose blast would
  touch its owner's ground inside the area, so aiming just outside is no way
  round it. It ignores strikes by its owner and the owner's allies. A stopped strike bursts
  in the air: no damage, no wasteland, and the attacker's gold is spent.
- The strike preview shows the attacker the chance of being stopped.

## 16. Play-test decisions, second build [April]

These override earlier sections where they differ.

**Missiles are a staple, not a rarity.** Once silos stand, missiles fly in every
serious war, and air defence matters because of it.
- A lone silo reloads a missile in 45 s, and never takes more than a minute.
- Silos close together (cluster radius) reload faster: 45 s divided by
  1 + 0.25 for each other working silo in reach, counting four at most. That is
  45, 36, 30, 26 and 22 s for one to five silos. Nukes (90 s alone) speed up by
  the same rule. A MIRV still spends the whole cluster for 300 s.
- A missile costs 2,200 gold instead of 1,800.
- AI nations fire as part of an attack, keep firing while it lasts, try to
  overwhelm weak air defence, and build Flak Towers in answer.

**Prices let everyone keep building.** The next level of a kind costs the first
price times 1 + 0.35 n, in a straight line instead of a square.

**Prices follow your size.** A nation smaller than it once was, or smaller than
the average living nation, builds and upgrades cheaper: the price is multiplied
by its land over the larger of those two, never below one half. It applies to
buildings, not to units or strikes. The interface names the discount and why.

**Danger is impossible to miss.**
- Every front where the player is being invaded carries a large warning sign on
  the map, naming the invader, in their colour, pointing the way they push. The
  attacked stretch of border is marked too.
- Every strike bound for the player's land shows where it will hit, at the true
  blast size, with the weapon, the sender and a countdown. The missile and its
  path are easy to follow at any zoom.
- When the place is off screen, a sign at that edge of the screen points to it,
  and a click goes there. The pocket map shows both.

## 17. Play-test decisions, third build [April]

These override earlier sections where they differ.

**Opponents have a person's attention.** The trouble was never what the AI does but
that it does it everywhere at once, at once.
- Four levels: Easy, Normal, Hard, Brutal. Hard is the old Normal and Brutal the old
  Hard, both unchanged. Normal is new and the default; Easy sits below it.
- On Easy and Normal a nation attends to few things at a time. Each thought looks at the
  most pressing matter and at most one or two others; the rest wait their turn.
- It has a limited number of orders per minute, with a small reserve for emergencies.
- It notices things late: an invasion after some seconds, varying, and later still when it is
  already busy elsewhere. Several events at once are noticed one after another.
- They do not all pile on: at most two attackers on one victim on Normal and one on Easy, new
  wars on it at least 50 s apart, whoever it is. The runaway leader is fair game, and the
  limit ends after 18 minutes.
- Orders, prices and income are the same for everyone at every level.

**Outposts have three levels.** An outpost is worth building up where the enemy will come.

| Level | Reach (cells) | Off their odds | Time to take ground | Tank hits to destroy | Damage to tanks /s |
|---|---|---|---|---|---|
| 1 | 16 | 1.75 | x2.0 | 4 | 3 |
| 2 | 18 | 2.25 | x2.5 | 6 | 5 |
| 3 | 20 | 2.75 | x3.0 | 8 | 7 |

- Where outposts overlap the best one counts; they never add up.
- One missile or nuke that hits it destroys an outpost of any level. Softening a front with
  strikes before invading is meant to work, and a Flak Tower is the answer to it.
- While an upgrade is under way the outpost keeps its present level. Three outposts
  together still allow tanks, at any level.

**Land has to be held to be defended.** A far bigger army somewhere else does not
protect an empty corner.
- Ground is *held* within reach of something its owner has there: any working building
  (an outpost over its own reach, others 14 cells), one of its tanks, or its homeland.
- A connected patch of a nation's unheld ground, or a cut-off piece of land with nothing in it, is
  a **pocket** if it is small: at most 10% of that nation's land [April].
- A pocket falls to any neighbour that attacks it, whatever the two armies weigh: quickly,
  for a token price, and with next to no losses on either side. Terrain still slows it.
- Large empty regions are not pockets: there the army still counts. So a nation
  cannot be peeled away for nothing, one strip after another.
- **Seize** is an order of its own, for one pocket: it takes that ground and stops at its edge,
  without opening the rest of the front. It is still an act of war, so the owner may answer. A
  full attack on the nation takes the pockets it touches as well.
- A nation loses at most a tenth of its land this way, to all comers together; that
  allowance grows back over five minutes.
- The owner keeps a pocket by building in it, parking a tank there or taking it back.
- The map shows which ground is a pocket before the order is given, and warns us of ours.

**Tanks and ships are ordered like pieces on a table.**
- Left click only ever picks things up or opens a file. Right click sends what is picked
  up. Dragging one of our units also sends it where it is dropped.
- Our own units come first under the pointer. Another nation's unit is picked only
  when nothing of ours is near. With our unit in hand, right click on an
  enemy unit, building or ground means "go for that".
- Our units carry the number they have in the roster, and stand out from
  everyone else's, which are drawn smaller and quieter.
- Several can be picked up together (shift click, or ALL TANKS on the roster).
- An order leaves a numbered flag at its destination until the unit arrives.

**The map comes first.** Every sign must earn its place at 1920x1080 and 100% scaling.
- The interface is no longer blown up on a 1080p screen, and its size can be chosen.
- A warning is loud when it begins, then settles: after a few seconds a board
  becomes a small pennant with the arrow, and grows again when pointed at or when
  the danger gets worse. Each danger is told loudly in one place, not in five.
- Cluster names and "2/3" counts appear only for what is being placed, selected or
  pointed at.
- Signs, models and traders are smaller, and what does not matter at this zoom or
  is not ours fades back. Defences (outposts, Flak Towers, silos) of a nation we
  are fighting, or are aiming at, stay readable.

## 18. Later

Grease-pencil attack arrows shared with allies, river thaw cycles, sandstorms,
saved games.
