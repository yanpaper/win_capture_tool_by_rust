use std::mem::size_of;
use std::ptr::{copy_nonoverlapping, null_mut};

use image::RgbaImage;
use windows_sys::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection, CreateFontW,
    CreatePen, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, FrameRect,
    InvalidateRect, SelectObject, SetBkMode, SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, DT_CENTER, DT_NOCLIP, DT_SINGLELINE, DT_VCENTER, HBITMAP, HDC, PAINTSTRUCT,
    PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetWindowLongPtrW, LoadCursorW, PostQuitMessage, RegisterClassW, SetForegroundWindow,
    SetWindowLongPtrW, TranslateMessage, CREATESTRUCTW, GWLP_USERDATA, IDC_CROSS, IDC_HAND, MSG,
    WM_CREATE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP, WS_VISIBLE,
};

use crate::capture::{capture_rect, crop_from_virtual_screenshot, virtual_screen_rect};
use crate::types::{hit_test_window_candidates, CaptureRect, WindowCandidate};

struct BackdropDcs {
    virt: CaptureRect,
    screenshot: RgbaImage,
    bright_dc: HDC,
    bright_bmp: HBITMAP,
    dim_dc: HDC,
    dim_bmp: HBITMAP,
}

impl BackdropDcs {
    fn capture_and_create() -> Option<Self> {
        let virt = virtual_screen_rect();
        let screenshot = capture_rect(virt).ok()?;
        let w = virt.width as i32;
        let h = virt.height as i32;

        let raw = screenshot.as_raw();
        let byte_len = raw.len();
        let mut bright_bgra = vec![0u8; byte_len];
        let mut dim_bgra = vec![0u8; byte_len];

        for (i, px) in raw.chunks_exact(4).enumerate() {
            let base = i * 4;
            let r = px[0];
            let g = px[1];
            let b = px[2];

            bright_bgra[base] = b;
            bright_bgra[base + 1] = g;
            bright_bgra[base + 2] = r;
            bright_bgra[base + 3] = 255;

            dim_bgra[base] = ((b as u16 * 45) / 100) as u8;
            dim_bgra[base + 1] = ((g as u16 * 45) / 100) as u8;
            dim_bgra[base + 2] = ((r as u16 * 45) / 100) as u8;
            dim_bgra[base + 3] = 255;
        }

        unsafe {
            let (bright_dc, bright_bmp) = create_dib_dc(w, h, &bright_bgra)?;
            let (dim_dc, dim_bmp) = match create_dib_dc(w, h, &dim_bgra) {
                Some(pair) => pair,
                None => {
                    DeleteObject(bright_bmp);
                    DeleteDC(bright_dc);
                    return None;
                }
            };
            Some(Self {
                virt,
                screenshot,
                bright_dc,
                bright_bmp,
                dim_dc,
                dim_bmp,
            })
        }
    }
}

impl Drop for BackdropDcs {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.bright_bmp);
            DeleteDC(self.bright_dc);
            DeleteObject(self.dim_bmp);
            DeleteDC(self.dim_dc);
        }
    }
}

struct RegionOverlayState {
    virt_rect: CaptureRect,
    bright_dc: HDC,
    dim_dc: HDC,
    dragging: bool,
    start_x: i32,
    start_y: i32,
    curr_x: i32,
    curr_y: i32,
    result: Option<CaptureRect>,
    cancelled: bool,
}

impl RegionOverlayState {
    fn normalized_client_rect(&self) -> Option<(i32, i32, i32, i32)> {
        if !self.dragging && self.start_x == self.curr_x && self.start_y == self.curr_y {
            return None;
        }
        let left = self.start_x.min(self.curr_x);
        let right = self.start_x.max(self.curr_x);
        let top = self.start_y.min(self.curr_y);
        let bottom = self.start_y.max(self.curr_y);
        Some((left, top, right, bottom))
    }
}

/// Opens a fullscreen frozen desktop overlay where the user drags a rectangle `(x, y, width, height)`.
/// Press `ESC` or right-click to cancel.
pub fn select_region() -> Option<CaptureRect> {
    select_region_internal().map(|(rect, _)| rect)
}

/// Opens the region overlay and returns both the selected coordinates and the cropped frozen screenshot.
pub fn select_region_image() -> Option<(CaptureRect, RgbaImage)> {
    let (rect, backdrop) = select_region_internal()?;
    let img = crop_from_virtual_screenshot(&backdrop.screenshot, backdrop.virt, rect);
    Some((rect, img))
}

