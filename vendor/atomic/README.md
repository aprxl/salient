# Atomic

A Rust 3D engine, desktop scene editor and command-line tools. Run
`cargo run --release --locked` with Rust 1.98 or newer to open
[Movement lab](scenes/movement.json). The same executable accepts CLI
commands. Use `cargo run --release --locked -- --help` for the command list.

## Try the movement lab

Press **F5** for play mode. Look down to see the jacket, gloves, trousers
and boots. Walk or crouch while looking down to watch the shared rig move.
The centre lane is 30 m long, with metre
ticks and orange marks every 5 m. Test jumps on the orange blocks to the
left. Try the low tunnels and leaning walls to the right. Explore the
gaps, slalom, balance beams, stairs and sloped platforms farther out.

| In play | Action |
| --- | --- |
| WASD, mouse | Move and look |
| Hold Shift | Accelerate to full sprint over 0.5 seconds |
| Space | Jump 75 cm from the ground |
| Hold Ctrl | Crouch over 0.25 s. Standing waits for clear headroom |
| Hold Q / E | Lean left / right up to 10° |
| F | Reach toward the door ahead and toggle it at contact |
| 1 / 2 / 0 | Equip the crowbar, equip the compact pistol, or free the hand |
| Left click | Play one unarmed punch while the mouse is captured |
| F3 | Toggle speed, elevation, body height and roll |
| F4 | Toggle live player settings without leaving play |
| R | Reset to this play session's spawn |
| Esc | Return to editing |

Crouching and leaning each cancel sprint. A jump carries your horizontal
speed until landing or impact, even if you let go of Shift and WASD.
Walking, sprinting and crouching have different camera motion. Steps fade out in the air.
See [controller and transform notes](MOVEMENT.md) for the tuning.

The right hand lowers its item for a door reach and raises it afterwards.
Both items are carryable props. Combat and inventory are outside this pass.
Reset or leave play to clear the selection.

## Model and animation viewer

Press **V** or choose **Viewer** above the hierarchy. Select an asset,
drop a GLB on the viewer or use **Open GLB**. A file opened here stays
separate from the scene. Drop the same file again to refresh it after
a Blender export. **Esc** returns to the editor.

| In Viewer | Action |
| --- | --- |
| Left drag, right or middle drag, wheel | Orbit, pan, zoom |
| F / G | Reset the view or toggle the grid |
| Space | Play or pause the animation or static model turntable |
| Drag the timeline | Pause and seek |
| Left / right arrow | Step 1/30 s backward or forward |
| Up / down arrow | Previous or next animation |
| Home | Return to the start |

Use the playback bar to cycle speed from 0.25× to 2× and toggle looping.
See [viewer and equipment notes](VIEWER.md) for CLI captures and editable assets.

## Import a model or preview the player

Select **Models → Player → Field operator** in the movement lab hierarchy.
Press **F** to frame the full character. Use the Inspector arrows to
choose a clip, pause playback or drag the time bar. In play, Reach and
Punch animate the right arm while the legs keep moving. Punch is an
animation only. Esc returns to the editor.

Choose **Import GLB** or drop a self-contained GLB into the editor.
Models start in the world. The Inspector switches between World and a
player role. A map can have one explicit player rig. Without one, play
uses the built-in body and leaves the scene file alone. Switching modes resets the
object's placement and collision. Undo restores the previous state.
Save the scene to keep an import or clip choice. Keep the sibling
`models` directory with the JSON file.

[Blender source](art/field_body.blend) · [Runtime GLB](scenes/models/field_body.glb) · [Body and actions](BODY.md) · [Export guide](MODELS.md)

## Tune the player

Select **Player** beside **Inspector** or press **F4**. In play, F4 frees
the pointer while the simulation and movement keys keep working. Adjust a
slider while walking, then press F4 again or click the world to aim.
Use **F3** to compare the live speed, body height and camera roll.

Drag for continuous changes or use the wheel for small steps. Click a value
to type, then press Enter or click away. Escape cancels the current edit.
While a numeric field has focus, the controller ignores movement keys.

- Set crouch, walk and sprint speeds in ascending order. To run faster
  than the current sprint limit, raise sprint speed before walk speed.
- Jump height applies on the next jump. Gravity and air control can change
  mid-flight. Lean angle and sideways reach are independent.
- Set bob strength to 0% to remove footstep bob. Cadence changes its pace.
  Mouse sensitivity ranges from 5% to 300%. The original speed is 100%.
  Editor flight uses its own unchanged sensitivity.

Settings follow you through respawns, play sessions and map changes until
Atomic closes. **Restore defaults** resets all 16 settings immediately.
Scene saves and undo history are independent of player tuning.

## Switch maps

Click the map name in the toolbar and choose [District 07](scenes/district07.json).
Save or undo edits before switching. To launch the district directly run
`cargo run --release --locked -- --scene scenes/district07.json`.


Start with the entrance selected. Press **F** to frame it, then **F5**
to stand on the path below the camera. Walk toward the green door, face
it and press **F** when prompted. The left stair flight leads to the
landing. Turn right, cross the landing and return on the other flight.
**Esc** restores the editor with your original view and selection.

