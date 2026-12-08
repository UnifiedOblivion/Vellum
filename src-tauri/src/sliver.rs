//! Native Win32 layered resting sliver for left/right screen-edge Assistant History.
//!
//! Renders a razor-sharp, anti-aliased macOS concave-shouldered jet-black tab with three subtle
//! indicator dots directly via `UpdateLayeredWindow` (~32 KB RAM, 0% idle CPU, zero extra WebView2
//! processes). Hides immediately when the WebView2 `AnswersPanel` glides open or a live dictation
//! takes over, and reappears the moment the drawer closes.

use parking_lot::Mutex;
use tauri::AppHandle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Default)]
struct State {
    hwnd: isize,
    visible: bool,
    side: Option<Side>,
    scale_x100: u32,
    pos: (i32, i32),
}

static STATE: Mutex<State> = Mutex::new(State {
    hwnd: 0,
    visible: false,
    side: None,
    scale_x100: 0,
    pos: (i32::MIN, i32::MIN),
});

/// Logical dimensions of the resting side-edge sliver.
const LOGICAL_W: f32 = 16.0;
const LOGICAL_H: f32 = 84.0;
/// Body width (excluding the subtle outer anti-aliased shadow), convex corner radius, and
/// tangent-matched concave shoulder height (`SHOULDER + CORNER_R == BODY_W` gives a C1 S-curve).
const BODY_W: f32 = 12.0;
const CORNER_R: f32 = 5.5;
const SHOULDER: f32 = 6.5;

/// Rightmost x of the left-anchored C1 S-curve sliver at distance `u` from the top or bottom end.
fn sliver_edge_x(u: f32) -> f32 {
    if u <= 0.0 {
        0.0
    } else if u <= SHOULDER {
        SHOULDER - (SHOULDER * SHOULDER - u * u).max(0.0).sqrt()
    } else if u <= SHOULDER + CORNER_R {
        let t = (SHOULDER + CORNER_R) - u;
        SHOULDER + (CORNER_R * CORNER_R - t * t).max(0.0).sqrt()
    } else {
        BODY_W
    }
}

/// Signed Euclidean distance to the left-anchored concave-shouldered sliver profile (negative = inside).
/// Right-edge mirrors `x -> width - x`. Has zero interior seams so the 1px inner rim traces only
/// the outer silhouette.
fn sliver_sdf(x: f32, y: f32) -> f32 {
    let half_h = LOGICAL_H * 0.5;
    let u = half_h - (y - half_h).abs();

    // Distance to the 3 smooth silhouette pieces in the symmetric half-plane u in [0, half_h]:
    // 1) Concave shoulder quarter-arc: center (SHOULDER, 0), radius SHOULDER, angle in [pi/2, pi].
    let d_concave = if x <= SHOULDER && u >= 0.0 {
        let vx = x - SHOULDER;
        let vy = u;
        ((vx * vx + vy * vy).sqrt() - SHOULDER).abs()
    } else {
        let d0 = (x * x + u * u).sqrt();
        let d1 = ((x - SHOULDER).powi(2) + (u - SHOULDER).powi(2)).sqrt();
        d0.min(d1)
    };

    // 2) Convex corner quarter-arc: center (SHOULDER, SHOULDER + CORNER_R), radius CORNER_R,
    //    spanning x >= SHOULDER, u <= SHOULDER + CORNER_R.
    let cy_arc = SHOULDER + CORNER_R;
    let d_convex = if x >= SHOULDER && u <= cy_arc {
        let vx = x - SHOULDER;
        let vy = u - cy_arc;
        ((vx * vx + vy * vy).sqrt() - CORNER_R).abs()
    } else {
        let d0 = ((x - SHOULDER).powi(2) + (u - SHOULDER).powi(2)).sqrt();
        let d1 = ((x - BODY_W).powi(2) + (u - cy_arc).powi(2)).sqrt();
        d0.min(d1)
    };

    // 3) Straight right edge: x = BODY_W, u in [cy_arc, half_h].
    let cu = u.clamp(cy_arc, half_h);
    let d_straight = ((x - BODY_W).powi(2) + (u - cu).powi(2)).sqrt();

    let dist = d_concave.min(d_convex).min(d_straight);
    let inside = x >= 0.0 && u >= 0.0 && x <= sliver_edge_x(u);
    if inside { -dist } else { dist }
}

