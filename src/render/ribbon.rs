//! The instance format of draped screen-width lines (`ribbon.wgsl`).

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Ribbon {
    a: [f32; 3],
    s0: f32,
    b: [f32; 3],
    s1: f32,
    /// First nation, second nation, kind, spare.
    ids: u32,
    /// Width multiplier for strike trails.
    param: f32,
}

#[derive(Clone, Copy)]
pub enum Line {
    Border = 0,
    Trail = 1,
    Ahead = 2,
    Path = 3,
    Warhead = 4,
}

impl Ribbon {
    pub const ATTRIBUTES: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
        0 => Float32x3, 1 => Float32, 2 => Float32x3, 3 => Float32, 4 => Uint32, 5 => Float32
    ];

    pub fn border(a: [f32; 3], b: [f32; 3], s: [f32; 2], nations: [u8; 2]) -> Self {
        Self::new(a, b, s, nations, Line::Border, 1.)
    }

    pub fn new(
        a: [f32; 3],
        b: [f32; 3],
        s: [f32; 2],
        nations: [u8; 2],
        line: Line,
        param: f32,
    ) -> Self {
        Self {
            a,
            s0: s[0],
            b,
            s1: s[1],
            ids: u32::from(nations[0]) | u32::from(nations[1]) << 8 | (line as u32) << 16,
            param,
        }
    }

    #[cfg(test)]
    pub fn phase(&self) -> (u32, [f32; 2]) {
        (self.ids, [self.s0, self.s1])
    }
}
