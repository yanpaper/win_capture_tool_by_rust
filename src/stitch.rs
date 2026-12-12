use image::RgbaImage;

/// Result of pushing a newly captured frame into `Stitcher`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StitchStep {
    Appended { dy: u32 },
    NoChange,
    MaxHeightReached,
    NoOverlapAppended,
}

/// Incrementally stitches vertically scrolled frames into a single tall `RgbaImage`.
pub struct Stitcher {
    width: u32,
    height: u32,
    max_height: u32,
    pixels: Vec<u8>,
    last_frame: RgbaImage,
    last_shift: Option<u32>,
}

impl Stitcher {
    /// Initializes the stitcher with the first captured frame.
    pub fn new(first_frame: RgbaImage, max_height: u32) -> Self {
        let (width, height) = first_frame.dimensions();
        let pixels = first_frame.as_raw().clone();
        Self {
            width,
            height,
            max_height: max_height.max(height),
            pixels,
            last_frame: first_frame,
            last_shift: None,
        }
    }

    pub fn current_height(&self) -> u32 {
        self.height
    }

    /// Consumes the stitcher and returns the final stitched `RgbaImage`.
    pub fn into_image(self) -> RgbaImage {
        RgbaImage::from_raw(self.width, self.height, self.pixels)
            .expect("stitched buffer dimensions always match width * height * 4")
    }

    /// Compares `curr` with `last_frame`, finds vertical scroll shift `dy`, and appends new rows.
    pub fn push_frame(&mut self, curr: RgbaImage) -> StitchStep {
        if self.height >= self.max_height {
            return StitchStep::MaxHeightReached;
        }
        if curr.dimensions() != self.last_frame.dimensions() {
            return StitchStep::NoChange;
        }

        let (w, h) = curr.dimensions();
        if w == 0 || h == 0 {
            return StitchStep::NoChange;
        }

        // Ignore the rightmost scrollbar column when comparing frames.
        let compare_w = if w > 100 {
            w - (w / 10).min(24)
        } else {
            w
        };
        let step_x = (compare_w / 120).max(1);

        // First check if nothing scrolled (dy = 0) across the interior band.
        if is_unchanged(&self.last_frame, &curr, compare_w, step_x) {
            return StitchStep::NoChange;
        }

        // Avoid sticky headers (top ~12%) and sticky footers (bottom ~8%) on tall enough captures.
        let top_ignore = if h >= 200 { (h * 12) / 100 } else { 0 };
        let bottom_ignore = if h >= 200 { (h * 8) / 100 } else { 0 };
        let usable_bottom = h.saturating_sub(bottom_ignore);
        let min_overlap = (h / 10).max(20).min(usable_bottom.saturating_sub(top_ignore)).max(1);
        let max_shift = usable_bottom
            .saturating_sub(top_ignore)
            .saturating_sub(min_overlap)
            .min((h * 85) / 100)
            .max(1);

        let prev_raw = self.last_frame.as_raw();
        let curr_raw = curr.as_raw();
        let stride = (w * 4) as usize;

        let mut candidates: Vec<(u32, f32)> = Vec::with_capacity(max_shift as usize);
        let mut best_mad = f32::MAX;

        for dy in 1..=max_shift {
            // Match prev[y + dy] against curr[y] for y in [top_ignore .. usable_bottom - dy].
            let y_start = top_ignore;
            let y_end = usable_bottom.saturating_sub(dy);
            if y_end <= y_start {
                break;
            }

            let rows = y_end - y_start;
            let step_y = (rows / 90).max(1);

            let mut diff_sum: u64 = 0;
            let mut sample_count: u64 = 0;

            let mut y = y_start;
            while y < y_end {
                let prev_row = ((y + dy) as usize) * stride;
                let curr_row = (y as usize) * stride;

                let mut x = 0;
                while x < compare_w {
                    let idx = (x * 4) as usize;
                    let p0 = prev_row + idx;
                    let c0 = curr_row + idx;

                    diff_sum += (prev_raw[p0] as i32 - curr_raw[c0] as i32).unsigned_abs() as u64
                        + (prev_raw[p0 + 1] as i32 - curr_raw[c0 + 1] as i32).unsigned_abs() as u64
                        + (prev_raw[p0 + 2] as i32 - curr_raw[c0 + 2] as i32).unsigned_abs() as u64;
                    sample_count += 3;
                    x += step_x;
                }
                y += step_y;
            }

            if sample_count > 0 {
                let mad = diff_sum as f32 / sample_count as f32;
                if mad < best_mad {
                    best_mad = mad;
                }
                candidates.push((dy, mad));
            }
        }

        const GOOD_MATCH_THRESHOLD: f32 = 18.0;

        if best_mad <= GOOD_MATCH_THRESHOLD && !candidates.is_empty() {
            // When low-texture bands create near-ties, prefer a shift close to `last_shift`,
            // otherwise pick the smallest MAD (and larger shift on exact ties).
            let chosen_dy = if let Some(prev_dy) = self.last_shift {
                candidates
                    .iter()
                    .filter(|(_, mad)| *mad <= best_mad + 0.5)
                    .min_by_key(|(dy, mad)| {
                        let dist = (*dy as i32 - prev_dy as i32).unsigned_abs();
                        let mad_q = (*mad * 100.0) as u32;
                        (dist, mad_q)
                    })
                    .map(|(dy, _)| *dy)
                    .unwrap_or(1)
            } else {
                candidates
                    .iter()
                    .min_by(|(dy_a, mad_a), (dy_b, mad_b)| {
                        mad_a
                            .partial_cmp(mad_b)
                            .unwrap_or(std::cmp::Ordering::Equal)
                            .then_with(|| dy_b.cmp(dy_a))
                    })
                    .map(|(dy, _)| *dy)
                    .unwrap_or(1)
            };

            let appended = self.append_bottom_rows(&curr, chosen_dy);
            self.last_frame = curr;
            self.last_shift = Some(chosen_dy);

            if appended == 0 {
                StitchStep::MaxHeightReached
            } else {
                StitchStep::Appended { dy: appended }
            }
        } else {
            // Fallback when scroll jumped further than overlap window: append full frame.
            let appended = self.append_bottom_rows(&curr, h);
            self.last_frame = curr;
            if appended == 0 {
                StitchStep::MaxHeightReached
            } else {
                StitchStep::NoOverlapAppended
            }
        }
    }