/// Rasterize premultiplied BGRA pixels for the resting side-edge sliver at `scale`.
fn render_sliver_bgra(side: Side, scale: f32) -> (i32, i32, Vec<u8>) {
    let w = (LOGICAL_W * scale).ceil().max(8.0) as i32;
    let h = (LOGICAL_H * scale).ceil().max(24.0) as i32;
    let mut buf = vec![0u8; (w * h * 4) as usize];

    let dot_x = BODY_W * 0.48;
    let dot_cy = LOGICAL_H * 0.5;
    let dot_r = 1.65_f32;
    let dot_ys = [dot_cy - 8.5, dot_cy, dot_cy + 8.5];
    let dot_alphas = [0.46_f32, 0.84_f32, 0.46_f32];

    for py in 0..h {
        for px in 0..w {
            // 4x4 supersampling for razor-sharp anti-aliased concave curves.
            let mut acc_r = 0.0_f32;
            let mut acc_g = 0.0_f32;
            let mut acc_b = 0.0_f32;
            let mut acc_a = 0.0_f32;
            for sy in 0..4 {
                for sx in 0..4 {
                    let lx_raw = (px as f32 + (sx as f32 + 0.5) * 0.25) / scale;
                    let ly = (py as f32 + (sy as f32 + 0.5) * 0.25) / scale;
                    let lx = match side {
                        Side::Left => lx_raw,
                        Side::Right => (w as f32 / scale) - lx_raw,
                    };
                    let d = sliver_sdf(lx, ly);
                    if d <= 0.0 {
                        // Pure jet-black obsidian body (#030305) with a delicate inner glass rim.
                        let mut r = 4.0_f32;
                        let mut g = 4.0_f32;
                        let mut b = 6.0_f32;
                        let a = 0.96_f32;

                        // Luminous 1px inner edge highlight (not on the bezel edge x < 1).
                        if d > -1.05 && lx > 1.2 {
                            let rim = (1.0 + d / 1.05).clamp(0.0, 1.0) * 0.17;
                            r += 255.0 * rim;
                            g += 255.0 * rim;
                            b += 255.0 * rim;
                        }

                        // Three subtle pearl dots centered vertically inside the sliver.
                        for (&dy, &da) in dot_ys.iter().zip(dot_alphas.iter()) {
                            let dd = ((lx - dot_x).powi(2) + (ly - dy).powi(2)).sqrt();
                            if dd < dot_r {
                                r = r * (1.0 - da) + 244.0 * da;
                                g = g * (1.0 - da) + 244.0 * da;
                                b = b * (1.0 - da) + 248.0 * da;
                            }
                        }

                        acc_r += r * a;
                        acc_g += g * a;
                        acc_b += b * a;
                        acc_a += a;
                    } else if d < 2.2 {
                        // Soft dark contact drop shadow so the sliver reads on bright wallpapers.
                        let sh = ((1.0 - d / 2.2).powi(2)) * 0.32;
                        acc_a += sh;
                    }
                }
            }
            let idx = ((py * w + px) * 4) as usize;
            let a = (acc_a / 16.0).clamp(0.0, 1.0);
            let r = (acc_r / 16.0).clamp(0.0, 255.0);
            let g = (acc_g / 16.0).clamp(0.0, 255.0);
            let b = (acc_b / 16.0).clamp(0.0, 255.0);
            buf[idx] = b.round() as u8;
            buf[idx + 1] = g.round() as u8;
            buf[idx + 2] = r.round() as u8;
            buf[idx + 3] = (a * 255.0).round() as u8;
        }
    }
    (w, h, buf)
}

/// Show the resting side-edge sliver at the middle of `work` `(left, top, right, bottom)`, or hide
/// it when `side` is `None`. Runs asynchronously on the main UI thread so callers never block.
pub fn sync(app: &AppHandle, side: Option<Side>, work: (i32, i32, i32, i32), scale: f64) {
    let scale = scale.clamp(1.0, 3.0);
    let scale_x100 = (scale * 100.0).round() as u32;
    let w_px = (LOGICAL_W * scale as f32).ceil().max(8.0) as i32;
    let h_px = (LOGICAL_H * scale as f32).ceil().max(24.0) as i32;
    let pos = match side {
        Some(Side::Left) => (work.0, work.1 + ((work.3 - work.1) - h_px) / 2),
        Some(Side::Right) => (work.2 - w_px, work.1 + ((work.3 - work.1) - h_px) / 2),
        None => (0, 0),
    };

    // Fast path: skip dispatching to the main thread when nothing changed.
    {
        let st = STATE.lock();
        if side.is_none() && !st.visible {
            return;
        }
        if let Some(s) = side {
            if st.visible && st.side == Some(s) && st.scale_x100 == scale_x100 && st.pos == pos {
                return;
            }
        }
    }

    let _ = app.run_on_main_thread(move || {
        apply_on_ui_thread(side, pos, scale as f32, scale_x100);
    });
}

