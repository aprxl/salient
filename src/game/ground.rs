//! Which buildings stand together, the ground to paint for each cluster, and
//! where a building in hand would join or complete one.

use std::collections::BTreeSet;

use salient_sim::{BuildingKind, NationId, World, balance::CLUSTER_RADIUS};

use super::{PLAYER, adapter};
use crate::render::{MarkerKind, Patch, Wash};
use crate::ui::cluster_words;

/// Own-kind buildings of one nation that belong together.
pub struct Group {
    pub owner: NationId,
    pub kind: BuildingKind,
    /// Map positions.
    pub members: Vec<[f32; 2]>,
    /// A working cluster; otherwise two or more still short of one.
    pub complete: bool,
}

impl Group {
    /// Whether this is the cluster being looked at: that of the building
    /// picked out, or one under the pointer.
    pub fn looked_at(
        &self,
        picked: Option<(BuildingKind, [f32; 2])>,
        pointed: Option<[f32; 2]>,
    ) -> bool {
        let holds = |p: [f32; 2]| {
            self.members
                .iter()
                .any(|m| (m[0] - p[0]).hypot(m[1] - p[1]) <= 6.)
        };
        picked.is_some_and(|(kind, p)| kind == self.kind && holds(p)) || pointed.is_some_and(holds)
    }
}

/// Clusters, and those on the way to being one. Lone buildings and kinds that
/// gain nothing by standing together are left out.
pub fn groups(world: &World) -> Vec<Group> {
    let reach = (CLUSTER_RADIUS * CLUSTER_RADIUS) as f32;
    let all: Vec<_> = world
        .buildings()
        .iter()
        .filter(|b| cluster_words(b.kind).is_some())
        .map(|b| {
            (
                b.owner,
                b.kind,
                b.clustered,
                adapter::cell_position(world, b.cell),
            )
        })
        .collect();
    let mut taken = vec![false; all.len()];
    let mut found = Vec::new();
    for first in 0..all.len() {
        if taken[first] {
            continue;
        }
        taken[first] = true;
        let (owner, kind, complete, at) = all[first];
        let mut members = vec![at];
        let mut next = 0;
        while next < members.len() {
            let [x, y] = members[next];
            for (i, other) in all.iter().enumerate() {
                let [ox, oy] = other.3;
                if !taken[i]
                    && (other.0, other.1, other.2) == (owner, kind, complete)
                    && (x - ox).powi(2) + (y - oy).powi(2) <= reach
                {
                    taken[i] = true;
                    members.push(other.3);
                }
            }
            next += 1;
        }
        if members.len() > 1 {
            found.push(Group {
                owner,
                kind,
                members,
                complete,
            });
        }
    }
    found
}

/// How far the painted ground reaches past its buildings. It differs by kind,
/// so that the outlines of a packed yard do not lie on one another.
fn margin(kind: BuildingKind) -> f32 {
    use BuildingKind as K;
    match kind {
        K::Factory => 5.,
        K::Port => 5.5,
        K::Market => 4.,
        K::City => 6.2,
        K::Silo => 4.5,
        _ => 3.4,
    }
}

/// The corners of the smallest convex shape holding every point.
fn hull(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    if sorted.len() < 3 {
        return sorted;
    }
    let turn = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let mut out: Vec<[f32; 2]> = Vec::new();
    for pass in 0..2 {
        let start = out.len();
        for i in 0..sorted.len() {
            let p = sorted[if pass == 0 { i } else { sorted.len() - 1 - i }];
            while out.len() >= start + 2 && turn(out[out.len() - 2], out[out.len() - 1], p) <= 0. {
                out.pop();
            }
            out.push(p);
        }
        out.pop();
    }
    out
}

