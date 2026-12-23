# Renderer background

Atomic started with an unfurnished loading yard to check native input,
perspective, procedural textures and lighting. District 07 replaces the
yard as the default scene. [The editor guide](README.md) describes the
current workflow.

The initial [Atomos snapshot](vendor/atomos/VENDORED.md) came from the
local Xmac checkout at commit
`596d86e333d2b1cc7bfac25b7e3490ff565c5490`. The original subtree was
`b2473b2f399c74423a798c6a5b5c2d9e2624cdb9`.

Keep the local Atomos extensions when updating the snapshot.

- `renderer/mod.rs` exposes the shared device and queue through `gpu`.
  `render_with` records world commands after acquiring a frame.
- `renderer/layer.rs` composites a GPU texture behind the native layers.
  `set_background` replaces its binding on resize.
- `renderer/test_support.rs` supports the same background in an offscreen
  scene. The CLI uses this for capture. The desktop path avoids readback.
