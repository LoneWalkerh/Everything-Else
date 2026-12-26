use std::collections::HashMap;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::UI::Controls::HIMAGELIST;
use windows::Win32::UI::Shell::{
    SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGFI_SYSICONINDEX,
    SHGFI_USEFILEATTRIBUTES,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

/// Creates a bold, 4x-supersampled blue magnifying glass icon with NO background.
pub fn create_app_icon(size: i32) -> HICON {
    let w = size as usize;
    let h = size as usize;
    let mut bgra = vec![0u8; w * h * 4];

    let cx = w as f32 * 0.40;
    let cy = h as f32 * 0.40;
    let r_outer = w as f32 * 0.37;
    let r_inner = w as f32 * 0.16;

    let hx1 = cx + r_outer * 0.62;
    let hy1 = cy + r_outer * 0.62;
    let hx2 = w as f32 * 0.88;
    let hy2 = h as f32 * 0.88;
    let ldx = hx2 - hx1;
    let ldy = hy2 - hy1;
    let len2 = ldx * ldx + ldy * ldy;
    let handle_thick = (w as f32 * 0.115).max(1.5);

    const SS: usize = 4;
    let inv_ss = 1.0 / (SS as f32);
    let inv_samples = 1.0 / ((SS * SS) as f32);

    for y in 0..h {
        for x in 0..w {
            let mut sum_r = 0.0f32;
            let mut sum_g = 0.0f32;
            let mut sum_b = 0.0f32;
            let mut sum_a = 0.0f32;

            for sy in 0..SS {
                for sx in 0..SS {
                    let px = x as f32 + (sx as f32 + 0.5) * inv_ss;
                    let py = y as f32 + (sy as f32 + 0.5) * inv_ss;
                    let dx = px - cx;
                    let dy = py - cy;
                    let dist = (dx * dx + dy * dy).sqrt();

                    let on_ring = dist >= r_inner && dist <= r_outer;
                    let on_handle = if len2 > 0.0 {
                        let t = ((px - hx1) * ldx + (py - hy1) * ldy) / len2;
                        if (0.0..=1.0).contains(&t) {
                            let projx = hx1 + t * ldx;
                            let projy = hy1 + t * ldy;
                            ((px - projx).powi(2) + (py - projy).powi(2)).sqrt() <= handle_thick
                        } else {
                            false
                        }
                    } else {
                        false
                    };

                    if on_ring || on_handle {
                        // Bold vibrant blue (#3B82F6 -> #1D4ED8)
                        let t = ((px + py) / (w as f32 + h as f32)).clamp(0.0, 1.0);
                        sum_r += 59.0 * (1.0 - t) + 29.0 * t;
                        sum_g += 130.0 * (1.0 - t) + 78.0 * t;
                        sum_b += 246.0 * (1.0 - t) + 216.0 * t;
                        sum_a += 1.0;
                    }
                }
            }

            let a_avg = (sum_a * inv_samples).clamp(0.0, 1.0);
            let idx = (y * w + x) * 4;
            bgra[idx] = (sum_b * inv_samples).clamp(0.0, 255.0) as u8;
            bgra[idx + 1] = (sum_g * inv_samples).clamp(0.0, 255.0) as u8;
            bgra[idx + 2] = (sum_r * inv_samples).clamp(0.0, 255.0) as u8;
            bgra[idx + 3] = (a_avg * 255.0) as u8;
        }
    }

    unsafe {
        let color_bmp = CreateBitmap(size, size, 1, 32, Some(bgra.as_ptr() as *const _));
        // Proper 1-bpp AND mask: 1 where transparent, 0 where opaque
        let stride = ((w + 31) / 32) * 4;
        let mut mask_bytes = vec![0xFFu8; stride * h];
        for y in 0..h {
            for x in 0..w {
                let a = bgra[(y * w + x) * 4 + 3];
                if a > 16 {
                    mask_bytes[y * stride + (x / 8)] &= !(1 << (7 - (x % 8)));
                }
            }
        }
        let mask_bmp = CreateBitmap(size, size, 1, 1, Some(mask_bytes.as_ptr() as *const _));
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(color_bmp);
        let _ = DeleteObject(mask_bmp);
        icon
    }
}

/// Caches Windows shell small icon indices from the system image list.
pub struct ShellIconCache {
    pub sys_imagelist: HIMAGELIST,
    pub folder_icon: i32,
    pub generic_file_icon: i32,
    pub ext_cache: HashMap<String, i32>,
}

impl ShellIconCache {
    pub fn new() -> Self {
        let mut sfi = SHFILEINFOW::default();
        let dummy: Vec<u16> = "C:\\".encode_utf16().chain(std::iter::once(0)).collect();
        let himl = unsafe {
            SHGetFileInfoW(
                PCWSTR(dummy.as_ptr()),
                FILE_ATTRIBUTE_DIRECTORY,
                Some(&mut sfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_SYSICONINDEX | SHGFI_SMALLICON,
            )
        };
        let folder_icon = sfi.iIcon;

        let mut sfi_file = SHFILEINFOW::default();
        let dummy_file: Vec<u16> = "file.txt".encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            SHGetFileInfoW(
                PCWSTR(dummy_file.as_ptr()),
                FILE_ATTRIBUTE_NORMAL,
                Some(&mut sfi_file),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_SYSICONINDEX | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES,
            );
        }

        Self {
            sys_imagelist: HIMAGELIST(himl as isize),
            folder_icon,
            generic_file_icon: sfi_file.iIcon,
            ext_cache: HashMap::with_capacity(256),
        }
    }

    pub fn icon_index(&mut self, name: &str, is_dir: bool) -> i32 {
        if is_dir {
            return self.folder_icon;
        }
        let ext_raw = match name.rfind('.') {
            Some(pos) if pos > 0 && pos + 1 < name.len() => &name[pos + 1..],
            _ => return self.generic_file_icon,
        };
        if ext_raw.len() <= 16 && ext_raw.is_ascii() {
            let mut buf = [0u8; 16];
            for (i, &b) in ext_raw.as_bytes().iter().enumerate() {
                buf[i] = b.to_ascii_lowercase();
            }
            let ext_lower = unsafe { std::str::from_utf8_unchecked(&buf[..ext_raw.len()]) };
            if let Some(&idx) = self.ext_cache.get(ext_lower) {
                return idx;
            }
            return self.lookup_and_cache_ext(ext_lower);
        }
        let ext = ext_raw.to_lowercase();
        if let Some(&idx) = self.ext_cache.get(&ext) {
            return idx;
        }
        self.lookup_and_cache_ext(&ext)
    }

    fn lookup_and_cache_ext(&mut self, ext_lower: &str) -> i32 {
        let mut wide = [0u16; 32];
        wide[0] = b'a' as u16;
        wide[1] = b'.' as u16;
        let mut len = 2;
        for u in ext_lower.encode_utf16() {
            if len + 1 >= wide.len() {
                break;
            }
            wide[len] = u;
            len += 1;
        }
        wide[len] = 0;

        let mut sfi = SHFILEINFOW::default();
        let ok = unsafe {
            SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                FILE_ATTRIBUTE_NORMAL,
                Some(&mut sfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_SYSICONINDEX | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES | SHGFI_ICON,
            )
        };
        let idx = if ok != 0 {
            sfi.iIcon
        } else {
            self.generic_file_icon
        };
        self.ext_cache.insert(ext_lower.to_string(), idx);
        idx
    }
}

#[allow(dead_code)]
pub fn unused_helper(_hwnd: HWND, _p: &Path) {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let _ = DeleteDC(dc);
    }
}
