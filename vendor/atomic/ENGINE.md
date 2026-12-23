# Atomic · Scene editor

[Movement lab](MOVEMENT.md) adds Draft C's tools to Draft B. A1 is the hierarchy, A2 the viewport,
A3 the inspector, A4 the toolbar and A5 the status strip. The editor uses
dark panels, raised buttons, inset fields and amber selection. District 07
uses snow, cool outdoor shadows and warm afternoon light.

## First usable editor

The desktop and CLI share one versioned JSON scene. The supplied district
contains three five-storey blocks around a courtyard. Each floor has
unfurnished rooms, a corridor and a stairwell. Oriented geometry shares the same transform across picking, collision and rendering. The sole articulated object is a 90° hinged door.
No network connection or desktop automation is needed for CLI work.

## Scene and edits

1. Put the data types, validation, ray queries and character controller in
   the Rust library. Keep winit, Atomos and GPU calls on the application side.
   The demo generator belongs in an example. The engine consumes ordinary
   scene objects and has no hardcoded building layout.
2. Store metres in right-handed coordinates, Y up. Yaw zero looks along
   negative Z. Object positions are centres, sizes are full extents.
   Store stable, unique string IDs separately from display names and
   slash-separated hierarchy groups. A door's saved transform is its closed
   pose. Derive the open pose for rendering, picking and collision together.
3. Validate version, IDs, numeric limits, required fields and shape before
   accepting input. Reject unknown fields and invalid sizes. Parse the
   complete file before opening it. Fail visibly on load errors.
4. Use the same validated mutation path from both front ends. Undo/redo
   records one object before and after each edit, including insert or delete.
   A new edit discards redo. Save via a temporary file in the same directory,
   reject stale snapshots and keep local edits on failure. Closing a dirty
   scene requires an explicit save or discard. No automatic writes on play.
5. The CLI uses the scene path explicitly or the shipped default. List and
   inspect by ID, validate, edit and capture a scene without opening a window.
   Return nonzero for invalid input or failed writes. Keep machine-readable
   output on stdout and diagnostics on stderr. A running editor holds its own
   snapshot. Live IPC and automatic merge are out of scope.

## Desktop workflow

- Start in the editor. A1 shows a scrollable hierarchy with collapsible
  groups. A2 uses the same camera projection for pixel rays and drawing.
  Left click selects the nearest visible object. Highlight it in the scene
  and reveal it in A1. Right drag rotates. WASD and Q/E fly while looking.
  Stop capture on release, Escape, focus loss or minimization.
- A3 shows object name, ID, transform, surface, collision and door state.
  Commit typed numbers on Enter and cancel on Escape. Invalid values never
  change the scene. F frames the selection. O toggles a selected door.
  A4 provides play, undo, redo, create box and save. A5 explains controls
  and reports errors. Avoid clicking through panels into the world.
- Play under the camera with F5 or the toolbar. Shift-click a walkable
  point, including an upstairs floor, to play there. Ctrl-click places
  the selection flush against the picked surface using its bounds.
  Reject blocked spawns
  or missing ground. Keep the editor camera, selection and edits intact.
  Play in a separate snapshot. Escape discards play changes and restores
  the editor. Focus loss releases the mouse and pauses walking.
- In play, WASD moves relative to yaw. Bound the time step after a stall,
  subdivide fast movement, resolve walls per horizontal axis and allow only
  short steps with available headroom. Fall onto solid floors. F toggles a
  nearby door only if the sightline and resulting pose are clear.

## Rendering and cost

Use Atomos for input, frame pacing, compositing and text. Keep a single GPU
device. Reuse the depth and shadow pipelines, rebuild geometry and sunlight
on scene mutations, and upload camera and selection changes independently.
Do not read pixels back during normal editor use. The CLI capture path and
GPU regression checks render offscreen. Keep scene size bounded. The small
district can use linear ray and collision queries. Measure before adding
a separate spatial index.

## Checks

- Run `cargo fmt -p atomic -- --check`, `cargo clippy -p atomic --all-targets
  --no-deps -- -D warnings` and `cargo test --workspace --all-features`.
- Check serialization and invalid files, unique IDs, undo/redo, failed and
  conflicting saves, projection, selection, spawn clearance, wall sliding,
  stepping, stairs and door isolation. Exercise real CLI commands on a
  temporary scene and check their output after reopening it.
- Inspect offscreen captures of the full editor, a smaller viewport, a
  stairwell and an empty room. Exercise the input mapping without taking
  over a user's running session. Check a route from the courtyard through a
  door to the upper floors. Leave the distributed scene clean.