| In the editor | Action |
| --- | --- |
| F4 | Switch between Inspector and Player |
| Hold right mouse and move | Look around |
| Hold right mouse with WASD, Q / E, Shift | Fly, descend / ascend, boost |
| Wheel over viewport | Move along the view |
| Left click an object or hierarchy row | Select and inspect |
| Click a group, wheel over hierarchy | Expand or collapse, scroll |
| W / E / R | Move / rotate / scale the selection when the right mouse button is up |
| F / Home | Frame selection / restore scene camera |
| Click a transform field | Type metres or degrees, Enter to apply or Esc to cancel |
| Wheel over a number | Nudge by 0.1 m or 1° |
| Ctrl-click a surface | Place the selected object against it |
| Click the material or collision row | Cycle surfaces or toggle collision |
| O | Toggle the selected door |
| + Box / Ctrl+D / Delete | Add in front of camera / duplicate / remove |
| Ctrl+Z / Ctrl+Y / Ctrl+S | Undo / redo / save |
| Shift-click a floor | Start play on that spot |
| F5 or Play here | Start play below the camera |

Drag a coloured axis, ring or square in the viewport. The centre square
moves in the view plane or scales uniformly. Move uses world axes.
Rotation and scale use local axes. Release for one undoable edit, or
press Esc to cancel. Home restores the map camera.

Focus loss pauses control. Click to resume. Play changes are temporary.
The editor can fly through walls. The player collides with solid objects.
Spawn points need floor support and space for the player.

## CLI

Examples assume the project root and a release build in PowerShell.
Every successful command below emits JSON to stdout. Failures write to
stderr and exit with a nonzero status. The default scene is the real
project file. Use `--scene` to work on another file.

```powershell
$atomic = ".\target\release\atomic.exe"
& $atomic validate
& $atomic list --group "Jump/Platforms"
& $atomic inspect jump.sofa
& $atomic walk --feet 0,0,12 --sprint --ticks 30
& $atomic walk --feet=-3.85,0,5.85 --jump --ticks 33
& $atomic walk --feet 3.9,0,7 --crouch --lean=-1 --ticks 120
& $atomic capture target/editor.png --editor --tool rotate
& $atomic --scene scenes/district07.json walk --feet 0,0,-12 --interact --ticks 110
& $atomic --scene scenes/district07.json capture target/room.png --eye 3,4.62,-15.65 --yaw 128 --pitch -5
```

The following commands create a separate scene. The new command refuses
to overwrite a file. Each successful mutation saves immediately.

```powershell
& $atomic new target/studio.json --name Studio
& $atomic --scene target/studio.json add floor --position 0,-0.1,0 --size 24,0.2,24
& $atomic --scene target/studio.json add entry --kind door --position 0,1.1,0 --size 1.4,2.2,0.12
& $atomic --scene target/studio.json set entry --material enamel --open true --rotation 0,30,0
& $atomic --scene target/studio.json edit
& $atomic --scene target/studio.json remove entry
```

The editor and CLI load independent snapshots. If another process
changes the file, the editor refuses to overwrite it. Save or close
the editor before making CLI edits to the same scene. A small adjacent
`.atomic-lock` file coordinates saves. Local edits remain in memory
after a failed save.

## Engine

- [Scene and picking](src/scene.rs) use stable IDs and metre-based,
  oriented bounds. Groups organize the hierarchy and do not inherit
  transforms. Camera angles in JSON are radians. Object rotations and CLI angles are degrees.
- [Document](src/document.rs) validates mutations and owns undo, redo
  and file replacement. [Simulation](src/simulation.rs) provides walking,
  step clearance, falling and quarter-turn doors. CLI walks advance at
  60 ticks per second. These paths run without a graphics adapter.
- [Renderer](src/render.rs) builds a static mesh and sun shadow map when
  geometry changes. During a gizmo drag only the selected object’s vertices are updated. [Shader](src/world.wgsl) draws the scene at up to
  1280 × 720. Atomos draws the UI at display resolution. The CLI uses
  the same rendering code and Atomos offscreen support for PNG output.
- [District generator](examples/district.rs) produces an ordinary scene.
  Run `cargo run --example district -- target/fresh-district.json` with
  a new destination. The editor always loads the actual JSON file.
- [Design and checks](ENGINE.md) records the current contract.
  [Renderer background](PLAYGROUND.md) covers the original Atomos import.

The current release is single-player. Geometry includes boxes, doors,
stylized spruces and imported GLB models. Placement aligns bounds and allows overlap.
Windows use simple tinted glazing. The lighting and shadows are tuned
for this district's scale. Tree picking uses the canopy bounds and
walking uses the trunk. Imported meshes use coarse rest-pose boxes.
Rigid-body simulation and multiplayer remain future work.

## Verify

```powershell
cargo fmt -p atomic -- --check
cargo clippy --locked -p atomic --all-targets --no-deps -- -D warnings
cargo test --locked --workspace --all-features
cargo test --locked -p atomic -- --ignored
cargo test --locked -p atomos --all-features --lib -- --ignored renderer::pixel_tests renderer::ui_paint_tests
```

The last two commands require a graphics adapter. Integration tests
create their own temporary files and never drive a live desktop window.
