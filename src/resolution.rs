#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(isize)]
pub enum Resolution {
    Auto = 0,
    Hd = 720,
    FullHd = 1080,
    Qhd = 1440,
    Uhd = 2160,
}

impl Resolution {
    pub const ALL: [Self; 5] = [Self::Auto, Self::Hd, Self::FullHd, Self::Qhd, Self::Uhd];

    pub fn from_preference(value: isize) -> Self {
        Self::ALL
            .into_iter()
            .find(|&mode| mode as isize == value)
            .unwrap_or(Self::Auto)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "自動",
            Self::Hd => "720p",
            Self::FullHd => "1080p",
            Self::Qhd => "1440p",
            Self::Uhd => "4K UHD",
        }
    }

    pub fn output_size(self, [w, h]: [u32; 2]) -> [u32; 2] {
        let [long, short] = match self {
            Self::Auto => {
                let scale = (1920.0 / w.max(1) as f64)
                    .min(1080.0 / h.max(1) as f64)
                    .min(1.0);
                return [w, h].map(|n| (((n as f64 * scale).round() as u32) & !1).max(2));
            }
            Self::Hd => [1280, 720],
            Self::FullHd => [1920, 1080],
            Self::Qhd => [2560, 1440],
            Self::Uhd => [3840, 2160],
        };
        if w < h { [short, long] } else { [long, short] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_size_keeps_previous_bounds_and_even_dimensions() {
        assert_eq!(Resolution::Auto.output_size([3840, 2160]), [1920, 1080]);
        assert_eq!(Resolution::Auto.output_size([1440, 2560]), [608, 1080]);
        assert_eq!(Resolution::Auto.output_size([641, 479]), [640, 478]);
    }

    #[test]
    fn fixed_canvas_follows_source_orientation_even_for_small_windows() {
        for (mode, w, h) in [
            (Resolution::Hd, 1280, 720),
            (Resolution::FullHd, 1920, 1080),
            (Resolution::Qhd, 2560, 1440),
            (Resolution::Uhd, 3840, 2160),
        ] {
            assert_eq!(mode.output_size([640, 480]), [w, h]);
            assert_eq!(mode.output_size([480, 640]), [h, w]);
            assert_eq!(Resolution::from_preference(mode as isize), mode);
        }
        assert_eq!(Resolution::from_preference(0), Resolution::Auto);
        assert_eq!(Resolution::from_preference(-1), Resolution::Auto);
    }
}
