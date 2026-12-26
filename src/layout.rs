use crate::{
    crop::{self, Crop},
    resolution::Resolution,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub source: usize,
    pub crop: Option<Crop>,
    pub depth: usize,
    pub position: [f32; 2],
    pub scale: f32,
}

impl Layer {
    pub fn new(source: usize, slot: usize) -> Self {
        Self {
            source,
            crop: None,
            depth: slot,
            position: if slot == 0 {
                [0., 0.]
            } else {
                [0.73, 0.72 - (slot - 1) as f32 * 0.28]
            },
            scale: if slot == 0 { 1. } else { 0.25 },
        }
    }

    pub fn capture_size(&self, source: [u32; 2]) -> [u32; 2] {
        Resolution::Auto.output_size(crop::source_size(self.crop, source))
    }

    pub fn region(&self, [w, h]: [u32; 2], [sw, sh]: [u32; 2]) -> Region {
        let fit = (w as f32 / sw as f32).min(h as f32 / sh as f32) * self.scale;
        let even = |n: f32| (n / 2.).round() as u32 * 2;
        let width = even(sw as f32 * fit).clamp(2, w);
        let height = even(sh as f32 * fit).clamp(2, h);
        Region {
            width,
            height,
            x: even(self.position[0] * w as f32).min(w - width),
            y: even(self.position[1] * h as f32).min(h - height),
        }
    }
}

pub fn swap_inputs(layers: &mut [Layer], a: usize, b: usize) {
    let [first, second] = layers
        .get_disjoint_mut([a, b])
        .expect("distinct source rows");
    std::mem::swap(&mut first.source, &mut second.source);
    std::mem::swap(&mut first.crop, &mut second.crop);
}

pub fn reorder(layers: &mut [Layer], slot: usize, front: bool) {
    let old = layers[slot].depth;
    let last = layers.len() - 1;
    for layer in layers.iter_mut() {
        if front && layer.depth > old {
            layer.depth -= 1;
        }
        if !front && layer.depth < old {
            layer.depth += 1;
        }
    }
    layers[slot].depth = if front { last } else { 0 };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone)]
pub struct Layout {
    pub size: [u32; 2],
    pub areas: Vec<(usize, Region)>,
    pub window_crops: Vec<Option<Region>>,
}

impl Layout {
    pub fn new(
        size: [u32; 2],
        layers: &[Layer],
        grid: crate::grid::Grid,
        source_size: impl Fn(usize) -> [u32; 2],
    ) -> Self {
        let cells = if size[0].min(size[1]) >= 4 {
            grid.cells(layers.len())
        } else {
            0
        };
        let mut areas: Vec<_> = layers
            .iter()
            .enumerate()
            .map(|(slot, l)| {
                let input = if slot == 0 {
                    size
                } else {
                    l.capture_size(source_size(l.source))
                };
                let region = if slot < cells {
                    grid.fit(slot, cells, size, input)
                } else {
                    l.region(size, input)
                };
                (slot, region)
            })
            .collect();
        areas.sort_by_key(|(slot, _)| (*slot >= cells, layers[*slot].depth));
        Self {
            size,
            areas,
            window_crops: vec![None; layers.len()],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_main_exchanges_only_the_video_and_crop() {
        for source in [7, 8] {
            let mut layers = [Layer::new(7, 0), Layer::new(9, 1), Layer::new(source, 2)];
            layers[0].crop = Crop::full_hd([0.5, 0.5], [3840, 2160]);
            layers[2].crop = Crop::between([0., 0.], [0.25, 1.]);
            layers[2].position = [0.1, 0.4];
            layers[2].scale = 0.4;
            reorder(&mut layers, 2, false);
            let before = layers;
            swap_inputs(&mut layers, 0, 2);
            assert_eq!(
                layers[0],
                Layer {
                    source,
                    crop: before[2].crop,
                    ..before[0]
                }
            );
            assert_eq!(layers[1], before[1]);
            assert_eq!(
                layers[2],
                Layer {
                    source: 7,
                    crop: before[0].crop,
                    ..before[2]
                }
            );
            swap_inputs(&mut layers, 0, 2);
            assert_eq!(layers, before);
        }
    }

    #[test]
    fn insets_fit_inside_landscape_and_portrait_canvases() {
        for size in [[1920, 1080], [1080, 1920]] {
            let layers: Vec<_> = (0..4).map(|i| Layer::new(i, i)).collect();
            let layout = Layout::new(size, &layers, Default::default(), |_| size);
            for (_, r) in &layout.areas[1..] {
                assert!(r.x + r.width <= size[0] && r.y + r.height <= size[1]);
                assert_eq!((r.x | r.y | r.width | r.height) & 1, 0);
            }
            let upper = layout.areas[2].1;
            assert!(upper.y + upper.height < layout.areas[1].1.y);
        }
    }

    #[test]
    fn same_display_has_independent_crops_and_stable_stream_slots() {
        let mut layers = [Layer::new(7, 0), Layer::new(7, 1), Layer::new(7, 2)];
        layers[1].crop = Crop::between([0., 0.], [0.5, 1.]);
        layers[1].scale = 0.5;
        layers[1].position = [1., 1.];
        layers[2].crop = Crop::full_hd([0.5, 0.5], [3840, 2160]);
        reorder(&mut layers, 1, false);
        reorder(&mut layers, 0, true);
        let layout = Layout::new([1920, 1080], &layers, Default::default(), |_| [1920, 1080]);
        assert_eq!(
            layout.areas.iter().map(|a| a.0).collect::<Vec<_>>(),
            [1, 2, 0]
        );
        assert_eq!(
            layout.areas[0].1,
            Region {
                x: 1440,
                y: 540,
                width: 480,
                height: 540
            }
        );
        assert_eq!(layout.areas[1].1.width, 480);
        assert!(layers[0].crop.is_none());
    }
}
