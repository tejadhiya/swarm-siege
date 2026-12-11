//! Seek steering: allies drift sideways toward the enemy crowd ahead of
//! them and enemies drift toward the ally crowd ahead of them, so the two
//! swarms actually meet instead of walking past each other in separate
//! columns (the genre's "mobs converge" feel).
//!
//! Cheap and allocation-free: each team's weight is binned into a coarse
//! lateral × lane grid (`seek_cell_x` × `seek_cell_z`), then each unit looks
//! at a small window of cells ahead of it and steers toward the best one.

use glam::Vec2;

use crate::units::UnitPool;

#[derive(Debug, Clone)]
pub struct SeekGrid {
    cols: usize,
    rows: usize,
    cell_x: f32,
    cell_z: f32,
    half_w: f32,
    weight: Vec<u32>,
    /// Per-cell steering target x (NaN = nothing to chase), filled by `steer`.
    target: Vec<f32>,
    /// Cell index of each unit of the pool last passed to `build`.
    unit_cell: Vec<u32>,
}

impl SeekGrid {
    pub fn new(half_w: f32, lane_len: f32, cell_x: f32, cell_z: f32, max_units: usize) -> Self {
        let cols = ((2.0 * half_w / cell_x).ceil() as usize).max(1);
        let rows = ((lane_len / cell_z).ceil() as usize + 1).max(1);
        Self {
            cols,
            rows,
            cell_x,
            cell_z,
            half_w,
            weight: vec![0; cols * rows],
            target: vec![f32::NAN; cols * rows],
            unit_cell: Vec::with_capacity(max_units),
        }
    }

    #[inline]
    fn cell(&self, p: Vec2) -> (usize, usize) {
        let c = ((p.x + self.half_w) / self.cell_x).floor();
        let r = (p.y / self.cell_z).floor();
        (
            (c.max(0.0) as usize).min(self.cols - 1),
            (r.max(0.0) as usize).min(self.rows - 1),
        )
    }

    /// Bin a pool's soldiers. Three linear passes worth of work, no allocation.
    pub fn build(&mut self, pool: &UnitPool) {
        self.weight.fill(0);
        self.unit_cell.clear();
        for i in 0..pool.len() {
            let (c, r) = self.cell(pool.pos[i]);
            let k = r * self.cols + c;
            self.unit_cell.push(k as u32);
            self.weight[k] = self.weight[k].saturating_add(pool.weight[i]);
        }
    }

    /// Nudge `pool`'s lateral velocity toward the heaviest nearby cell of
    /// `self` (the opposing team). `own` is the pool's own grid, built from
    /// `pool` this tick (same cell layout), which already knows each unit's cell.
    /// Searches within `rows_ahead` rows in direction
    /// `dir` (+1 = toward larger z) and `±cols_side` columns.
    ///
    /// The search runs once per coarse cell (a few hundred), not per unit;
    /// every unit in a cell shares that cell's target.
    #[allow(clippy::too_many_arguments)]
    pub fn steer(
        &mut self,
        own: &SeekGrid,
        pool: &mut UnitPool,
        dir: i32,
        rows_ahead: usize,
        cols_side: usize,
        strength: f32,
    ) {
        if strength <= 0.0 || pool.is_empty() {
            return;
        }
        let total: u64 = self.weight.iter().map(|&w| w as u64).sum();
        if total == 0 {
            return;
        }
        for r in 0..self.rows {
            for c in 0..self.cols {
                let mut best = 0.0f32;
                let mut best_c = usize::MAX;
                let c0 = c.saturating_sub(cols_side);
                let c1 = (c + cols_side).min(self.cols - 1);
                for k in 0..=rows_ahead {
                    let rr = r as i32 + dir * k as i32;
                    if rr < 0 || rr as usize >= self.rows {
                        break;
                    }
                    let row = rr as usize * self.cols;
                    for cc in c0..=c1 {
                        let w = self.weight[row + cc];
                        if w == 0 {
                            continue;
                        }
                        let d = (cc as f32 - c as f32).abs() + k as f32;
                        let score = w as f32 / (1.0 + d);
                        if score > best {
                            best = score;
                            best_c = cc;
                        }
                    }
                }
                self.target[r * self.cols + c] = if best_c == usize::MAX {
                    f32::NAN
                } else {
                    -self.half_w + (best_c as f32 + 0.5) * self.cell_x
                };
            }
        }
        let n = pool.len().min(own.unit_cell.len());
        for ((p, v), &k) in pool.pos[..n]
            .iter()
            .zip(pool.vel[..n].iter_mut())
            .zip(&own.unit_cell[..n])
        {
            let tx = self.target[k as usize];
            if !tx.is_nan() {
                v.x += (tx - p.x).clamp(-1.0, 1.0) * strength;
            }
        }
    }
}