/// Distance from `p` to the shape with these corners; 0 inside it.
fn distance(corners: &[[f32; 2]], p: [f32; 2]) -> f32 {
    let n = corners.len();
    let mut inside = n > 2;
    let mut near = f32::MAX;
    for i in 0..n {
        let (a, b) = (corners[i], corners[(i + 1) % n]);
        let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
        inside &= ab[0] * ap[1] - ab[1] * ap[0] >= 0.;
        let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0].powi(2) + ab[1].powi(2)).max(1e-6))
            .clamp(0., 1.);
        near = near.min((ap[0] - ab[0] * t).hypot(ap[1] - ab[1] * t));
    }
    if inside { 0. } else { near }
}

/// Cells on a side of a square of cluster ground.
const COARSE: i32 = 2;

/// How far outside a shape a square is still drawn, for its outline to stay
/// whole where the brush wanders.
const FRINGE: f32 = 0.8;

/// A depth no shape reaches: nothing else is painted here.
const NOWHERE: f32 = -1000.;

/// The corners of a square, in the order [`Patch::new`] expects.
const CORNERS: [(i32, i32); 4] = [(0, 0), (1, 0), (0, 1), (1, 1)];

/// The painted ground of one cluster.
struct Shape {
    corners: Vec<[f32; 2]>,
    margin: f32,
    kind: MarkerKind,
    low: [f32; 2],
    high: [f32; 2],
}

impl Shape {
    fn new(members: &[[f32; 2]], margin: f32, kind: MarkerKind) -> Self {
        let mut low = [f32::MAX; 2];
        let mut high = [f32::MIN; 2];
        for p in members {
            for i in 0..2 {
                low[i] = low[i].min(p[i] - margin);
                high[i] = high[i].max(p[i] + margin);
            }
        }
        Self {
            corners: hull(members),
            margin,
            kind,
            low,
            high,
        }
    }

    /// How far inside the outline `p` is; negative outside.
    fn depth(&self, p: [f32; 2]) -> f32 {
        self.margin - distance(&self.corners, p)
    }

    /// Whether `p` could be on or near the painted ground.
    fn near(&self, p: [f32; 2]) -> bool {
        let reach = FRINGE + COARSE as f32;
        (0..2).all(|i| p[i] >= self.low[i] - reach && p[i] <= self.high[i] + reach)
    }
}

/// The painted ground of several clusters. Each keeps its own outline; where
/// two overlap, the ground takes the colour of the one it lies deeper in.
pub fn enclosures(clusters: &[(Vec<[f32; 2]>, f32, MarkerKind)]) -> Vec<Patch> {
    let shapes: Vec<Shape> = clusters
        .iter()
        .map(|(members, margin, kind)| Shape::new(members, *margin, *kind))
        .collect();
    let step = COARSE as f32;
    let mut patches = Vec::new();
    for (i, shape) in shapes.iter().enumerate() {
        let from = shape.low.map(|v| ((v - FRINGE).max(0.) / step) as i32);
        let to = shape.high.map(|v| ((v + FRINGE) / step) as i32);
        for y in from[1]..=to[1] {
            for x in from[0]..=to[0] {
                let at = CORNERS.map(|(dx, dy)| [(x + dx) as f32 * step, (y + dy) as f32 * step]);
                let inside = at.map(|p| shape.depth(p));
                if inside.iter().all(|&d| d < -FRINGE) {
                    continue;
                }
                let other = at.map(|p| {
                    shapes
                        .iter()
                        .enumerate()
                        .filter(|&(j, o)| j != i && o.near(p))
                        .fold(NOWHERE, |most, (_, o)| most.max(o.depth(p)))
                });
                let cell = [(x * COARSE) as f32, (y * COARSE) as f32];
                patches.push(Patch::new(
                    cell,
                    step,
                    Wash::Cluster,
                    shape.kind,
                    inside,
                    other,
                ));
            }
        }
    }
    patches
}

