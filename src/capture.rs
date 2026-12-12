use std::mem::size_of;
use std::ptr::null_mut;
use std::thread;
use std::time::{Duration, Instant};

use image::{imageops, RgbaImage};
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MonitorFromWindow, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetActiveWindow, GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_WHEEL,
    MOUSEINPUT, VK_ESCAPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetAncestor, GetCursorPos, GetSystemMetrics, GetWindowLongW,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, IsIconic, IsWindowVisible, SetCursorPos,
    SetForegroundWindow, SetWindowPos, ShowWindow, WindowFromPoint, GA_ROOT, GWL_EXSTYLE,
    HWND_NOTOPMOST, HWND_TOPMOST, SM_CMONITORS, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE,
    SW_RESTORE, SW_SHOW, WHEEL_DELTA, WS_EX_TOOLWINDOW,
};

use crate::stitch::{StitchStep, Stitcher};
use crate::types::{CaptureOutcome, CaptureRect, CaptureSettings, StopReason, WindowCandidate};

/// Enables Per-Monitor v2 DPI awareness so physical pixel coordinates match GDI capture.
pub fn enable_dpi_awareness() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Finds the application's main Win32 window handle (`HWND` as `usize`).
pub fn find_app_window(title: &str) -> usize {
    unsafe {
        let active = GetActiveWindow();
        if !active.is_null() {
            return active as usize;
        }
        let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        FindWindowW(null_mut(), wide.as_ptr()) as usize
    }
}

/// Hides the given Win32 window immediately without pausing the eframe/winit event loop.
pub fn hide_window(hwnd_raw: usize) {
    if hwnd_raw != 0 {
        unsafe {
            ShowWindow(hwnd_raw as HWND, SW_HIDE);
        }
    }
}

/// Restores, raises, and focuses the given Win32 window from any background thread.
pub fn restore_and_focus_window(hwnd_raw: usize) {
    if hwnd_raw != 0 {
        let hwnd = hwnd_raw as HWND;
        unsafe {
            ShowWindow(hwnd, SW_SHOW);
            ShowWindow(hwnd, SW_RESTORE);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            SetWindowPos(
                hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            SetForegroundWindow(hwnd);
            InvalidateRect(hwnd, null_mut(), 0);
        }
    }
}

/// Returns the number of display monitors currently attached to the desktop.
pub fn monitor_count() -> usize {
    unsafe { GetSystemMetrics(SM_CMONITORS).max(1) as usize }
}

/// Returns the bounding rectangle of the monitor hosting `hwnd_raw` (or cursor fallback).
pub fn current_monitor_rect(hwnd_raw: usize) -> CaptureRect {
    unsafe {
        let hmon = if hwnd_raw != 0 {
            MonitorFromWindow(hwnd_raw as HWND, MONITOR_DEFAULTTONEAREST)
        } else {
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)
        };

        if !hmon.is_null() {
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(hmon, &mut info) != 0 {
                let r = info.rcMonitor;
                let w = r.right - r.left;
                let h = r.bottom - r.top;
                if w > 0 && h > 0 {
                    return CaptureRect {
                        x: r.left,
                        y: r.top,
                        width: w as u32,
                        height: h as u32,
                    };
                }
            }
        }
    }
    virtual_screen_rect()
}

/// Returns the bounding rectangle of the entire Windows virtual screen.
pub fn virtual_screen_rect() -> CaptureRect {
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let width = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1) as u32;
        let height = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1) as u32;
        CaptureRect {
            x,
            y,
            width,
            height,
        }
    }
}

/// Crops `target` out of a full virtual-screen `screenshot`.
pub fn crop_from_virtual_screenshot(
    screenshot: &RgbaImage,
    virt: CaptureRect,
    target: CaptureRect,
) -> RgbaImage {
    let (sw, sh) = screenshot.dimensions();
    if sw == 0 || sh == 0 {
        return RgbaImage::new(1, 1);
    }

    let rel_x = target.x.saturating_sub(virt.x).clamp(0, sw as i32 - 1) as u32;
    let rel_y = target.y.saturating_sub(virt.y).clamp(0, sh as i32 - 1) as u32;
    let cw = target.width.min(sw.saturating_sub(rel_x)).max(1);
    let ch = target.height.min(sh.saturating_sub(rel_y)).max(1);
    imageops::crop_imm(screenshot, rel_x, rel_y, cw, ch).to_image()
}

struct EnumContext {
    virt: CaptureRect,
    out: Vec<WindowCandidate>,
}

