# Salient

A native strategy game in which nations expand across a 3D-terrain map styled
as a WWII plotting table: single player against computer nations.

## Run

    cargo run --release

Draw up a map (theatre, size, nations, difficulty, map number), click a spawn
pole to choose where to start, and Begin. After the match there is a report, a
fast replay of the borders, and the way back to the start.

## Controls

| Input | Does |
|---|---|
| Left drag, W A S D, arrows | Pan |
| Wheel | Zoom; on the lever, change commitment |
| Left click | Open the file on a nation, building, boat, unit or ground |
| Left click with a unit picked out | Send it there (click another unit or our building to pick that instead) |
| Right click, Esc | Put down what is in hand; Esc then closes the file, then opens the menu |
| Space, `,` `.` | Pause, slower, faster |
| `[` `]` | Commitment (also drag the lever) |
| 1 to 9, 0 | Take a building from the tray (0 is the Flak Tower); Shift-click places several |
| A, X | Attack, call off |
| B, R | Send an expedition, recall it |
| F, T | Alliance, trade ban |
| U, Del | Upgrade, demolish |
| Y, G | Buy a tank or warship, march it |
| M, N | Missile, nuke (the MIRV is behind the red key in a file) |
| C | Clear wasteland |
| Home | Find our nation |
| Enter | Draw the map, or begin |

The signals tape, the order of battle, the roster of units and the minimap can be
clicked, as can the troops row of the ledger, which opens the breakdown of the
army's cap.

## Reading the table

- **Clusters.** Three of a kind standing together work as one: factories
  (+50% income), cities and markets (+50% to their neighbours of the same kind),
  ports (a naval yard), outposts (tanks) and silos (nukes and MIRVs). Banks,
  bases and hospitals gain nothing by it. Each completed cluster stands on one
  painted patch in its kind's colour, with a badge beside it such as
  "3 factories +50%" (from far off, just the count). A pair still short of three
  is marked "2/3". With a building in hand everything of another kind stands
  back and the ground is washed: striped pale where it would join others, green
  where it would complete or extend a cluster, bare where it cannot be built or
  would count for nothing. Cords run from the pointer to what it would join, and
  the particulars are docked above the tray.
- **Invasions.** A new invasion is loud: a striped board with the invader's
  name and an arrow in their colour pointing the way they push, over a hazard
  line along the attacked border, a tall UNDER ATTACK plate and painted screen
  edges. After six seconds it settles to a small flag with its arrow, a thinner
  line and a slim strip; point at the flag to have the board back. It shouts
  again if we lose a tenth of our land since, or the front reaches our home
  ground. Signs take whatever part of the border is in view; only when none is
  does one at the screen's edge point to it. Click a sign, or UNDER ATTACK
  (again for the next front), to go there.
- **Incoming.** A strike that threatens our works shows its true blast, a ring
  closing as the time runs out, the missile and the last stretch of its course,
  and a card with sender, countdown and flak chance; strikes close together
  share a card. A missile that will hit nothing of ours is only circled. The
  pocket map flashes both.
- **Staying out of the way.** SIGNALS fades old lines and leaves out what a flag
  or card is already saying, a staff note folds to its title while there is
  danger, and names of nations that are neither neighbours, enemies nor allies
  are small and faint. The interface size (small, normal, large) is chosen on the
  start screen or the pause menu.
- **Missiles** cost 2,200 and a lone silo reloads one in 45 s; silos close
  together reload faster, to 22 s for five.
- **Prices** rise in a straight line with each level of a kind, and fall (to half
  at most) for a nation that has lost ground or is smaller than most; a stamp
  over the tray says which.
- **Flak Towers.** Shoot down missiles (75%, 90%, 100% by level) and nukes
  (never, 25%, 75%) falling near them; nothing stops a MIRV. Towers do not add
  up: the best in reach rolls once. Holding one, or picking one out, shows the
  merged ground they watch; aiming a strike shows the chance it is stopped.
- **Tanks.** Bought (Y) at an outpost in a cluster. A tank guards our ground
  around it and, sent into another nation, spearheads an attack there.
- **Warships.** Bought (Y) at any one port of level 2; three ports standing
  together raise the limit from two to five. They patrol and fire on enemies in
  reach.
- **Units.** Both are carved table models with a pennant, drawn above
  everything, and listed in the roster with what each is doing. A picked unit
  shows its reach and, at the pointer, what an order there would do; an order
  that means war asks first. A nation's name plate opens its file while a unit
  is picked out.
- **War.** The file on a nation we are fighting is the front report: both
  committed forces, a verdict in words, the pace in cells a second, what helps
  and hinders, the fallen on each side and the ground taken or lost. A nation
  can only give way so fast; when that is what sets the pace the report says
  whether their raised defence holds it, committing more would quicken it, or
  only a second front would (and the same from our side when we are the one
  falling back). The ledger shows troops falling per second, and the tape files
  an after-action note when a front closes.
- **Treaties.** A nation's file says how it would answer an offer, and why. An
  offer to us arrives as a telegram to accept or decline; a refusal of ours is
  answered on the tape with its reason.