/// One shape over all of some circles, for what Flak Towers watch between
/// them.
pub fn cover(circles: &[([f32; 2], f32)]) -> Vec<Patch> {
    let step = COARSE as f32;
    let mut squares = BTreeSet::new();
    for &([x, y], radius) in circles {
        let reach = radius + FRINGE;
        let to = |v: f32| (v.max(0.) / step) as i32;
        for j in to(y - reach)..=to(y + reach) {
            for i in to(x - reach)..=to(x + reach) {
                squares.insert((i, j));
            }
        }
    }
    squares
        .into_iter()
        .filter_map(|(x, y)| {
            let inside = CORNERS.map(|(dx, dy)| {
                let p = [(x + dx) as f32 * step, (y + dy) as f32 * step];
                circles.iter().fold(NOWHERE, |most, &([cx, cy], radius)| {
                    most.max(radius - (p[0] - cx).hypot(p[1] - cy))
                })
            });
            if inside.iter().all(|&d| d < -FRINGE) {
                return None;
            }
            let cell = [(x * COARSE) as f32, (y * COARSE) as f32];
            let kind = MarkerKind::FlakTower;
            let other = [NOWHERE; 4];
            Some(Patch::new(cell, step, Wash::Cover, kind, inside, other))
        })
        .collect()
}

/// The painted ground of the completed clusters that are `wanted`.
pub fn clusters(world: &World, wanted: impl Fn(&Group) -> bool) -> Vec<Patch> {
    let shapes: Vec<_> = groups(world)
        .into_iter()
        .filter(|g| g.complete && wanted(g))
        .map(|g| (g.members, margin(g.kind), adapter::marker_kind(g.kind)))
        .collect();
    enclosures(&shapes)
}

/// A set of cells as a smooth field, sampled at cell centres: positive inside,
/// about a cell per unit near the edge. Kept on a plain grid, for it is read
/// many times over while a building is in hand.
struct Field {
    low: (i32, i32),
    width: i32,
    value: Vec<f32>,
}

/// What the field reads far from every cell.
const BARE: f32 = -0.9;

impl Field {
    fn new(cells: &BTreeSet<(i32, i32)>) -> Self {
        let xs = || cells.iter().map(|c| c.0);
        let ys = || cells.iter().map(|c| c.1);
        let (low_x, high_x) = (xs().min().unwrap_or(0) - 2, xs().max().unwrap_or(0) + 2);
        let (low_y, high_y) = (ys().min().unwrap_or(0) - 2, ys().max().unwrap_or(0) + 2);
        let width = high_x - low_x + 1;
        let mut value = vec![BARE; (width * (high_y - low_y + 1)) as usize];
        // Each cell lends itself to its neighbours, most to the nearest.
        for &(x, y) in cells {
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let at = (y + dy - low_y) * width + x + dx - low_x;
                    value[at as usize] += ((2 - dx.abs()) * (2 - dy.abs())) as f32 / 8.;
                }
            }
        }
        Self {
            low: (low_x, low_y),
            width,
            value,
        }
    }

    fn at(&self, x: i32, y: i32) -> f32 {
        let (dx, dy) = (x - self.low.0, y - self.low.1);
        if dx < 0 || dx >= self.width || dy < 0 {
            return BARE;
        }
        let at = (dy * self.width + dx) as usize;
        self.value.get(at).copied().unwrap_or(BARE)
    }
}

/// A soft-edged painting of `cells`, leaving out what `over` paints above it.
fn brushed(
    cells: &BTreeSet<(i32, i32)>,
    over: &BTreeSet<(i32, i32)>,
    wash: Wash,
    kind: MarkerKind,
) -> Vec<Patch> {
    if cells.is_empty() {
        return Vec::new();
    }
    let field = Field::new(cells);
    let above = (!over.is_empty()).then(|| Field::new(over));
    let rows = field.value.len() as i32 / field.width;
    let mut patches = Vec::new();
    for y in field.low.1..field.low.1 + rows - 1 {
        for x in field.low.0..field.low.0 + field.width - 1 {
            let inside = CORNERS.map(|(dx, dy)| field.at(x + dx, y + dy));
            if inside.iter().all(|&d| d < -0.4) {
                continue;
            }
            let other =
                CORNERS.map(|(dx, dy)| above.as_ref().map_or(NOWHERE, |f| f.at(x + dx, y + dy)));
            let cell = [x as f32 + 0.5, y as f32 + 0.5];
            patches.push(Patch::new(cell, 1., wash, kind, inside, other));
        }
    }
    patches
}

