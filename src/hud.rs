use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use windows_sys::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    FrameRect, InvalidateRect, SelectObject, SetBkMode, SetTextColor, PAINTSTRUCT, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetSystemMetrics,
    GetWindowLongPtrW, PostMessageW, PostQuitMessage, RegisterClassW, SetWindowDisplayAffinity,
    SetWindowLongPtrW, TranslateMessage, CREATESTRUCTW, GWLP_USERDATA, SM_CXSCREEN,
    WDA_EXCLUDEFROMCAPTURE, WM_APP, WM_CLOSE, WM_CREATE, WM_DESTROY, WM_ERASEBKGND, WM_PAINT,
    WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    WS_VISIBLE,
};

const WM_HUD_UPDATE: u32 = WM_APP + 1;

struct HudShared {
    frames: AtomicUsize,
    height: AtomicUsize,
    closed: AtomicBool,
}

/// Non-intrusive floating HUD excluded from screen capture (`WDA_EXCLUDEFROMCAPTURE`).
pub struct CaptureHud {
    hwnd_raw: usize,
    shared: Arc<HudShared>,
    join: Option<JoinHandle<()>>,
}

impl CaptureHud {
    /// Spawns the floating status HUD on a dedicated Win32 message-loop thread.
    pub fn spawn() -> Self {
        let shared = Arc::new(HudShared {
            frames: AtomicUsize::new(1),
            height: AtomicUsize::new(0),
            closed: AtomicBool::new(false),
        });
        let shared_thread = Arc::clone(&shared);
        let (tx, rx) = mpsc::channel::<usize>();

        let join = thread::spawn(move || unsafe {
            let hinstance: HINSTANCE = GetModuleHandleW(null_mut());
            let class_name = to_wide("WinScrollCaptureHudClass");
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(hud_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null_mut(),
                lpszClassName: class_name.as_ptr(),
            };
            RegisterClassW(&wc);

            let screen_w = GetSystemMetrics(SM_CXSCREEN).max(600);
            let hud_w = 390;
            let hud_h = 38;
            let x = (screen_w - hud_w) / 2;
            let y = 14;

            let raw_shared = Arc::into_raw(shared_thread);
            let title = to_wide("ScrollCaptureHUD");
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP | WS_VISIBLE,
                x,
                y,
                hud_w,
                hud_h,
                null_mut(),
                null_mut(),
                hinstance,
                raw_shared as *const _,
            );

            if !hwnd.is_null() {
                // Exclude HUD from BitBlt capture so it never pollutes stitched frames.
                SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
                let _ = tx.send(hwnd as usize);

                let mut msg = std::mem::zeroed();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            } else {
                let _ = tx.send(0);
            }

            drop(Arc::from_raw(raw_shared));
        });

        let hwnd_raw = rx.recv().unwrap_or(0);
        Self {
            hwnd_raw,
            shared,
            join: Some(join),
        }
    }

    pub fn update(&self, frames: usize, height: u32) {
        self.shared.frames.store(frames, Ordering::Relaxed);
        self.shared.height.store(height as usize, Ordering::Relaxed);
        if self.hwnd_raw != 0 && !self.shared.closed.load(Ordering::Relaxed) {
            unsafe {
                PostMessageW(self.hwnd_raw as HWND, WM_HUD_UPDATE, 0, 0);
            }
        }
    }

    pub fn close(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        if !self.shared.closed.swap(true, Ordering::SeqCst) && self.hwnd_raw != 0 {
            unsafe {
                PostMessageW(self.hwnd_raw as HWND, WM_CLOSE, 0, 0);
            }
        }
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for CaptureHud {
    fn drop(&mut self) {
        self.shutdown();
    }
}

unsafe extern "system" fn hud_wnd_proc(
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

    let shared_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const HudShared;

    match msg {
        WM_ERASEBKGND => 1,
        WM_HUD_UPDATE => {
            InvalidateRect(hwnd, null_mut(), 0);
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !shared_ptr.is_null() {
                let shared = &*shared_ptr;
                let frames = shared.frames.load(Ordering::Relaxed);
                let height = shared.height.load(Ordering::Relaxed);

                let mut rect = RECT {
                    left: 0,
                    top: 0,
                    right: 390,
                    bottom: 38,
                };
                let bg = CreateSolidBrush(rgb(20, 26, 36));
                FillRect(hdc, &rect, bg);
                DeleteObject(bg);

                let border = CreateSolidBrush(rgb(0, 195, 255));
                FrameRect(hdc, &rect, border);
                DeleteObject(border);

                let font_name = to_wide("Malgun Gothic");
                let font = CreateFontW(
                    17,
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
                let old_font = SelectObject(hdc, font);
                SetBkMode(hdc, TRANSPARENT as i32);
                SetTextColor(hdc, rgb(240, 248, 255));

                let text = format!(
                    "스크롤 캡처 중 ({}프레임, {}px) | ESC: 종료",
                    frames, height
                );
                let mut wtext = to_wide(&text);
                DrawTextW(
                    hdc,
                    wtext.as_mut_ptr(),
                    -1,
                    &mut rect,
                    windows_sys::Win32::Graphics::Gdi::DT_CENTER
                        | windows_sys::Win32::Graphics::Gdi::DT_VCENTER
                        | windows_sys::Win32::Graphics::Gdi::DT_SINGLELINE,
                );
                SelectObject(hdc, old_font);
                DeleteObject(font);
            }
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

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
