use image::{imageops, Rgba, RgbaImage};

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

    pub fn contains(&self, x: i32, y: i32) -> bool {
        let right = self.x.saturating_add(self.width as i32);
        let bottom = self.y.saturating_add(self.height as i32);
        x >= self.x && x < right && y >= self.y && y < bottom
    }
}

/// A visible top-level window candidate ordered front-to-back in Z-order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowCandidate {
    pub rect: CaptureRect,
    pub title: String,
}

/// Returns the index of the topmost window candidate containing `(x, y)`.
pub fn hit_test_window_candidates(
    candidates: &[WindowCandidate],
    x: i32,
    y: i32,
) -> Option<usize> {
    candidates.iter().position(|c| c.rect.contains(x, y))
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

/// Applies block-averaged pixelation (mosaic) only within `region` on `img`.
pub fn apply_mosaic(img: &mut RgbaImage, mut region: CropRect, block_size: u32) {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return;
    }

    region.clamp(w, h);
    let bs = block_size.max(2);

    let mut by = region.top;
    while by < region.bottom {
        let by_end = (by + bs).min(region.bottom);
        let mut bx = region.left;
        while bx < region.right {
            let bx_end = (bx + bs).min(region.right);
            let mut sum_r: u64 = 0;
            let mut sum_g: u64 = 0;
            let mut sum_b: u64 = 0;
            let mut sum_a: u64 = 0;
            let mut count: u64 = 0;

            for y in by..by_end {
                for x in bx..bx_end {
                    let p = img.get_pixel(x, y).0;
                    sum_r += p[0] as u64;
                    sum_g += p[1] as u64;
                    sum_b += p[2] as u64;
                    sum_a += p[3] as u64;
                    count += 1;
                }
            }

            if count > 0 {
                let avg = Rgba([
                    (sum_r / count) as u8,
                    (sum_g / count) as u8,
                    (sum_b / count) as u8,
                    (sum_a / count) as u8,
                ]);
                for y in by..by_end {
                    for x in bx..bx_end {
                        img.put_pixel(x, y, avg);
                    }
                }
            }

            bx += bs;
        }
        by += bs;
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

/// Why a capture session terminated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopReason {
    UserEsc,
    ReachedBottom,
    MaxLimit,
    SingleCapture(String),
    Error(String),
}

impl StopReason {
    pub fn label_ko(&self) -> String {
        match self {
            StopReason::UserEsc => "ESC 키로 스크롤을 종료했습니다.".to_string(),
            StopReason::ReachedBottom => "페이지 끝에 도달하여 자동 종료되었습니다.".to_string(),
            StopReason::MaxLimit => "최대 프레임/높이 제한에 도달하여 종료되었습니다.".to_string(),
            StopReason::SingleCapture(msg) => msg.clone(),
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

    #[test]
    fn mosaic_pixelates_only_selected_region() {
        let mut img = RgbaImage::new(20, 20);
        for y in 0..20 {
            for x in 0..20 {
                // High-contrast checkerboard inside and outside
                let v = if (x + y) % 2 == 0 { 200 } else { 40 };
                img.put_pixel(x, y, Rgba([v, v, v, 255]));
            }
        }
        let original = img.clone();

        let region = CropRect {
            left: 4,
            top: 4,
            right: 12,
            bottom: 12,
        };
        apply_mosaic(&mut img, region, 4);

        // Inside 4x4 block [4..8, 4..8]: all pixels must equal the block average (120)
        for y in 4..8 {
            for x in 4..8 {
                assert_eq!(*img.get_pixel(x, y), Rgba([120, 120, 120, 255]));
            }
        }

        // Outside the selected region: pixels must remain completely untouched
        for y in 0..20 {
            for x in 0..20 {
                if x < 4 || x >= 12 || y < 4 || y >= 12 {
                    assert_eq!(img.get_pixel(x, y), original.get_pixel(x, y));
                }
            }
        }
    }

    #[test]
    fn window_hit_test_respects_z_order() {
        let candidates = vec![
            WindowCandidate {
                rect: CaptureRect {
                    x: 100,
                    y: 100,
                    width: 200,
                    height: 150,
                },
                title: "Front".to_string(),
            },
            WindowCandidate {
                rect: CaptureRect {
                    x: 50,
                    y: 50,
                    width: 400,
                    height: 300,
                },
                title: "Back".to_string(),
            },
        ];

        assert_eq!(hit_test_window_candidates(&candidates, 150, 150), Some(0));
        assert_eq!(hit_test_window_candidates(&candidates, 60, 60), Some(1));
        assert_eq!(hit_test_window_candidates(&candidates, 10, 10), None);
    }
}
