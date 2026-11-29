use std::cell::Cell;
use std::ffi::c_void;
use std::mem;
use std::sync::Once;

use asrbox_platform_api::{AppearanceConfig, FluentPalette, PixelPoint, PixelRect};
use windows::core::w;
use windows::Win32::Foundation::{
    GetLastError, ERROR_CLASS_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, LoadCursorW, RegisterClassExW, SetWindowPos, ShowWindow,
    HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE,
    WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::fluent_menu_win::monitor_work_area_at;
use crate::present_layered_bgra;
use crate::widget_text::render_tooltip_frame;

static TIP_CLASS_ONCE: Once = Once::new();

thread_local! {
    static DOCK_TIP_HWND: Cell<isize> = const { Cell::new(0) };
}

pub fn show_dock_tooltip(
    text: &str,
    anchor: PixelRect,
    edge_code: u8,
    appearance: AppearanceConfig,
) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        hide_dock_tooltip();
        return;
    }
    let Some(hwnd) = ensure_tooltip_hwnd() else {
        return;
    };
    let palette = FluentPalette::from_appearance(
        appearance.design_theme,
        appearance.theme,
        appearance.accent,
    );
    let Ok(frame) = render_tooltip_frame(trimmed, &palette) else {
        return;
    };
    let center = PixelPoint {
        x: anchor.x + (anchor.width as i32) / 2,
        y: anchor.y + (anchor.height as i32) / 2,
    };
    let area = monitor_work_area_at(center);
    let rect = place_dock_tooltip(anchor, edge_code, frame.width, frame.height, area);
    if present_layered_bgra(hwnd, rect, &frame).is_err() {
        return;
    }
    // SAFETY: Showing non-activating, click-through topmost tooltip HWND on UI thread.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

pub fn hide_dock_tooltip() {
    let raw = DOCK_TIP_HWND.with(Cell::get);
    if raw == 0 {
        return;
    }
    let hwnd = HWND(raw as *mut c_void);
    // SAFETY: Hiding the owned tooltip HWND on UI thread.
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

fn ensure_tooltip_hwnd() -> Option<HWND> {
    let existing = DOCK_TIP_HWND.with(Cell::get);
    if existing != 0 {
        return Some(HWND(existing as *mut c_void));
    }
    // SAFETY: Registering a simple popup class and creating a click-through layered tooltip HWND.
    unsafe {
        let hmodule = GetModuleHandleW(None).ok()?;
        let hinst = HINSTANCE(hmodule.0);
        TIP_CLASS_ONCE.call_once(|| {
            let wc = WNDCLASSEXW {
                cbSize: u32::try_from(mem::size_of::<WNDCLASSEXW>()).unwrap_or(0),
                lpfnWndProc: Some(tooltip_wnd_proc),
                hInstance: hinst,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: HBRUSH::default(),
                lpszClassName: w!("AsrboxDockTooltipWindow"),
                ..Default::default()
            };
            if RegisterClassExW(&wc) == 0 {
                let _ = GetLastError() == ERROR_CLASS_ALREADY_EXISTS;
            }
        });
        let ex =
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
        let hwnd = CreateWindowExW(
            ex,
            w!("AsrboxDockTooltipWindow"),
            w!(""),
            WS_POPUP,
            0,
            0,
            10,
            10,
            None,
            None,
            Some(hinst),
            None,
        )
        .ok()?;
        DOCK_TIP_HWND.with(|c| c.set(hwnd.0 as isize));
        Some(hwnd)
    }
}

// SAFETY: Standard Win32 window procedure delegating all messages to DefWindowProcW.
unsafe extern "system" fn tooltip_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn place_dock_tooltip(
    anchor: PixelRect,
    edge_code: u8,
    width: u32,
    height: u32,
    area: PixelRect,
) -> PixelRect {
    let (gap, w, h) = (6, width as i32, height as i32);
    let min_x = area.x + 6;
    let max_x = (area.x + area.width as i32 - w - 6).max(min_x);
    let min_y = area.y + 6;
    let max_y = (area.y + area.height as i32 - h - 6).max(min_y);
    let cx = (anchor.x + (anchor.width as i32 - w) / 2).clamp(min_x, max_x);
    let cy = (anchor.y + (anchor.height as i32 - h) / 2).clamp(min_y, max_y);
    let right = anchor.x + anchor.width as i32 + gap;
    let left = anchor.x - w - gap;
    let below = anchor.y + anchor.height as i32 + gap;
    let above = anchor.y - h - gap;

    let (x, y) = match edge_code {
        0 => (
            if right + w <= area.x + area.width as i32 - 4 {
                right
            } else {
                left.clamp(min_x, max_x)
            },
            cy,
        ),
        1 => (
            if left >= area.x + 4 {
                left
            } else {
                right.clamp(min_x, max_x)
            },
            cy,
        ),
        2 => (
            cx,
            if below + h <= area.y + area.height as i32 - 4 {
                below
            } else {
                above.clamp(min_y, max_y)
            },
        ),
        _ => (
            cx,
            if above >= area.y + 4 {
                above
            } else {
                below.clamp(min_y, max_y)
            },
        ),
    };
    PixelRect {
        x,
        y,
        width,
        height,
    }
}