/// Convenience helper to hide the sliver immediately.
pub fn hide(app: &AppHandle) {
    sync(app, None, (0, 0, 0, 0), 1.0);
}

fn apply_on_ui_thread(side: Option<Side>, pos: (i32, i32), scale: f32, scale_x100: u32) {
    use windows::core::w;
    use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER,
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, IsWindow, SetWindowPos, ShowWindow, UpdateLayeredWindow, HWND_TOPMOST, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, ULW_ALPHA, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    let mut st = STATE.lock();
    let Some(side) = side else {
        if st.visible && st.hwnd != 0 {
            let hwnd = HWND(st.hwnd as *mut _);
            unsafe {
                if IsWindow(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            }
            st.visible = false;
        }
        return;
    };

    let hwnd = if st.hwnd != 0 && unsafe { IsWindow(HWND(st.hwnd as *mut _)).as_bool() } {
        HWND(st.hwnd as *mut _)
    } else {
        let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        let Ok(h) = (unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
                w!("STATIC"),
                w!("Vellum Edge Sliver"),
                WS_POPUP,
                pos.0,
                pos.1,
                16,
                84,
                None,
                None,
                hinst,
                None,
            )
        }) else {
            return;
        };
        st.hwnd = h.0 as isize;
        st.side = None;
        h
    };

    let need_paint = st.side != Some(side) || st.scale_x100 != scale_x100;
    if need_paint || st.pos != pos || !st.visible {
        let (w, h, pixels) = render_sliver_bgra(side, scale);
        unsafe {
            let mem_dc = CreateCompatibleDC(None);
            if !mem_dc.is_invalid() {
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h, // top-down DIB
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
                if let Ok(hbmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                    if !bits.is_null() {
                        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, pixels.len());
                        let old = SelectObject(mem_dc, hbmp);
                        let pt_dst = POINT { x: pos.0, y: pos.1 };
                        let sz = SIZE { cx: w, cy: h };
                        let pt_src = POINT { x: 0, y: 0 };
                        let blend = BLENDFUNCTION {
                            BlendOp: AC_SRC_OVER as u8,
                            BlendFlags: 0,
                            SourceConstantAlpha: 255,
                            AlphaFormat: AC_SRC_ALPHA as u8,
                        };
                        let _ = UpdateLayeredWindow(hwnd, None, Some(&pt_dst), Some(&sz), mem_dc, Some(&pt_src), COLORREF(0), Some(&blend), ULW_ALPHA);
                        let _ = SelectObject(mem_dc, old);
                    }
                    let _ = DeleteObject(hbmp);
                }
                let _ = DeleteDC(mem_dc);
            }
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        st.side = Some(side);
        st.scale_x100 = scale_x100;
        st.pos = pos;
        st.visible = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliver_sdf_is_inside_tab_and_shoulders_and_outside_far_edge() {
        // Center of tab body is solidly inside.
        assert!(sliver_sdf(BODY_W * 0.5, LOGICAL_H * 0.5) < 0.0);
        // Far right past the tab is outside.
        assert!(sliver_sdf(LOGICAL_W - 0.5, LOGICAL_H * 0.5) > 0.0);
        // Top-left bezel corner (inside concave shoulder) is inside; (BODY_W - 0.5, 1) is outside the curve.
        assert!(sliver_sdf(0.5, 4.0) < 0.0);
        assert!(sliver_sdf(BODY_W - 0.5, 1.0) > 0.0);
    }

    #[test]
    fn sliver_renders_non_empty_pixels_for_both_sides() {
        for side in [Side::Left, Side::Right] {
            let (w, h, px) = render_sliver_bgra(side, 1.5);
            assert_eq!(px.len(), (w * h * 4) as usize);
            assert!(px.chunks_exact(4).any(|c| c[3] > 200));
        }
    }
}
