# Models and skeletal animation

## Blender workflow

Export a [glTF Binary](https://docs.blender.org/manual/en/latest/addons/scene_gltf2.html)
file with meshes, UVs, normals, base colour textures, skins and sampled
actions enabled. Use metres, Y up, triangles and up to four influences
per vertex. Embed PNG or JPEG textures. Disable compression, morphs and
external resources. Import a GLB from the toolbar, by dropping it into the
editor, or through the CLI. Keep the original file safe. Validate before
inserting, store a portable copy beside the scene in `models/`, and never
overwrite a different asset. Saving the scene commits the reference.
Undo removes the instance. The imported asset remains available for reuse.

For a quick check before importing, press **V** in the editor and drop the
GLB in the [Viewer](VIEWER.md). This previews the file without copying it
or adding an object to the map.

### Make your own rig

Use [field_body.blend](art/field_body.blend) as a scale reference.
Blender's +Y is forward and +Z is up. The full body has its origin on
the floor. The scene and player use a 64° vertical field of view.
The isolated Viewer uses a 36° vertical field of view. The
[previous arms](art/field_arms.blend) use the eye as their origin and
remain available for testing the legacy camera-space path.

1. Select the meshes and their armature. Use File → Export → glTF 2.0,
   choose glTF Binary and export the selected objects.
2. Keep skinning and animations enabled. The sample uses the Actions
   animation mode, a single armature and forced sampling. Use unique
   action names. Check the exported clip list with the CLI.
3. Use **Import GLB**, select the new object and click **World** to
   give it the player role. In the movement lab first switch Field operator
   to World or remove that instance to free the first-person slot.
4. Adjust the root offset, rotation and scale. The editor uses the
   selected clip. Play matches Idle, Walk, Sprint, Jump, Crouch and
   CrouchWalk. A missing locomotion name falls back to the selected
   clip. Normal blends last 130 ms. Crouch blends match the controller.
   See [the body contract](BODY.md) for Reach, Punch and the rig hierarchy.

The [source generator](tools/field_body.py) writes fresh copies to
`target/body-kit` so edits to the distributed source stay intact.

```powershell
blender --background --factory-startup --disable-autoexec --python-exit-code 1 --python tools/field_body.py
```

### CLI

Run these examples from the Atomic directory. Use a new destination for
the test scene. The capture commands leave the scene on disk unchanged.

```powershell
$atomic = ".\target\release\atomic.exe"
& $atomic model scenes/models/field_body.glb
& $atomic capture target/preview.png --editor --select field.arms --clip Walk --time 0.32
& $atomic capture target/down.png --play --pitch -104
& $atomic capture target/punch.png --play --clip Punch --time 0.22
& $atomic new target/stage.json --name Stage
& $atomic --scene target/stage.json add floor --position 0,-0.1,0 --size 20,0.2,20
& $atomic --scene target/stage.json import scenes/models/field_body.glb --id body --first-person --clip Idle
& $atomic --scene target/stage.json set body --clip Sprint
& $atomic --scene target/stage.json edit
```

Omit `--first-person` and supply `--position X,Y,Z` for a world model.
Clip times are in seconds. Imported assets use base colour factors,
vertex colour and embedded base colour images. The renderer uses
repeating linear sampling and a fixed alpha cutout. Advanced PBR maps,
translucent materials, morphs, sparse accessors and compressed extensions
are outside this pass. World selection and optional collision use the
rest-pose box. Animated limbs do not have individual colliders.

Per-file limits include 64 MiB, 500,000 vertices, 3 million triangle
indices, 4,096 nodes, 256 clips, 1 million key times and 16 megapixels
of images, with up to 4,096 pixels on either side of one texture.

## Runtime contract

- Parse the default scene from a self-contained [glTF 2.0](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html)
  binary. Validate size, references, animation channels, vertex and joint
  counts, layouts and texture limits before GPU submission. Clearly reject
  unsupported formats. Share the decoded model between clones.
- Use node-local translation, quaternion rotation and scale, or a static
  matrix. Evaluate ancestors before their children. Sample STEP, LINEAR
  and CUBICSPLINE keys. Use shortest-path interpolation for linear
  quaternion tracks. Preserve rest channels. Compute a palette from
  world joint transforms times inverse bind matrices. Static meshes use
  a single node transform. Send matrices to the GPU for indexed drawing.
- World instances use the existing centre, rotation and metre dimensions,
  with rest-pose bounds for selection and optional solid collision.
  Player bodies use world depth and cast shadows. Legacy overlays use
  their own depth pass. Both player roles rely on controller collision
  and stay out of picking.
- The E1 import control and E2 role switch belong in the existing editor.
  E3 offers clip choice, pause, restart and time scrubbing. Scene state
  stores the selected clip. Playback time is transient. Camera-space
  objects preview in the editor when selected. During play, choose the
  arms action from player state and blend transitions. Keep the previously
  selected clip as the fallback for other naming conventions.
- Draft F replaces the default arm overlay with a full character. The
  existing `field.arms` identifier is preserved for scene and CLI compatibility.
  District 07 remains unchanged.

## Verification

Run the Blender export, inspect actual embedded materials, bones and clips,
and render multiple distinct poses and a static world instance. Check
malformed inputs, duplicate import, save/reopen, deletion and undo. Exercise
editor controls and player animation state transitions without desktop
input. Check the rounded movement defaults and 0.75 m jump at multiple
frame rates. Finish with formatting, Clippy, tests and a release build.
