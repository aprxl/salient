//! Whole-grid helpers: connected components and Euclidean distance.

#[derive(Clone, Copy)]
pub(super) struct Grid {
    pub w: usize,
    pub h: usize,
}

impl Grid {
    pub fn len(self) -> usize {
        self.w * self.h
    }

    /// The edge-adjacent neighbours of cell `i`.
    pub fn neighbours(self, i: usize) -> impl Iterator<Item = usize> {
        let (x, y) = (i % self.w, i / self.w);
        [
            (x > 0).then(|| i - 1),
            (x + 1 < self.w).then(|| i + 1),
            (y > 0).then(|| i - self.w),
            (y + 1 < self.h).then(|| i + self.w),
        ]
        .into_iter()
        .flatten()
    }

    /// Labels the 4-connected components of cells where `mask` holds. Returns
    /// one label per cell (0 outside the mask) and the size of each label.
    pub fn components(self, mask: &[bool]) -> (Vec<u32>, Vec<u32>) {
        let mut labels = vec![0u32; self.len()];
        let mut sizes = vec![0u32];
        let mut stack = Vec::new();
        for start in 0..self.len() {
            if !mask[start] || labels[start] != 0 {
                continue;
            }
            let label = sizes.len() as u32;
            let mut size = 0;
            labels[start] = label;
            stack.push(start);
            while let Some(i) = stack.pop() {
                size += 1;
                for n in self.neighbours(i) {
                    if mask[n] && labels[n] == 0 {
                        labels[n] = label;
                        stack.push(n);
                    }
                }
            }
            sizes.push(size);
        }
        (labels, sizes)
    }

    /// Which of `count` component labels reach the edge of the grid.
    pub fn edge_labels(self, labels: &[u32], count: usize) -> Vec<bool> {
        let mut reaches = vec![false; count];
        for (i, &label) in labels.iter().enumerate() {
            let (x, y) = (i % self.w, i / self.w);
            if x == 0 || y == 0 || x + 1 == self.w || y + 1 == self.h {
                reaches[label as usize] = true;
            }
        }
        reaches
    }

    /// Exact Euclidean distance from each cell to the nearest cell where
    /// `source` holds (Felzenszwalb and Huttenlocher).
    pub fn distance(self, source: &[bool]) -> Vec<f32> {
        let far = (self.w + self.h) as f32;
        let mut column = vec![far; self.len()];
        for x in 0..self.w {
            let mut run = far;
            for y in 0..self.h {
                let i = y * self.w + x;
                run = if source[i] { 0. } else { (run + 1.).min(far) };
                column[i] = run;
            }
            run = far;
            for y in (0..self.h).rev() {
                let i = y * self.w + x;
                run = if source[i] { 0. } else { (run + 1.).min(far) };
                column[i] = column[i].min(run);
            }
        }
        let mut out = vec![0.; self.len()];
        let mut hull = vec![0usize; self.w];
        let mut starts = vec![0f32; self.w + 1];
        for y in 0..self.h {
            let row = &column[y * self.w..(y + 1) * self.w];
            let value = |x: usize| row[x] * row[x] + (x * x) as f32;
            let mut top = 0;
            hull[0] = 0;
            starts[0] = f32::NEG_INFINITY;
            starts[1] = f32::INFINITY;
            for q in 1..self.w {
                let mut cross;
                loop {
                    let p = hull[top];
                    cross = (value(q) - value(p)) / (2 * (q - p)) as f32;
                    if cross > starts[top] {
                        break;
                    }
                    top -= 1;
                }
                top += 1;
                hull[top] = q;
                starts[top] = cross;
                starts[top + 1] = f32::INFINITY;
            }
            let mut k = 0;
            for x in 0..self.w {
                while starts[k + 1] < x as f32 {
                    k += 1;
                }
                let p = hull[k];
                let dx = x as f32 - p as f32;
                out[y * self.w + x] = (dx * dx + row[p] * row[p]).sqrt();
            }
        }
        out
    }
}