/// With a building of `kind` in hand: our ground, clear to build on, where it
/// would join others or complete a cluster.
pub fn placement(world: &World, kind: BuildingKind) -> Vec<Patch> {
    if cluster_words(kind).is_none() {
        return Vec::new();
    }
    let map = world.map();
    let (width, height) = (map.width as i32, map.height as i32);
    let reach = CLUSTER_RADIUS as i32;
    let mut joins = BTreeSet::new();
    let mut completes = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for b in world.buildings() {
        if b.owner != PLAYER || b.kind != kind {
            continue;
        }
        let (cx, cy) = (b.cell as i32 % width, b.cell as i32 / width);
        for y in (cy - reach).max(0)..=(cy + reach).min(height - 1) {
            for x in (cx - reach).max(0)..=(cx + reach).min(width - 1) {
                let cell = (y * width + x) as u32;
                if !seen.insert(cell)
                    || world.owner()[cell as usize] != PLAYER
                    || world.check_site(PLAYER, kind, cell).is_err()
                {
                    continue;
                }
                let preview = world.cluster_preview(PLAYER, kind, cell);
                if preview.completes || preview.joins {
                    completes.insert((x, y));
                    joins.insert((x, y));
                } else if !preview.members.is_empty() {
                    joins.insert((x, y));
                }
            }
        }
    }
    let kind = adapter::marker_kind(kind);
    let mut patches = brushed(&joins, &completes, Wash::Join, kind);
    patches.extend(brushed(&completes, &BTreeSet::new(), Wash::Complete, kind));
    patches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cluster_is_enclosed_in_one_shape() {
        let members = [[10.5, 10.5], [22.5, 10.5], [16.5, 20.5]];
        let patches = enclosures(&[(members.to_vec(), 4., MarkerKind::Factory)]);
        let painted = |x: f32, y: f32| {
            let corner = [(x / 2.).floor() * 2., (y / 2.).floor() * 2.];
            patches.iter().any(|p| p.cell == corner)
        };
        // Each building, and the ground between them.
        assert!(members.iter().all(|&[x, y]| painted(x, y)));
        assert!(painted(16., 13.));
        assert!(!painted(30., 30.));
    }

    #[test]
    fn a_single_cell_edge_is_rounded_off_not_lost() {
        let cells: BTreeSet<(i32, i32)> =
            (0..6).flat_map(|y| (0..6).map(move |x| (x, y))).collect();
        let field = Field::new(&cells);
        assert!(field.at(3, 3) > 0.);
        assert!(field.at(3, 0) > 0., "the edge stays painted");
        assert!(field.at(0, 0) < field.at(3, 0), "corners round");
        assert!(field.at(3, -1) < 0.);
        assert_eq!(field.at(40, 3), BARE);
    }

    #[test]
    fn overlapping_towers_cover_one_shape() {
        let patches = cover(&[([30., 30.], 12.), ([46., 30.], 12.)]);
        let at = |x: f32, y: f32| {
            let corner = [(x / 2.).floor() * 2., (y / 2.).floor() * 2.];
            patches.iter().filter(|p| p.cell == corner).count()
        };
        // Each square once, however many towers watch it.
        assert_eq!([at(30., 30.), at(38., 30.), at(46., 30.)], [1, 1, 1]);
        assert_eq!(at(38., 60.), 0);
    }

    #[test]
    fn points_within_the_shape_are_at_no_distance() {
        let corners = hull(&[[0., 0.], [10., 0.], [10., 10.], [0., 10.], [5., 5.]]);
        assert_eq!(corners.len(), 4);
        assert_eq!(distance(&corners, [5., 5.]), 0.);
        assert_eq!(distance(&corners, [13., 5.]), 3.);
    }
}
