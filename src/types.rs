use image::{imageops, RgbaImage};

/// Screen capture rectangle in physical screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Default for CaptureRect {
    fn default() -> Self {
        Self {
            x: 200,
            y: 120,
            width: 900,
            height: 700,
        }
    }
}

impl CaptureRect {
    /// Returns the center point `(x, y)` of this rectangle in screen coordinates.
    pub fn center(&self) -> (i32, i32) {
        let cx = self.x.saturating_add((self.width / 2) as i32);
        let cy = self.y.saturating_add((self.height / 2) as i32);
        (cx, cy)
    }

    /// Validates that the rectangle is large enough for meaningful scroll capture.
    pub fn is_valid(&self) -> bool {
        self.width >= 20 && self.height >= 20
    }
}

/// Pixel-space crop rectangle `[left..right, top..bottom]` on an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CropRect {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl CropRect {
    /// Creates a crop rectangle covering the entire image.
    pub fn full(width: u32, height: u32) -> Self {
        Self {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        }
    }

    pub fn width(&self) -> u32 {
        self.right.saturating_sub(self.left)
    }

    pub fn height(&self) -> u32 {
        self.bottom.saturating_sub(self.top)
    }

    /// Clamps coordinates within `[0..max_w, 0..max_h]` while guaranteeing at least 1x1 pixel.
    pub fn clamp(&mut self, max_w: u32, max_h: u32) {
        if max_w == 0 || max_h == 0 {
            self.left = 0;
            self.top = 0;
            self.right = 0;
            self.bottom = 0;
            return;
        }

        self.left = self.left.min(max_w.saturating_sub(1));
        self.top = self.top.min(max_h.saturating_sub(1));
        self.right = self.right.clamp(self.left + 1, max_w);
        self.bottom = self.bottom.clamp(self.top + 1, max_h);
    }

    /// Produces a cropped copy of `img` using clamped coordinates.
    pub fn apply_to(&self, img: &RgbaImage) -> RgbaImage {
        let mut clamped = *self;
        clamped.clamp(img.width(), img.height());
        let w = clamped.width().max(1);
        let h = clamped.height().max(1);
        imageops::crop_imm(img, clamped.left, clamped.top, w, h).to_image()
    }
}

/// User-configurable scrolling capture parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureSettings {
    /// Number of mouse wheel notches per scroll step (positive = scroll down).
    pub scroll_notches: i32,
    /// Delay after each scroll before capturing the next frame (milliseconds).
    pub scroll_delay_ms: u64,
    /// Maximum number of frames to capture before stopping automatically.
    pub max_frames: usize,
    /// Maximum stitched image height in pixels.
    pub max_height: u32,
    /// Stop automatically after this many consecutive unchanged frames (0 disables auto-stop).
    pub auto_stop_same_frames: usize,
}

impl Default for CaptureSettings {
    fn default() -> Self {
        Self {
            scroll_notches: 4,
            scroll_delay_ms: 300,
            max_frames: 80,
            max_height: 30_000,
            auto_stop_same_frames: 2,
        }
    }
}

/// Why a scroll capture session terminated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopReason {
    UserEsc,
    ReachedBottom,
    MaxLimit,
    Error(String),
}

impl StopReason {
    pub fn label_ko(&self) -> String {
        match self {
            StopReason::UserEsc => "ESC 키로 스크롤을 종료했습니다.".to_string(),
            StopReason::ReachedBottom => "페이지 끝에 도달하여 자동 종료되었습니다.".to_string(),
            StopReason::MaxLimit => "최대 프레임/높이 제한에 도달하여 종료되었습니다.".to_string(),
            StopReason::Error(msg) => format!("캡처 중 오류가 발생했습니다: {msg}"),
        }
    }
}

/// Final output of a scroll capture session.
#[derive(Debug, Clone)]
pub struct CaptureOutcome {
    pub image: RgbaImage,
    pub frame_count: usize,
    pub stopped_reason: StopReason,
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn crop_rect_clamp_and_apply() {
        let mut img = RgbaImage::new(100, 80);
        for y in 0..80 {
            for x in 0..100 {
                img.put_pixel(x, y, Rgba([x as u8, y as u8, 200, 255]));
            }
        }

        let mut crop = CropRect {
            left: 10,
            top: 20,
            right: 200,
            bottom: 120,
        };
        crop.clamp(100, 80);
        assert_eq!(crop, CropRect { left: 10, top: 20, right: 100, bottom: 80 });

        let cropped = crop.apply_to(&img);
        assert_eq!(cropped.dimensions(), (90, 60));
        assert_eq!(*cropped.get_pixel(0, 0), Rgba([10, 20, 200, 255]));
        assert_eq!(*cropped.get_pixel(89, 59), Rgba([99, 79, 200, 255]));
    }
}
