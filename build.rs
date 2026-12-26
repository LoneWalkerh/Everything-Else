use std::fs::File;
use std::io::Write;
use std::path::Path;

fn render_blue_magnifier_bgra(size: usize) -> Vec<u8> {
    let mut bgra = vec![0u8; size * size * 4];
    let cx = size as f32 * 0.40;
    let cy = size as f32 * 0.40;
    let r_outer = size as f32 * 0.37;
    let r_inner = size as f32 * 0.16;

    let hx1 = cx + r_outer * 0.62;
    let hy1 = cy + r_outer * 0.62;
    let hx2 = size as f32 * 0.88;
    let hy2 = size as f32 * 0.88;
    let ldx = hx2 - hx1;
    let ldy = hy2 - hy1;
    let len2 = ldx * ldx + ldy * ldy;
    let handle_thick = (size as f32 * 0.115).max(1.5);

    const SS: usize = 4;
    let inv_ss = 1.0 / (SS as f32);
    let inv_samples = 1.0 / ((SS * SS) as f32);

    for y in 0..size {
        for x in 0..size {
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
                        let t = ((px + py) / (size as f32 * 2.0)).clamp(0.0, 1.0);
                        sum_r += 59.0 * (1.0 - t) + 29.0 * t;
                        sum_g += 130.0 * (1.0 - t) + 78.0 * t;
                        sum_b += 246.0 * (1.0 - t) + 216.0 * t;
                        sum_a += 1.0;
                    }
                }
            }

            let a_avg = (sum_a * inv_samples).clamp(0.0, 1.0);
            let idx = (y * size + x) * 4;
            // Non-premultiplied BGRA for ICO DIB
            if a_avg > 0.001 {
                bgra[idx] = (sum_b * inv_samples / a_avg).clamp(0.0, 255.0) as u8;
                bgra[idx + 1] = (sum_g * inv_samples / a_avg).clamp(0.0, 255.0) as u8;
                bgra[idx + 2] = (sum_r * inv_samples / a_avg).clamp(0.0, 255.0) as u8;
                bgra[idx + 3] = (a_avg * 255.0) as u8;
            }
        }
    }
    bgra
}

fn build_ico_dib(size: usize) -> Vec<u8> {
    let bgra = render_blue_magnifier_bgra(size);
    let mask_stride = ((size + 31) / 32) * 4;
    let xor_size = size * size * 4;
    let and_size = mask_stride * size;

    let mut out = Vec::with_capacity(40 + xor_size + and_size);
    // BITMAPINFOHEADER (40 bytes)
    out.extend_from_slice(&40u32.to_le_bytes()); // biSize
    out.extend_from_slice(&(size as i32).to_le_bytes()); // biWidth
    out.extend_from_slice(&((size * 2) as i32).to_le_bytes()); // biHeight (XOR + AND)
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
    out.extend_from_slice(&(xor_size as u32).to_le_bytes()); // biSizeImage
    out.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    out.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

    // Bottom-up pixel rows
    for y in (0..size).rev() {
        let row_start = y * size * 4;
        out.extend_from_slice(&bgra[row_start..row_start + size * 4]);
    }
    // Bottom-up 1bpp AND mask
    for y in (0..size).rev() {
        let mut row = vec![0xFFu8; mask_stride];
        for x in 0..size {
            let a = bgra[(y * size + x) * 4 + 3];
            if a > 16 {
                row[x / 8] &= !(1 << (7 - (x % 8)));
            }
        }
        out.extend_from_slice(&row);
    }
    out
}

fn write_app_ico(path: &Path) -> std::io::Result<()> {
    let sizes = [16usize, 32, 48];
    let images: Vec<Vec<u8>> = sizes.iter().map(|&s| build_ico_dib(s)).collect();

    let mut f = File::create(path)?;
    // ICONDIR header (6 bytes)
    f.write_all(&0u16.to_le_bytes())?; // reserved
    f.write_all(&1u16.to_le_bytes())?; // type = 1 (ICO)
    f.write_all(&(sizes.len() as u16).to_le_bytes())?; // count

    let mut offset = 6u32 + (sizes.len() as u32) * 16;
    for (i, &sz) in sizes.iter().enumerate() {
        let len = images[i].len() as u32;
        f.write_all(&[sz as u8, sz as u8, 0, 0])?; // w, h, colorCount, reserved
        f.write_all(&1u16.to_le_bytes())?; // planes
        f.write_all(&32u16.to_le_bytes())?; // bitCount
        f.write_all(&len.to_le_bytes())?; // bytesInRes
        f.write_all(&offset.to_le_bytes())?; // imageOffset
        offset += len;
    }
    for img in images {
        f.write_all(&img)?;
    }
    Ok(())
}

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let ico_path = Path::new("app.ico");
        let _ = write_app_ico(ico_path);

        let mut res = winresource::WindowsResource::new();
        res.set_manifest_file("app.manifest");
        res.set_icon("app.ico");
        res.set("ProductName", "Everything Else");
        res.set("FileDescription", "Everything Else");
        res.set("CompanyName", "NE Tech");
        res.set("LegalCopyright", "Copyright (c) 2026 NE Tech");
        res.set("OriginalFilename", "EverythingElse.exe");
        res.set("InternalName", "EverythingElse");
        if let Err(e) = res.compile() {
            println!("cargo:warning=winresource failed: {e}");
        }
    }
}
