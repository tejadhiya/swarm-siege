//! Uniform spatial hash built with a counting sort (PLAN.md §3.4).
//!
//! `build` does three linear passes (count, prefix sum, scatter) over buffers
//! that are sized once in `new`, so it never allocates.

use glam::Vec2;

use crate::units::UnitKind;

#[derive(Debug, Clone)]
pub struct Grid {
    cell: f32,
    inv_cell: f32,
    min: Vec2,
    cols: i32,
    rows: i32,
    /// `cell_start[c]..cell_start[c + 1]` is cell `c`'s slice of `items`.
    cell_start: Vec<u32>,
    items: Vec<u32>,
    /// Position and radius of `items[k]`, stored in cell order so neighbour
    /// scans read contiguous memory instead of chasing indices.
    item_pos: Vec<Vec2>,
    item_r: Vec<f32>,
    unit_cell: Vec<u32>,
    /// Largest radius among the units inserted in the last build.
    max_radius: f32,
}

impl Grid {
    /// A grid covering `min..max` with square cells of `cell` size, able to
    /// hold up to `capacity` units.
    pub fn new(min: Vec2, max: Vec2, cell: f32, capacity: usize) -> Self {
        let size = max - min;
        let cols = (size.x / cell).ceil().max(1.0) as i32;
        let rows = (size.y / cell).ceil().max(1.0) as i32;
        let cells = (cols * rows) as usize;
        Self {
            cell,
            inv_cell: 1.0 / cell,
            min,
            cols,
            rows,
            cell_start: vec![0; cells + 1],
            items: vec![0; capacity],
            item_pos: vec![Vec2::ZERO; capacity],
            item_r: vec![0.0; capacity],
            unit_cell: vec![0; capacity],
            max_radius: 0.0,
        }
    }

    pub fn cell_count(&self) -> usize {
        (self.cols * self.rows) as usize
    }

    pub fn cell_size(&self) -> f32 {
        self.cell
    }

    pub fn max_radius(&self) -> f32 {
        self.max_radius
    }

    #[inline]
    fn col_row(&self, p: Vec2) -> (i32, i32) {
        let c = ((p.x - self.min.x) * self.inv_cell) as i32;
        let r = ((p.y - self.min.y) * self.inv_cell) as i32;
        (c.clamp(0, self.cols - 1), r.clamp(0, self.rows - 1))
    }

    /// Rebuild from positions and kinds. Queries widen by the largest radius
    /// present so large units (champions) are never missed.
    pub fn build(&mut self, pos: &[Vec2], kind: &[UnitKind], radius: &[f32; UnitKind::COUNT]) {
        let n = pos.len();
        assert!(
            n <= self.items.len() && kind.len() == n,
            "grid capacity exceeded"
        );
        self.cell_start.fill(0);
        let mut seen = [false; UnitKind::COUNT];
        for &k in kind {
            seen[k as usize] = true;
        }
        self.max_radius = 0.0;
        for (k, s) in seen.iter().enumerate() {
            if *s {
                self.max_radius = self.max_radius.max(radius[k]);
            }
        }
        // Pass 1: count (shifted by one so the prefix sum lands in place).
        for (i, &p) in pos.iter().enumerate() {
            let (c, r) = self.col_row(p);
            let cell = (r * self.cols + c) as u32;
            self.unit_cell[i] = cell;
            self.cell_start[cell as usize + 1] += 1;
        }
        // Pass 2: prefix sum.
        for c in 1..self.cell_start.len() {
            self.cell_start[c] += self.cell_start[c - 1];
        }
        // Pass 3: scatter. Walk units in reverse and fill each cell from its
        // end so items stay in ascending index order (deterministic queries).
        for i in (0..n).rev() {
            let cell = self.unit_cell[i] as usize + 1;
            self.cell_start[cell] -= 1;
            let k = self.cell_start[cell] as usize;
            self.items[k] = i as u32;
            self.item_pos[k] = pos[i];
            self.item_r[k] = radius[kind[i] as usize];
        }
        // After the scatter each `cell_start[c + 1]` points at the start of
        // cell c. Shift back by one to restore `cell_start[c]` = start of c.
        for c in 0..self.cell_count() {
            self.cell_start[c] = self.cell_start[c + 1];
        }
        let cells = self.cell_count();
        self.cell_start[cells] = n as u32;
    }

    /// Units in cell order: (unit index, position, radius) for the last build.
    pub fn items(&self, n: usize) -> (&[u32], &[Vec2], &[f32]) {
        (&self.items[..n], &self.item_pos[..n], &self.item_r[..n])
    }

    /// Call `f(index)` for every unit whose cell overlaps the square of
    /// half-size `reach` around `p`. The caller does the exact distance test.
    #[inline]
    pub fn query(&self, p: Vec2, reach: f32, mut f: impl FnMut(usize)) {
        let (c0, r0) = self.col_row(p - Vec2::splat(reach));
        let (c1, r1) = self.col_row(p + Vec2::splat(reach));
        for r in r0..=r1 {
            let row = r * self.cols;
            let a = self.cell_start[(row + c0) as usize] as usize;
            let b = self.cell_start[(row + c1 + 1) as usize] as usize;
            // Cells in a row are contiguous, so one slice covers c0..=c1.
            for &i in &self.items[a..b] {
                f(i as usize);
            }
        }
    }

    /// Like [`Grid::query`] but also hands over each unit's position and
    /// radius from the grid's cell-ordered copies.
    #[inline]
    pub fn query_with(&self, p: Vec2, reach: f32, mut f: impl FnMut(usize, Vec2, f32)) {
        let (c0, r0) = self.col_row(p - Vec2::splat(reach));
        let (c1, r1) = self.col_row(p + Vec2::splat(reach));
        for r in r0..=r1 {
            let row = r * self.cols;
            let a = self.cell_start[(row + c0) as usize] as usize;
            let b = self.cell_start[(row + c1 + 1) as usize] as usize;
            let items = &self.items[a..b];
            let ps = &self.item_pos[a..b];
            let rs = &self.item_r[a..b];
            for k in 0..items.len() {
                f(items[k] as usize, ps[k], rs[k]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_finds_neighbours_and_only_nearby_cells() {
        let mut g = Grid::new(Vec2::new(-6.0, 0.0), Vec2::new(6.0, 60.0), 0.5, 16);
        let pos = [
            Vec2::new(0.0, 10.0),
            Vec2::new(0.3, 10.2),
            Vec2::new(5.0, 50.0),
            Vec2::new(-0.2, 9.9),
        ];
        g.build(&pos, &[UnitKind::Normal; 4], &[0.25; UnitKind::COUNT]);
        let mut found = Vec::new();
        g.query(Vec2::new(0.0, 10.0), 0.5, |i| found.push(i));
        found.sort();
        assert_eq!(found, vec![0, 1, 3]);
        let mut far = Vec::new();
        g.query(Vec2::new(5.0, 50.0), 0.5, |i| far.push(i));
        assert_eq!(far, vec![2]);
    }

    #[test]
    fn out_of_bounds_positions_clamp_into_edge_cells() {
        let mut g = Grid::new(Vec2::new(-6.0, 0.0), Vec2::new(6.0, 60.0), 0.5, 4);
        let pos = [Vec2::new(-100.0, -5.0), Vec2::new(100.0, 70.0)];
        g.build(&pos, &[UnitKind::Normal; 2], &[0.25; UnitKind::COUNT]);
        let mut a = Vec::new();
        g.query(Vec2::new(-6.0, 0.0), 0.1, |i| a.push(i));
        assert_eq!(a, vec![0]);
    }
}