    fn append_bottom_rows(&mut self, curr: &RgbaImage, rows_from_bottom: u32) -> u32 {
        let h = curr.height();
        let rows = rows_from_bottom.min(h);
        let remaining = self.max_height.saturating_sub(self.height);
        let to_append = rows.min(remaining);
        if to_append == 0 {
            return 0;
        }

        let start_y = h - rows;
        let stride = (self.width * 4) as usize;
        let byte_start = (start_y as usize) * stride;
        let byte_len = (to_append as usize) * stride;

        self.pixels
            .extend_from_slice(&curr.as_raw()[byte_start..byte_start + byte_len]);
        self.height += to_append;
        to_append
    }
}

fn is_unchanged(prev: &RgbaImage, curr: &RgbaImage, compare_w: u32, step_x: u32) -> bool {
    let (w, h) = prev.dimensions();
    let y_start = (h * 15) / 100;
    let y_end = ((h * 85) / 100).max(y_start + 1).min(h);
    let step_y = ((y_end - y_start) / 80).max(1);

    let prev_raw = prev.as_raw();
    let curr_raw = curr.as_raw();
    let stride = (w * 4) as usize;

    let mut diff_sum: u64 = 0;
    let mut samples: u64 = 0;

    let mut y = y_start;
    while y < y_end {
        let row = (y as usize) * stride;
        let mut x = 0;
        while x < compare_w {
            let idx = row + (x * 4) as usize;
            diff_sum += (prev_raw[idx] as i32 - curr_raw[idx] as i32).unsigned_abs() as u64
                + (prev_raw[idx + 1] as i32 - curr_raw[idx + 1] as i32).unsigned_abs() as u64
                + (prev_raw[idx + 2] as i32 - curr_raw[idx + 2] as i32).unsigned_abs() as u64;
            samples += 3;
            x += step_x;
        }
        y += step_y;
    }

    if samples == 0 {
        return true;
    }
    let mad = diff_sum as f32 / samples as f32;
    mad < 1.5
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn make_synthetic_page(width: u32, height: u32) -> RgbaImage {
        let mut img = RgbaImage::new(width, height);
        for y in 0..height {
            for x in 0..width {
                // Multi-frequency deterministic pattern so rows are distinct.
                let r = ((y * 7 + x * 3) % 251) as u8;
                let g = (((y / 5) * 19 + (x / 4) * 11) % 241) as u8;
                let b = (((y * y + x * 13) / 17) % 239) as u8;
                img.put_pixel(x, y, Rgba([r, g, b, 255]));
            }
        }
        img
    }

    fn slice_viewport(page: &RgbaImage, top: u32, vh: u32) -> RgbaImage {
        let (w, _) = page.dimensions();
        let mut frame = RgbaImage::new(w, vh);
        for y in 0..vh {
            for x in 0..w {
                frame.put_pixel(x, y, *page.get_pixel(x, top + y));
            }
        }
        frame
    }

    #[test]
    fn stitches_exact_scroll_frames() {
        let page = make_synthetic_page(320, 700);
        let f1 = slice_viewport(&page, 0, 300);
        let f2 = slice_viewport(&page, 120, 300);
        let f3 = slice_viewport(&page, 260, 300);

        let mut stitcher = Stitcher::new(f1, 10_000);
        assert_eq!(stitcher.push_frame(f2), StitchStep::Appended { dy: 120 });
        assert_eq!(stitcher.push_frame(f3), StitchStep::Appended { dy: 140 });

        let stitched = stitcher.into_image();
        assert_eq!(stitched.dimensions(), (320, 560));

        for y in 0..560 {
            for x in 0..320 {
                assert_eq!(stitched.get_pixel(x, y), page.get_pixel(x, y));
            }
        }
    }

    #[test]
    fn ignores_sticky_header_and_moving_scrollbar() {
        let page = make_synthetic_page(400, 900);
        let mut f1 = slice_viewport(&page, 0, 360);
        let mut f2 = slice_viewport(&page, 150, 360);

        // Paint identical sticky header (top 30px) in both frames.
        for y in 0..30 {
            for x in 0..400 {
                let p = Rgba([245, 245, 250, 255]);
                f1.put_pixel(x, y, p);
                f2.put_pixel(x, y, p);
            }
        }

        // Paint moving scrollbar thumb in rightmost 16px.
        for y in 40..120 {
            for x in 386..400 {
                f1.put_pixel(x, y, Rgba([120, 120, 120, 255]));
            }
        }
        for y in 180..260 {
            for x in 386..400 {
                f2.put_pixel(x, y, Rgba([120, 120, 120, 255]));
            }
        }

        let mut stitcher = Stitcher::new(f1, 10_000);
        let step = stitcher.push_frame(f2);
        assert_eq!(step, StitchStep::Appended { dy: 150 });
        assert_eq!(stitcher.current_height(), 510);
    }

    #[test]
    fn detects_unchanged_bottom_frame() {
        let page = make_synthetic_page(300, 500);
        let f1 = slice_viewport(&page, 200, 300);
        let mut f2 = slice_viewport(&page, 200, 300);

        // Change only scrollbar area to verify it is still treated as NoChange.
        for y in 100..150 {
            for x in 288..300 {
                f2.put_pixel(x, y, Rgba([10, 10, 10, 255]));
            }
        }

        let mut stitcher = Stitcher::new(f1, 10_000);
        assert_eq!(stitcher.push_frame(f2), StitchStep::NoChange);
        assert_eq!(stitcher.current_height(), 300);
    }
}