/// Enumerates visible top-level windows ordered front-to-back in Z-order.
pub fn enumerate_visible_windows(virt: CaptureRect) -> Vec<WindowCandidate> {
    let mut ctx = EnumContext {
        virt,
        out: Vec::new(),
    };
    unsafe {
        EnumWindows(
            Some(enum_window_proc),
            &mut ctx as *mut EnumContext as LPARAM,
        );
    }
    ctx.out
}

unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
    let ctx = &mut *(lparam as *mut EnumContext);

    if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
        return 1;
    }

    // Skip cloaked UWP / background desktop windows.
    let mut cloaked: u32 = 0;
    let cloak_res = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED as u32,
        &mut cloaked as *mut u32 as *mut _,
        size_of::<u32>() as u32,
    );
    if cloak_res == 0 && cloaked != 0 {
        return 1;
    }

    let title_len = GetWindowTextLengthW(hwnd);
    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOOLWINDOW) != 0 && title_len == 0 {
        return 1;
    }

    let mut rect: RECT = std::mem::zeroed();
    let dwm_res = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS as u32,
        &mut rect as *mut RECT as *mut _,
        size_of::<RECT>() as u32,
    );
    if dwm_res != 0 && GetWindowRect(hwnd, &mut rect) == 0 {
        return 1;
    }

    let vx1 = ctx.virt.x;
    let vy1 = ctx.virt.y;
    let vx2 = ctx.virt.x.saturating_add(ctx.virt.width as i32);
    let vy2 = ctx.virt.y.saturating_add(ctx.virt.height as i32);

    let left = rect.left.max(vx1);
    let top = rect.top.max(vy1);
    let right = rect.right.min(vx2);
    let bottom = rect.bottom.min(vy2);

    if right - left < 30 || bottom - top < 30 {
        return 1;
    }

    let title = if title_len > 0 {
        let mut buf = vec![0u16; (title_len as usize) + 1];
        let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..copied.max(0) as usize])
    } else {
        "창".to_string()
    };

    ctx.out.push(WindowCandidate {
        rect: CaptureRect {
            x: left,
            y: top,
            width: (right - left) as u32,
            height: (bottom - top) as u32,
        },
        title,
    });

    1
}

/// Captures a screen rectangle into an `RgbaImage` using Win32 GDI `BitBlt`.
pub fn capture_rect(rect: CaptureRect) -> Result<RgbaImage, String> {
    if rect.width == 0 || rect.height == 0 {
        return Err("캡처 영역의 크기가 0입니다.".to_string());
    }

    let w = rect.width as i32;
    let h = rect.height as i32;

    unsafe {
        let screen_dc = GetDC(null_mut());
        if screen_dc.is_null() {
            return Err("화면 DC를 가져오지 못했습니다.".to_string());
        }

        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_null() {
            ReleaseDC(null_mut(), screen_dc);
            return Err("호환 DC 생성에 실패했습니다.".to_string());
        }

        let bmp = CreateCompatibleBitmap(screen_dc, w, h);
        if bmp.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(null_mut(), screen_dc);
            return Err("비트맵 생성에 실패했습니다.".to_string());
        }

        let old_obj = SelectObject(mem_dc, bmp);
        let blt_ok = BitBlt(
            mem_dc,
            0,
            0,
            w,
            h,
            screen_dc,
            rect.x,
            rect.y,
            SRCCOPY | CAPTUREBLT,
        );

        let mut rgba = vec![0u8; (rect.width as usize) * (rect.height as usize) * 4];
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h; // Top-down DIB
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;

        let scan_lines = if blt_ok != 0 {
            GetDIBits(
                mem_dc,
                bmp,
                0,
                rect.height,
                rgba.as_mut_ptr() as *mut _,
                &mut bi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        SelectObject(mem_dc, old_obj);
        DeleteObject(bmp);
        DeleteDC(mem_dc);
        ReleaseDC(null_mut(), screen_dc);

        if blt_ok == 0 || scan_lines == 0 {
            return Err("화면 비트맵 복사에 실패했습니다.".to_string());
        }

        // Convert BGRA (Windows DIB) -> RGBA and force opaque alpha.
        for px in rgba.chunks_exact_mut(4) {
            px.swap(0, 2);
            px[3] = 255;
        }

        RgbaImage::from_raw(rect.width, rect.height, rgba)
            .ok_or_else(|| "캡처 이미지 버퍼 변환에 실패했습니다.".to_string())
    }
}

/// Moves the cursor over `(x, y)` and brings the root window at that point to the foreground.
pub fn focus_window_at(x: i32, y: i32) {
    unsafe {
        let pt = POINT { x, y };
        let hwnd = WindowFromPoint(pt);
        if !hwnd.is_null() {
            let root = GetAncestor(hwnd, GA_ROOT);
            let target = if !root.is_null() { root } else { hwnd };
            SetForegroundWindow(target);
        }
        SetCursorPos(x, y);
    }
}

/// Sends a vertical mouse-wheel scroll event downward at the current cursor position.
pub fn send_scroll_down(notches: i32) {
    let notches = notches.max(1);
    let delta = -(notches * WHEEL_DELTA as i32);

    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: delta as u32,
                dwFlags: MOUSEEVENTF_WHEEL,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };

    unsafe {
        SendInput(1, &input, size_of::<INPUT>() as i32);
    }
}

