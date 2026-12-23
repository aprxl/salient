# Movement lab and editor transforms

## Scope

Load scenes/movement.json by default. Keep scenes/district07.json byte-for-byte
unchanged. Both maps open through the title selector or --scene. Reject a map
switch while edits are unsaved. A switch resets the view, history, selection
and render data. Keep the existing editor layout and warm highlights.

## Draft C

- C1 and C2. W moves along world axes, E rotates and R scales along local
  axes. Right mouse still flies with WASD and Q/E. Home restores the scene
  camera. During an ordinary left drag use the projected axis, ring or
  scale handle under the cursor. Centre movement follows the camera plane,
  centre scaling is uniform. Highlight the hovered axis. Release commits
  one history operation. Escape or focus loss cancels. Prevent clicking
  a handle from selecting the geometry behind it. Hide handles in play.
- C3. Right panel fields show position, XYZ angles in degrees, and dimensions
  in metres. Backward compatible JSON adds optional rotation, with zero as
  the default. Use local X then Y then Z around the object centre. Share
  the same rotation for drawing, ray picking, surface placement and collision.
- C4. The title menu opens the lab or District 07. Keep the CLI usable
  without an editor. The lab includes marked distances, low and high
  platforms, clearance tunnels, corners, stairs, slopes and a slalom.

## Controller contract

The game and CLI drive the same controller with a movement direction, held
sprint, held crouch, signed lean, a jump press edge and mouse look. Limit
physics substeps to 1/120 s. Walk at 3.1 m/s with a short acceleration
and braking period. Sprint ramps to 5.4 m/s in 0.5 s of movement. Stance
takes priority over sprint. Sprint can restart after returning to neutral.
Space jumps 0.75 m from the floor with gravity at 16 m/s². Air control
defaults to 2.5 m/s². Air steering preserves speed,
and releasing movement keys preserves horizontal velocity until contact.
Allow standing jumps to build speed. Prevent midair re-jumps and clamp
upward motion at ceilings. Ctrl changes body and eye height over 0.25 s.
Remain crouched if blocked when released. Hold Q/E for eased left/right
lean up to 10 degrees over 0.30 s with 0.15 m reach. Keep the eye on
the near side of walls. At 130% strength, vertical bob peaks at about
1.95 mm crouched, 7.8 mm walking and 13 mm sprinting.
Fade footfall motion in the air or at rest and soften landings. No stamina.

## Draft D · Live player settings

The Player tab beside Inspector controls the session's movement profile.
F4 toggles the tab in the editor or opens the same controls over play.
In play the panel frees the pointer and keeps physics and keyboard movement
running. Click the world or use F4 to recapture. Escape cancels an edit
first and otherwise stops play. Focus loss pauses input.

The simulation owns the defaults and valid ranges. Expose walking, sprint
and crouch speeds, acceleration, braking, sprint ramp, crouch time, jump
height, gravity, air control, lean angle, reach, lean time, bob strength,
cadence and player mouse sensitivity. Use explicit units. Mouse sensitivity
at 100% preserves the original input scale and leaves editor flight alone.
Dragging applies continuously. Wheel nudges and typed values use the same
validation. Enter or clicking away commits, Escape cancels. Prevent zero
durations, invalid speeds and nonfinite values. Changing jump height affects
the next takeoff. Retuning must preserve location, momentum, play objects
and the editor selection.

Keep the profile on the editor across respawn, play/stop and map switches.
Restore defaults explicitly or by restarting the application. No config
file, scene changes, scene history entries or extra close prompts.
Check both supported viewport sizes, live input, numeric validation,
profile lifetime, reset, and unchanged movement with the defaults.

## Acceptance

Exercise the controller at multiple tick rates, jump clearance, stance
exclusion, wall blocking, underpass and stand-up, stairs, and ramp travel.
Check transformed selection, collision and file round trip. Exercise all
three gizmos, cancellation and history. Inspect offscreen editor and play
captures. Run the Atomic tests with GPU checks, formatting and Clippy,
build release, and compare the district hash with its pre-change value
576E807B94DFA26A9AED974C54FD001E622F985B0C04875956E0AF599C98AAB8.