fn select_region_internal() -> Option<(CaptureRect, BackdropDcs)> {
    let backdrop = BackdropDcs::capture_and_create()?;
    let virt = backdrop.virt;
    let w = virt.width as i32;
    let h = virt.height as i32;

    unsafe {
        let mut state = Box::new(RegionOverlayState {
            virt_rect: virt,
            bright_dc: backdrop.bright_dc,
            dim_dc: backdrop.dim_dc,
            dragging: false,
            start_x: 0,
            start_y: 0,
            curr_x: 0,
            curr_y: 0,
            result: None,
            cancelled: false,
        });

        let hinstance: HINSTANCE = GetModuleHandleW(null_mut());
        let class_name = to_wide("WinScrollCaptureOverlayClass");

        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(region_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_CROSS),
            hbrBackground: null_mut(),
            lpszMenuName: null_mut(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let title = to_wide("RegionSelectorOverlay");
        let state_ptr: *mut RegionOverlayState = &mut *state;
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            virt.x,
            virt.y,
            w,
            h,
            null_mut(),
            null_mut(),
            hinstance,
            state_ptr as *const _,
        );

        if !hwnd.is_null() {
            SetForegroundWindow(hwnd);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        if state.cancelled {
            None
        } else {
            state.result.map(|rect| (rect, backdrop))
        }
    }
}

struct WindowPickerState {
    virt_rect: CaptureRect,
    bright_dc: HDC,
    dim_dc: HDC,
    candidates: Vec<WindowCandidate>,
    hovered_idx: Option<usize>,
    selected_idx: Option<usize>,
    cancelled: bool,
}

/// Opens a fullscreen frozen desktop overlay where hovering highlights top-level windows and clicking captures one.
pub fn select_window(candidates: Vec<WindowCandidate>) -> Option<(CaptureRect, String, RgbaImage)> {
    let backdrop = BackdropDcs::capture_and_create()?;
    let virt = backdrop.virt;
    let w = virt.width as i32;
    let h = virt.height as i32;

    unsafe {
        let mut state = Box::new(WindowPickerState {
            virt_rect: virt,
            bright_dc: backdrop.bright_dc,
            dim_dc: backdrop.dim_dc,
            candidates,
            hovered_idx: None,
            selected_idx: None,
            cancelled: false,
        });

        let hinstance: HINSTANCE = GetModuleHandleW(null_mut());
        let class_name = to_wide("WinScrollCaptureWindowPickerClass");

        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(window_picker_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_HAND),
            hbrBackground: null_mut(),
            lpszMenuName: null_mut(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let title = to_wide("WindowPickerOverlay");
        let state_ptr: *mut WindowPickerState = &mut *state;
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            virt.x,
            virt.y,
            w,
            h,
            null_mut(),
            null_mut(),
            hinstance,
            state_ptr as *const _,
        );

        if !hwnd.is_null() {
            SetForegroundWindow(hwnd);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        if state.cancelled {
            return None;
        }

        let idx = state.selected_idx?;
        let candidate = state.candidates.get(idx)?;
        let img = crop_from_virtual_screenshot(&backdrop.screenshot, virt, candidate.rect);
        Some((candidate.rect, candidate.title.clone(), img))
    }
}

unsafe fn create_dib_dc(w: i32, h: i32, bgra: &[u8]) -> Option<(HDC, HBITMAP)> {
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;

    let mem_dc = CreateCompatibleDC(null_mut());
    if mem_dc.is_null() {
        return None;
    }

    let mut bits_ptr: *mut core::ffi::c_void = null_mut();
    let bmp = CreateDIBSection(mem_dc, &bi, DIB_RGB_COLORS, &mut bits_ptr, null_mut(), 0);
    if bmp.is_null() || bits_ptr.is_null() {
        if !bmp.is_null() {
            DeleteObject(bmp);
        }
        DeleteDC(mem_dc);
        return None;
    }

    copy_nonoverlapping(bgra.as_ptr(), bits_ptr as *mut u8, bgra.len());
    SelectObject(mem_dc, bmp);
    Some((mem_dc, bmp))
}

unsafe extern "system" fn region_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return 0;
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RegionOverlayState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    match msg {
        WM_ERASEBKGND => 1,
        WM_KEYDOWN => {
            if wparam as u16 == VK_ESCAPE {
                state.cancelled = true;
                DestroyWindow(hwnd);
            }
            0
        }
        WM_RBUTTONDOWN => {
            state.cancelled = true;
            DestroyWindow(hwnd);
            0
        }
        WM_LBUTTONDOWN => {
            let x = (lparam as i16) as i32;
            let y = ((lparam >> 16) as i16) as i32;
            state.dragging = true;
            state.start_x = x;
            state.start_y = y;
            state.curr_x = x;
            state.curr_y = y;
            SetCapture(hwnd);
            InvalidateRect(hwnd, null_mut(), 0);
            0
        }
        WM_MOUSEMOVE => {
            if state.dragging {
                state.curr_x = (lparam as i16) as i32;
                state.curr_y = ((lparam >> 16) as i16) as i32;
                InvalidateRect(hwnd, null_mut(), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            if state.dragging {
                state.dragging = false;
                ReleaseCapture();
                state.curr_x = (lparam as i16) as i32;
                state.curr_y = ((lparam >> 16) as i16) as i32;

                if let Some((l, t, r, b)) = state.normalized_client_rect() {
                    let w = (r - l) as u32;
                    let h = (b - t) as u32;
                    if w >= 20 && h >= 20 {
                        state.result = Some(CaptureRect {
                            x: state.virt_rect.x + l,
                            y: state.virt_rect.y + t,
                            width: w,
                            height: h,
                        });
                        DestroyWindow(hwnd);
                        return 0;
                    }
                }
                state.start_x = 0;
                state.start_y = 0;
                state.curr_x = 0;
                state.curr_y = 0;
                InvalidateRect(hwnd, null_mut(), 0);
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            paint_region_overlay(hdc, state);
            EndPaint(hwnd, &ps);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn window_picker_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return 0;
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowPickerState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    match msg {
        WM_ERASEBKGND => 1,
        WM_KEYDOWN => {
            if wparam as u16 == VK_ESCAPE {
                state.cancelled = true;
                DestroyWindow(hwnd);
            }
            0
        }
        WM_RBUTTONDOWN => {
            state.cancelled = true;
            DestroyWindow(hwnd);
            0
        }
        WM_MOUSEMOVE => {
            let x = (lparam as i16) as i32;
            let y = ((lparam >> 16) as i16) as i32;
            let screen_x = state.virt_rect.x + x;
            let screen_y = state.virt_rect.y + y;
            let hit = hit_test_window_candidates(&state.candidates, screen_x, screen_y);
            if hit != state.hovered_idx {
                state.hovered_idx = hit;
                InvalidateRect(hwnd, null_mut(), 0);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let x = (lparam as i16) as i32;
            let y = ((lparam >> 16) as i16) as i32;
            let screen_x = state.virt_rect.x + x;
            let screen_y = state.virt_rect.y + y;
            if let Some(idx) = hit_test_window_candidates(&state.candidates, screen_x, screen_y) {
                state.selected_idx = Some(idx);
                DestroyWindow(hwnd);
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            paint_window_picker(hdc, state);
            EndPaint(hwnd, &ps);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint_region_overlay(hdc: HDC, state: &RegionOverlayState) {
    let w = state.virt_rect.width as i32;
    let h = state.virt_rect.height as i32;

    let back_dc = CreateCompatibleDC(hdc);
    let back_bmp = CreateCompatibleBitmap(hdc, w, h);
    let old_bmp = SelectObject(back_dc, back_bmp);

    BitBlt(back_dc, 0, 0, w, h, state.dim_dc, 0, 0, SRCCOPY);

    let font_name = to_wide("Malgun Gothic");
    let font = CreateFontW(
        18,
        0,
        0,
        0,
        700,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        font_name.as_ptr(),
    );
    let old_font = SelectObject(back_dc, font);
    SetBkMode(back_dc, TRANSPARENT as i32);

    if let Some((l, t, r, b)) = state.normalized_client_rect() {
        let sel_w = (r - l).max(1);
        let sel_h = (b - t).max(1);
        BitBlt(back_dc, l, t, sel_w, sel_h, state.bright_dc, l, t, SRCCOPY);

        let pen = CreatePen(PS_SOLID as i32, 2, rgb(0, 210, 255));
        let old_pen = SelectObject(back_dc, pen);
        let border_brush = CreateSolidBrush(rgb(0, 210, 255));
        let border_rect = RECT {
            left: l,
            top: t,
            right: r,
            bottom: b,
        };
        FrameRect(back_dc, &border_rect, border_brush);
        DeleteObject(border_brush);
        SelectObject(back_dc, old_pen);
        DeleteObject(pen);

        draw_badge(
            back_dc,
            l,
            t,
            w,
            h,
            &format!("가로 {} × 세로 {} px", sel_w, sel_h),
            210,
        );
    }

    draw_top_banner(
        back_dc,
        w,
        "드래그하여 캡처 범위(가로·세로)를 지정하세요  |  ESC / 우클릭: 취소",
    );

    BitBlt(hdc, 0, 0, w, h, back_dc, 0, 0, SRCCOPY);

    SelectObject(back_dc, old_font);
    DeleteObject(font);
    SelectObject(back_dc, old_bmp);
    DeleteObject(back_bmp);
    DeleteDC(back_dc);
}

unsafe fn paint_window_picker(hdc: HDC, state: &WindowPickerState) {
    let w = state.virt_rect.width as i32;
    let h = state.virt_rect.height as i32;

    let back_dc = CreateCompatibleDC(hdc);
    let back_bmp = CreateCompatibleBitmap(hdc, w, h);
    let old_bmp = SelectObject(back_dc, back_bmp);

    BitBlt(back_dc, 0, 0, w, h, state.dim_dc, 0, 0, SRCCOPY);

    let font_name = to_wide("Malgun Gothic");
    let font = CreateFontW(
        18,
        0,
        0,
        0,
        700,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        font_name.as_ptr(),
    );
    let old_font = SelectObject(back_dc, font);
    SetBkMode(back_dc, TRANSPARENT as i32);

    if let Some(idx) = state.hovered_idx {
        if let Some(cand) = state.candidates.get(idx) {
            let l = cand.rect.x - state.virt_rect.x;
            let t = cand.rect.y - state.virt_rect.y;
            let cw = cand.rect.width as i32;
            let ch = cand.rect.height as i32;
            let r = l + cw;
            let b = t + ch;

            BitBlt(back_dc, l, t, cw, ch, state.bright_dc, l, t, SRCCOPY);

            let border_brush = CreateSolidBrush(rgb(26, 115, 232));
            for inset in 0..3 {
                let br = RECT {
                    left: l + inset,
                    top: t + inset,
                    right: r - inset,
                    bottom: b - inset,
                };
                FrameRect(back_dc, &br, border_brush);
            }
            DeleteObject(border_brush);

            let short_title: String = cand.title.chars().take(28).collect();
            let badge_label = format!("{}  ({} × {} px)", short_title, cw, ch);
            draw_badge(back_dc, l, t, w, h, &badge_label, 420);
        }
    }

    draw_top_banner(
        back_dc,
        w,
        "캡처할 창 위에 마우스를 올리고 클릭하세요  |  ESC / 우클릭: 취소",
    );

    BitBlt(hdc, 0, 0, w, h, back_dc, 0, 0, SRCCOPY);

    SelectObject(back_dc, old_font);
    DeleteObject(font);
    SelectObject(back_dc, old_bmp);
    DeleteObject(back_bmp);
    DeleteDC(back_dc);
}

unsafe fn draw_badge(
    dc: HDC,
    l: i32,
    t: i32,
    screen_w: i32,
    screen_h: i32,
    label: &str,
    badge_w: i32,
) {
    let badge_h = 28;
    let badge_x = l.clamp(8, (screen_w - badge_w - 8).max(8));
    let badge_y = if t >= badge_h + 10 {
        t - badge_h - 6
    } else {
        (t + 6).min(screen_h - badge_h - 8)
    };
    let mut badge_rect = RECT {
        left: badge_x,
        top: badge_y,
        right: badge_x + badge_w,
        bottom: badge_y + badge_h,
    };
    let badge_bg = CreateSolidBrush(rgb(20, 28, 38));
    FillRect(dc, &badge_rect, badge_bg);
    DeleteObject(badge_bg);

    SetTextColor(dc, rgb(100, 235, 255));
    let mut wlabel = to_wide(label);
    DrawTextW(
        dc,
        wlabel.as_mut_ptr(),
        -1,
        &mut badge_rect,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP,
    );
}

unsafe fn draw_top_banner(dc: HDC, screen_w: i32, text: &str) {
    let banner_w = 560;
    let banner_h = 36;
    let banner_x = ((screen_w - banner_w) / 2).max(10);
    let mut banner_rect = RECT {
        left: banner_x,
        top: 18,
        right: banner_x + banner_w,
        bottom: 18 + banner_h,
    };
    let banner_bg = CreateSolidBrush(rgb(18, 22, 30));
    FillRect(dc, &banner_rect, banner_bg);
    DeleteObject(banner_bg);

    let banner_border = CreateSolidBrush(rgb(65, 130, 200));
    FrameRect(dc, &banner_rect, banner_border);
    DeleteObject(banner_border);

    SetTextColor(dc, rgb(245, 248, 255));
    let mut hint = to_wide(text);
    DrawTextW(
        dc,
        hint.as_mut_ptr(),
        -1,
        &mut banner_rect,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP,
    );
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
