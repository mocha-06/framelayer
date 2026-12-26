pub const FULL_HD: [u32; 2] = [1920, 1080];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CropKind {
    Free,
    FullHd,
    Wide(u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crop {
    pub min: [f32; 2],
    pub max: [f32; 2],
    pub kind: CropKind,
}

impl Crop {
    pub fn between(start: [f32; 2], end: [f32; 2]) -> Option<Self> {
        if !start.into_iter().chain(end).all(f32::is_finite) {
            return None;
        }
        let min = std::array::from_fn(|i| start[i].min(end[i]).clamp(0., 1.));
        let max = std::array::from_fn(|i| start[i].max(end[i]).clamp(0., 1.));
        (max[0] > min[0] && max[1] > min[1]).then_some(Self {
            min,
            max,
            kind: CropKind::Free,
        })
    }

    pub fn full_hd(center: [f32; 2], display_pixels: [u32; 2]) -> Option<Self> {
        Self::framed(center, display_pixels, CropKind::FullHd)
    }

    pub fn wide_limit([w, h]: [u32; 2]) -> u32 {
        (w / 32).min(h / 18)
    }

    pub fn framed(center: [f32; 2], pixels: [u32; 2], kind: CropKind) -> Option<Self> {
        let size = match kind {
            CropKind::Free => return None,
            CropKind::FullHd => FULL_HD,
            CropKind::Wide(n) if n > 0 && n <= Self::wide_limit(pixels) => [32 * n, 18 * n],
            CropKind::Wide(_) => return None,
        };
        if (0..2).any(|i| size[i] > pixels[i] || !center[i].is_finite()) {
            return None;
        }
        let origin: [u32; 2] = std::array::from_fn(|i| {
            let start = center[i] * pixels[i] as f32 - size[i] as f32 / 2.;
            let step = if matches!(kind, CropKind::Wide(_)) {
                2
            } else {
                1
            };
            ((start / step as f32).round() as u32).min((pixels[i] - size[i]) / step) * step
        });
        Some(Self {
            min: std::array::from_fn(|i| origin[i] as f32 / pixels[i] as f32),
            max: std::array::from_fn(|i| (origin[i] + size[i]) as f32 / pixels[i] as f32),
            kind,
        })
    }

    pub fn window_region(self, [w, h]: [u32; 2]) -> Option<crate::layout::Region> {
        if let CropKind::Wide(n) = self.kind {
            if n == 0 || n > Self::wide_limit([w, h]) {
                return None;
            }
            let [width, height] = self.source_size([w, h]);
            // The frame is already aligned. Rounding inward again can lose two pixels.
            let x = (self.min[0] * w as f32).round() as u32;
            let y = (self.min[1] * h as f32).round() as u32;
            return (x <= w - width && y <= h - height && (x | y) & 1 == 0).then_some(
                crate::layout::Region {
                    x,
                    y,
                    width,
                    height,
                },
            );
        }
        let bounds = |i: usize, n: u32| {
            let start = ((self.min[i] * n as f32 / 2.).ceil() as u32) * 2;
            let end = (self.max[i] * n as f32) as u32 & !1;
            (start, end.saturating_sub(start))
        };
        let (x, width) = bounds(0, w);
        let (y, height) = bounds(1, h);
        (width >= 2 && height >= 2).then_some(crate::layout::Region {
            x,
            y,
            width,
            height,
        })
    }

    pub fn center(self) -> [f32; 2] {
        std::array::from_fn(|i| (self.min[i] + self.max[i]) / 2.)
    }

    pub fn source_size(self, size: [u32; 2]) -> [u32; 2] {
        match self.kind {
            CropKind::FullHd => return FULL_HD,
            CropKind::Wide(n) => return [32 * n, 18 * n],
            CropKind::Free => {}
        }
        std::array::from_fn(|i| {
            (f64::from(self.max[i] - self.min[i]) * f64::from(size[i])).round() as u32
        })
    }
}

pub fn source_size(crop: Option<Crop>, full_size: [u32; 2]) -> [u32; 2] {
    crop.map_or(full_size, |crop| crop.source_size(full_size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_frame_keeps_pixel_dimensions_at_edges_and_on_retina() {
        let frame = Crop::full_hd([0.99, 0.99], [3200, 2000]).unwrap();
        assert_eq!(frame.max, [1., 1.]);
        assert_eq!(frame.source_size([1600, 1000]), FULL_HD);
        assert!(((frame.max[0] - frame.min[0]) * 3200. - 1920.).abs() < 0.01);
        assert!(((frame.max[1] - frame.min[1]) * 2000. - 1080.).abs() < 0.01);
        let frame = Crop::full_hd([0.1, 0.9], FULL_HD).unwrap();
        assert_eq!((frame.min, frame.max), ([0., 0.], [1., 1.]));
        assert!(Crop::full_hd([0.5, 0.5], [1080, 1920]).is_none());
    }

    #[test]
    fn reverse_drag_is_clamped_and_scaled_to_source_pixels() {
        let crop = Crop::between([0.75, 1.1], [0.25, 0.5]).unwrap();
        assert_eq!(crop.min, [0.25, 0.5]);
        assert_eq!(crop.max, [0.75, 1.]);
        assert_eq!(crop.source_size([2560, 1600]), [1280, 800]);
        assert!(Crop::between([-1., 0.], [-0.2, 0.8]).is_none());
        assert!(Crop::between([f32::NAN, 0.], [1., 1.]).is_none());
    }

    #[test]
    fn wide_frames_preserve_even_dimensions_and_fit_all_edges() {
        for size in [
            [1280, 720],
            [1366, 768],
            [721, 1281],
            [640, 480],
            [32, 18],
            [3840, 2160],
        ] {
            let max = Crop::wide_limit(size);
            for units in 1..=max {
                for center in [[-1., 0.], [0.5, 0.5], [1., 2.]] {
                    let crop = Crop::framed(center, size, CropKind::Wide(units)).unwrap();
                    let r = crop.window_region(size).unwrap();
                    assert_eq!(r.width * 9, r.height * 16);
                    assert_eq!(crop.source_size(size), [r.width, r.height]);
                    assert_eq!((r.x | r.y | r.width | r.height) & 1, 0);
                    assert!(r.x + r.width <= size[0] && r.y + r.height <= size[1]);
                }
            }
            assert!(Crop::framed([0.5, 0.5], size, CropKind::Wide(max + 1)).is_none());
        }
        assert!(Crop::framed([0.5, 0.5], [31, 18], CropKind::Wide(1)).is_none());
    }
}
