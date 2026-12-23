# Model viewer and carried props

## Goal

Give the editor a way to inspect the bundled props, an animated character
and a user-supplied GLB outside the map. Give the player two equipment
slots and empty hands. This pass covers holding items and previewing art.
It does not add combat, damage, firing, ammunition or inventory persistence.

## Editor workflow

- Draft G keeps preview state separate from the open document. Enter with
  V or the Viewer button. Esc returns to the previous scene, camera, selected
  object, undo history and player settings.
- Inspect geometry in a neutral studio with orbit, pan, zoom, fit and grid
  controls. Use the existing model parser, pose evaluator and GPU pipelines.
  Open or drop a GLB in the viewer without copying it into the map. A failed
  load leaves the current preview intact and reports the error.
- The model list includes the two props and the character. Show counts from
  the loaded data. Static models use a turntable. Animated models expose
  the embedded clips. Support play/pause, seeking, speed, looping, stepping
  at 30 samples per second and reset. The preview clock cannot edit a
  scene clip or the play simulation.

## Equipment

Keys 1 and 2 select the two props. Key 0 frees the hand. Only accept
equipment input in controlled play. Use the existing articulated right
hand and evaluate its final pose before drawing the item. Item transforms
follow the same yaw, lean, locomotion, and depth as the player. A door
reach temporarily frees the hand. Keep the unarmed punch for empty hands.
Leaving play drops all runtime equipment state. Do not write to either map.

## Validation

Test model loading, controller state, preview timing, scrubbing, orbit,
zoom, switching back to a dirty document, both equipment slots, stowing,
door interaction and unarmed input. Capture the isolated models and both
in-hand views with the renderer. Inspect at desktop and minimum supported
window sizes. Check both map hashes, run the Atomic tests and Clippy,
and build release.

## Blender workflow

Edit the [crowbar](art/crowbar.blend) or [compact pistol](art/compact.blend)
and export a binary glTF with embedded textures. Keep the origin at the
hand attachment, Blender +Y forward and +Z up. The generated examples
keep separate pieces in the Blender source and batch each runtime model
into one mesh.

The [asset generator](tools/field_items.py) builds fresh copies in
`target/props` and leaves the distributed art alone.

```powershell
blender --background --factory-startup --disable-autoexec --python-exit-code 1 --python tools/field_items.py
```

Open an export directly in Viewer to inspect it. Reopen the same path
to update it. To change the built-in equipment, replace the matching
`scenes/models/crowbar.glb` or `scenes/models/compact.glb` and rebuild.
The compiled versions are available in both maps. The right-hand pose
is layered in [body.rs](src/model/body.rs), with each item's offset in
[equipment.rs](src/equipment.rs). The old camera-space arms lack the
AtomicBody wrist and cannot carry these props.

## Reproducible captures

Run from the repository root. Add `--editor` to a viewer capture to
include the asset list and timeline. On static models, `--time` samples
the six-second turntable. On skinned models it samples the selected clip.

```powershell
cargo build --release --locked
$atomic = ".\target\release\atomic.exe"
& $atomic capture target/crowbar.png --viewer crowbar --editor
& $atomic capture target/compact.png --viewer compact --time 2
& $atomic capture target/operator.png --viewer field_body --clip Walk --time 0.3 --editor
& $atomic capture target/custom.png --viewer target/props/compact.glb
& $atomic capture target/carry.png --play --item crowbar --pitch -12
& $atomic capture target/pistol.png --play --item pistol
```
