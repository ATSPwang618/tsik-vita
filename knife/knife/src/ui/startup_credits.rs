//! Vita-only contributor card, played after the TYPE-MOON logo.

// The intro update supplies time in 60 Hz frame units, not render frame counts.
const FADE_IN: f64 = 3.0 * 60.0;
const HOLD_END: f64 = FADE_IN + 4.0 * 60.0;
const FADE_OUT: f64 = 2.0 * 60.0;
const END: f64 = HOLD_END + FADE_OUT;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Credits {
    elapsed: f64,
}

impl Credits {
    pub fn new() -> Self {
        Self { elapsed: 0.0 }
    }

    pub fn alpha(self) -> f32 {
        if self.elapsed < FADE_IN {
            (self.elapsed / FADE_IN) as f32
        } else if self.elapsed <= HOLD_END {
            1.0
        } else {
            ((END - self.elapsed) / FADE_OUT) as f32
        }
    }

    /// Return true only when the full 9-second sequence is complete.
    pub fn advance(&mut self, frames: f32) -> bool {
        self.elapsed = (self.elapsed + f64::from(frames.max(0.0))).min(END);
        self.elapsed == END
    }
}

#[cfg(target_os = "vita")]
pub(super) fn load(r: &knife_render::Renderer) -> anyhow::Result<knife_render::TexRef> {
    const PATH: &str = "app0:/startup/logo01.png";
    let file = std::fs::File::open(PATH)?;
    let mut png =
        image::ImageReader::with_format(std::io::BufReader::new(file), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(960);
    limits.max_image_height = Some(544);
    limits.max_alloc = Some(8 * 1024 * 1024);
    png.limits(limits);
    let pixels = png.decode()?.into_rgba8();
    let (width, height) = pixels.dimensions();
    r.try_upload(
        width,
        height,
        knife_render::Upload::Rgba8(pixels.as_raw()),
        "VPK startup credits",
    )
}

#[cfg(target_os = "vita")]
pub(super) fn draw_rect(w: f32, h: f32, texture: &knife_render::TexRef) -> [f32; 4] {
    let (tw, th) = (texture.width as f32, texture.height as f32);
    let scale = (w / tw).min(h / th);
    let (tw, th) = (tw * scale, th * scale);
    [(w - tw) * 0.5, (h - th) * 0.5, tw, th]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_seconds_in_four_seconds_visible_two_seconds_out() {
        let mut credits = Credits::new();
        assert_eq!(credits.alpha(), 0.0);
        assert!(!credits.advance(90.0));
        assert_eq!(credits.alpha(), 0.5);
        assert!(!credits.advance(90.0));
        assert_eq!(credits.alpha(), 1.0);
        assert!(!credits.advance(240.0));
        assert_eq!(credits.alpha(), 1.0);
        assert!(!credits.advance(60.0));
        assert_eq!(credits.alpha(), 0.5);
        assert!(!credits.advance(59.0));
        assert!(credits.advance(1.0));
        assert_eq!(credits.alpha(), 0.0);
    }

    #[test]
    fn variable_frame_steps_carry_time_through_each_boundary() {
        let mut credits = Credits::new();
        for _ in 0..215 {
            assert!(!credits.advance(2.5));
        }
        assert!(credits.alpha() > 0.0);
        assert!(credits.advance(2.5));
        assert_eq!(credits.alpha(), 0.0);
    }
}
