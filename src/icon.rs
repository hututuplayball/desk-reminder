pub fn tray_icon() -> slint::Image {
    app_icon(32, false)
}

pub fn tray_icon_paused() -> slint::Image {
    app_icon(32, true)
}

pub fn app_icon(size: u32, paused: bool) -> slint::Image {
    const SS: u32 = 4;
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(size, size);
    let pixels = buffer.make_mut_slice();
    let size_f = size as f32;

    for py in 0..size {
        for px in 0..size {
            let mut inside = 0u32;
            let mut bell = 0u32;
            let mut slash = 0u32;
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) / size_f;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) / size_f;
                    if !in_rounded_square(x, y) {
                        continue;
                    }
                    inside += 1;
                    if in_bell(x, y) {
                        bell += 1;
                    }
                    if paused && in_slash(x, y) {
                        slash += 1;
                    }
                }
            }

            let index = (py * size + px) as usize;
            if inside == 0 {
                pixels[index] = slint::Rgba8Pixel {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 0,
                };
                continue;
            }

            // 暂停时整体压成灰色
            let (br, bg, bb) = gradient((py as f32 + 0.5) / size_f);
            let gray = 0.299 * br + 0.587 * bg + 0.114 * bb;
            let (br, bg, bb) = if paused { (gray, gray, gray) } else { (br, bg, bb) };
            let white = bell as f32 / inside as f32;
            let coverage = inside as f32 / (SS * SS) as f32;
            let slash_ratio = slash as f32 / inside as f32;

            pixels[index] = slint::Rgba8Pixel {
                r: (br + (255.0 - br) * white).round() as u8,
                g: (bg + (255.0 - bg) * white).round() as u8,
                b: (bb + (255.0 - bb) * white).round() as u8,
                a: ((coverage * (1.0 - slash_ratio * 0.85)) * 255.0).round() as u8,
            };
        }
    }

    slint::Image::from_rgba8(buffer)
}

fn gradient(t: f32) -> (f32, f32, f32) {
    let top = (0x5C as f32, 0x87 as f32, 0xFF as f32);
    let bottom = (0x3D as f32, 0x68 as f32, 0xE8 as f32);
    (
        top.0 + (bottom.0 - top.0) * t,
        top.1 + (bottom.1 - top.1) * t,
        top.2 + (bottom.2 - top.2) * t,
    )
}

fn in_rounded_square(x: f32, y: f32) -> bool {
    rounded_rect(x, y, 0.0, 0.0, 1.0, 1.0, 0.22)
}

fn rounded_rect(x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> bool {
    if x < x0 || x > x1 || y < y0 || y > y1 {
        return false;
    }
    let r = r.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0);
    let cx = x.clamp(x0 + r, x1 - r);
    let cy = y.clamp(y0 + r, y1 - r);
    let dx = x - cx;
    let dy = y - cy;
    dx * dx + dy * dy <= r * r
}

fn dist2(x: f32, y: f32, cx: f32, cy: f32) -> f32 {
    let dx = x - cx;
    let dy = y - cy;
    dx * dx + dy * dy
}

// 从左上到右下穿过图标的一条斜线
fn in_slash(x: f32, y: f32) -> bool {
    (y - x).abs() <= 0.055
}

fn in_bell(x: f32, y: f32) -> bool {
    if dist2(x, y, 0.5, 0.275) <= 0.04 * 0.04 {
        return true;
    }
    if dist2(x, y, 0.5, 0.46) <= 0.19 * 0.19 {
        return true;
    }
    if (0.31..=0.69).contains(&x) && (0.46..=0.63).contains(&y) {
        return true;
    }
    if rounded_rect(x, y, 0.265, 0.60, 0.735, 0.665, 0.033) {
        return true;
    }
    if dist2(x, y, 0.5, 0.735) <= 0.05 * 0.05 {
        return true;
    }
    false
}
