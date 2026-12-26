//! Scene-local split configuration. Slots before the insets form the grid.
use crate::layout::Region;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Arrangement {
    #[default]
    Overlay,
    Grid,
    Hybrid(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    pub mode: Arrangement,
    pub ratios: [u32; 2],
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            mode: Arrangement::Overlay,
            ratios: [50, 50],
        }
    }
}

impl Grid {
    pub fn cells(self, count: usize) -> usize {
        match self.mode {
            Arrangement::Overlay => 0,
            _ if count < 2 => 0,
            Arrangement::Grid => count,
            Arrangement::Hybrid(n) => count.saturating_sub(n).max(2),
        }
    }

    pub fn normalize(&mut self, count: usize) {
        self.mode = match self.mode {
            _ if count < 2 => Arrangement::Overlay,
            Arrangement::Hybrid(_) if count == 2 => Arrangement::Grid,
            Arrangement::Hybrid(n) => Arrangement::Hybrid(n.min(count - 2)),
            other => other,
        };
    }

    pub fn role(self, slot: usize, count: usize) -> String {
        let cells = self.cells(count);
        if slot == 0 {
            "メイン".into()
        } else if slot < cells {
            format!("枠 {}", slot + 1)
        } else {
            format!("ワイプ {}", slot + 1 - cells.max(1))
        }
    }

    pub fn fit(self, slot: usize, cells: usize, [w, h]: [u32; 2], [sw, sh]: [u32; 2]) -> Region {
        let split = |n: u32, percent: u32| ((n * percent + 100) / 200 * 2).clamp(2, n - 2);
        let x = split(w, self.ratios[0]);
        let y = split(h, self.ratios[1]);
        let right = if cells == 4 { slot % 2 == 1 } else { slot > 0 };
        let stacked = cells == 4 || (cells == 3 && right);
        let bottom = stacked && slot >= 2;
        let cw = if right { w - x } else { x };
        let ch = if bottom {
            h - y
        } else if stacked {
            y
        } else {
            h
        };
        let scale = (cw as f64 / sw as f64).min(ch as f64 / sh as f64);
        let even = |n: u32| ((n as f64 * scale / 2.).round() as u32 * 2).max(2);
        let width = even(sw);
        let height = even(sh);
        Region {
            x: (if right { x } else { 0 }) + (cw - width) / 4 * 2,
            y: (if bottom { y } else { 0 }) + (ch - height) / 4 * 2,
            width,
            height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_split_modes_stay_inside_disjoint_even_cells() {
        for size in [[1920, 1080], [1080, 1920]] {
            for ratios in [[15, 85], [50, 50], [73, 29], [85, 15]] {
                let grid = Grid {
                    mode: Arrangement::Grid,
                    ratios,
                };
                for n in 2..=4 {
                    let mut seen: Vec<Region> = Vec::new();
                    for (slot, source) in [[1920, 1080], [720, 1440], [640, 480], [1200, 300]]
                        .into_iter()
                        .take(n)
                        .enumerate()
                    {
                        let r = grid.fit(slot, n, size, source);
                        assert!(r.x + r.width <= size[0] && r.y + r.height <= size[1]);
                        assert_eq!((r.x | r.y | r.width | r.height) & 1, 0);
                        assert!(r.width >= 2 && r.height >= 2);
                        for a in &seen {
                            assert!(
                                r.x >= a.x + a.width
                                    || r.y >= a.y + a.height
                                    || r.x + r.width <= a.x
                                    || r.y + r.height <= a.y
                            );
                        }
                        seen.push(r);
                    }
                }
            }
        }
    }
}
