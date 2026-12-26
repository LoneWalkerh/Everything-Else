use windows::Win32::Foundation::{BOOL, COLORREF, HWND};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};

#[derive(Clone, Copy)]
pub struct ThemeColors {
    pub bg: COLORREF,
    pub alt_bg: COLORREF,
    pub text: COLORREF,
    pub highlight_text: COLORREF,
    pub sel_bg: COLORREF,
    pub sel_text: COLORREF,
    pub edit_bg: COLORREF,
    pub edit_text: COLORREF,
    pub toolbar_bg: COLORREF,
}

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

pub const LIGHT_THEME: ThemeColors = ThemeColors {
    bg: rgb(255, 255, 255),
    alt_bg: rgb(247, 249, 252),
    text: rgb(20, 24, 32),
    highlight_text: rgb(29, 78, 216),
    sel_bg: rgb(37, 99, 235),
    sel_text: rgb(255, 255, 255),
    edit_bg: rgb(255, 255, 255),
    edit_text: rgb(15, 23, 42),
    toolbar_bg: rgb(241, 245, 249),
};

pub const DARK_THEME: ThemeColors = ThemeColors {
    bg: rgb(24, 24, 27),
    alt_bg: rgb(31, 31, 36),
    text: rgb(228, 228, 231),
    highlight_text: rgb(56, 189, 248),
    sel_bg: rgb(37, 99, 235),
    sel_text: rgb(255, 255, 255),
    edit_bg: rgb(39, 39, 42),
    edit_text: rgb(244, 244, 245),
    toolbar_bg: rgb(34, 34, 38),
};

pub fn theme_for(dark: bool) -> ThemeColors {
    if dark {
        DARK_THEME
    } else {
        LIGHT_THEME
    }
}

pub fn apply_dwm_dark_mode(hwnd: HWND, dark: bool) {
    let val = BOOL::from(dark);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &val as *const BOOL as *const _,
            std::mem::size_of::<BOOL>() as u32,
        );
    }
}