Staff notes explain expansion, building, the lever, frontiers, invasion and
islands as each first matters. GOT IT puts one away; the switch at the foot of
the opening order turns them off. A note that would lie over your buildings moves
to the left edge, or folds to a title there (as it does while we are in
danger); click it to read it.

## Sound

Mostly silent. Ambience comes in only close over the ground and follows what is
under the camera; events are objects in the map room (a counter set down, a
stamp, the field telephone, a siren); a MIRV launch cuts everything else.
Volumes for ambience, events and alarms, and mute, are on the start screen and
the pause menu. They, the interface size and the staff-notes switch are kept in
`settings.txt` under
`%APPDATA%\Salient` (`~/.config/Salient` elsewhere). The game runs the same
with no sound device.

Nothing needs to be heard to check it:

    cargo run --release --example sound_analyse
    cargo run --release --example sound_check

The first measures the recordings; the second measures every processed clip and
plays scripted situations through the real mixer into `target/sound-check/`.

## Headless

Render a frame to a PNG without opening a window, or time the renderer:

    cargo run --release -- --capture target/capture.png
    cargo run --release -- --capture target/front.png --focus front --zoom near
    cargo run --release -- --bench --adapter integrated --out 1920x1080 --samples 1 --scale 0.67

Any screen of the game can be rendered too, after playing a match forward
without a window:

    cargo run --release -- --capture target/s.png --screen start
    cargo run --release -- --capture target/m.png --screen match --time 150 --select nation
    cargo run --release -- --capture target/a.png --screen match --time 200 --show attacked,spent --out 960x680

`--screen` is `start`, `loading`, `ground`, `match`, `report` or `replay`.
`--show` stages things (`attacked`, `spent`, `offer`, `inbound`, `rich`,
`incoming`, `army`, `battle`, `skirmish`, `refused`, `warask`, `pressed`, `build`, `aim`, `menu`, `mirv`, `betray`, `defeat`, `finish`, `flak`, `tower`,
`invade`, `invade3`, `landing`, `salvo`, `split`,
`silos`, `silosite`, `onset`, `splitting`; `--frames` and `--step` film it),
`--pointer` places the mouse and `--dpi` sets the display scale.

To judge motion, lay moments of the renderer's demo out on one sheet:

    cargo run --release -- --capture target/nuke.png --focus waste --zoom 0.35 --time 4.4 --frames 12 --step 0.4 --out 960x600
    cargo run --release -- --capture target/zoom.png --focus player --zoom far --zoom-to near --frames 12

`cargo run --release -- --help` lists every option. Two measurements are kept
as ignored tests:

    cargo test --release -p salient --lib step_cost -- --ignored --nocapture
    cargo test --release -p salient --lib frame_cost -- --ignored --nocapture

## Check

    cargo fmt -p salient -p salient-sim -- --check
    cargo clippy --workspace --all-targets --no-deps -- -D warnings
    cargo test --workspace

Do not use `cargo fmt --all`: it also reformats the vendored engine.

## Layout

- `crates/sim` (`salient-sim`): map generation and game simulation. No GPU,
  window or engine code.
- `src/` (`salient`): the app.
  - `render/`: the world renderer. `mod.rs` is its API and `types.rs` its
    input types; it depends on `salient-sim` only for the generated map.
    - `field`, `terrain`, `scatter`, `table`: the ground, its detail and the
      table under it
    - `territory`, `borders`, `ribbon`, `palette`: who owns what
    - `markers`, `icons`, `fx`: pieces, war, missiles and explosions
    - `stretch`: reduced-resolution rendering
  - `shell.rs` (tests in `shell/tests.rs`, which drive the controls by
    pointer and key): screens, the match, the map and what input does to them; the
    window (`app.rs`) and the captures (`script.rs`) both drive it
  - `game/`: the running match: fixed 10 Hz clock, the adapter from the
    simulation to the renderer, the signals tape, the replay recorder
  - `ui/`: the interface. `kit/` draws the materials (paper, wood, brass,
    stamps) in code; `canvas` lays them out; `input` routes the mouse
  - `camera.rs`: the game camera, picking and projection
  - `sound/`: `mix` (which ambience), `cues` (which events), `director`
    (both, once a frame), `mixer` and `device` (playback), `bank` (the table of
    how each recording is cut and levelled) and `synth` (sounds made in code)
  - `settings.rs`: what is remembered between runs
  - `demo.rs`: the scripted state behind `--capture` without `--screen`
  - `cli.rs`, `scenario.rs`, `headless.rs`, `capture.rs`, `bench.rs`: the
    headless commands
- `assets/sounds/`: CC0 recordings, embedded in the program; see `SOURCES.md`.
- `examples/`: `sound_analyse` and `sound_check`.
- `assets/fonts/`: Special Elite (Apache 2.0, `SpecialElite-LICENSE.txt`),
  Courier Prime and Saira Stencil One (SIL Open Font License, the `-OFL.txt`
  files), embedded in the program.
- `docs/`: design notes.
- `vendor/atomic`: snapshot of the Atomic engine and Atomos. See
  `vendor/atomic/VENDORED.md` for its origin and how to refresh it.

## Licence

MIT, see `LICENSE`. The fonts in `assets/fonts/` keep their own licences
(Apache 2.0 and the SIL Open Font License), and the recordings in
`assets/sounds/` are CC0.