/// Clears any latched `VK_ESCAPE` toggle bit before starting capture.
pub fn clear_escape_state() {
    unsafe {
        let _ = GetAsyncKeyState(VK_ESCAPE as i32);
    }
}

/// Returns `true` if `ESC` is currently held down or was pressed since the last check.
pub fn is_escape_pressed() -> bool {
    unsafe {
        let state = GetAsyncKeyState(VK_ESCAPE as i32);
        (state as u16 & 0x8001) != 0
    }
}

fn sleep_checking_esc(duration: Duration) -> bool {
    let deadline = Instant::now() + duration;
    loop {
        if is_escape_pressed() {
            return true;
        }
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        let chunk = (deadline - now).min(Duration::from_millis(20));
        thread::sleep(chunk);
    }
}

/// Runs the universal scroll-capture loop until ESC is pressed, bottom is reached, or limits hit.
pub fn run_scroll_capture<F>(
    rect: CaptureRect,
    settings: CaptureSettings,
    mut on_progress: F,
) -> CaptureOutcome
where
    F: FnMut(usize, u32),
{
    clear_escape_state();
    let (cx, cy) = rect.center();
    focus_window_at(cx, cy);

    if sleep_checking_esc(Duration::from_millis(180)) {
        let fallback = capture_rect(rect).unwrap_or_else(|_| RgbaImage::new(1, 1));
        return CaptureOutcome {
            image: fallback,
            frame_count: 1,
            stopped_reason: StopReason::UserEsc,
        };
    }

    let first_frame = match capture_rect(rect) {
        Ok(img) => img,
        Err(err) => {
            return CaptureOutcome {
                image: RgbaImage::new(1, 1),
                frame_count: 0,
                stopped_reason: StopReason::Error(err),
            };
        }
    };

    let mut stitcher = Stitcher::new(first_frame, settings.max_height);
    let mut frame_count = 1usize;
    let mut same_count = 0usize;
    on_progress(frame_count, stitcher.current_height());

    let delay = Duration::from_millis(settings.scroll_delay_ms.max(80));
    let max_frames = settings.max_frames.max(1);

    let stopped_reason = loop {
        if is_escape_pressed() {
            break StopReason::UserEsc;
        }
        if frame_count >= max_frames || stitcher.current_height() >= settings.max_height {
            break StopReason::MaxLimit;
        }

        // Keep cursor positioned inside target capture area before wheel input.
        unsafe {
            SetCursorPos(cx, cy);
        }
        send_scroll_down(settings.scroll_notches);

        if sleep_checking_esc(delay) {
            break StopReason::UserEsc;
        }

        let next_frame = match capture_rect(rect) {
            Ok(img) => img,
            Err(err) => break StopReason::Error(err),
        };

        if is_escape_pressed() {
            break StopReason::UserEsc;
        }

        match stitcher.push_frame(next_frame) {
            StitchStep::Appended { .. } | StitchStep::NoOverlapAppended => {
                frame_count += 1;
                same_count = 0;
                on_progress(frame_count, stitcher.current_height());
            }
            StitchStep::NoChange => {
                same_count += 1;
                if settings.auto_stop_same_frames > 0
                    && same_count >= settings.auto_stop_same_frames
                {
                    break StopReason::ReachedBottom;
                }
            }
            StitchStep::MaxHeightReached => {
                break StopReason::MaxLimit;
            }
        }
    };

    CaptureOutcome {
        image: stitcher.into_image(),
        frame_count,
        stopped_reason,
    }
}
