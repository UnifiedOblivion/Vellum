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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Target {
    side: Option<Side>,
    hovered: bool,
    scale_x100: u32,
    pos: (i32, i32),
}

impl Target {
    const HIDDEN: Self = Self { side: None, hovered: false, scale_x100: 0, pos: (0, 0) };
}

struct CachedBitmap {
    w: i32,
    h: i32,
    pixels: Vec<u8>,
}

struct State {
    hwnd: isize,
    /// Latest state requested by callers (checked on the fast path so a `hide` queued behind a
    /// pending `show` is never skipped).
    requested: Target,
    /// Last state actually painted/applied on the UI thread.
    applied: Target,
    /// Cached 4x4 supersampled BGRA bitmaps for `[rest, hovered]` on the active `(side, scale_x100)`.
    /// Eliminates ~112k SDF evaluations per hover/unhover or hide/re-show transition (~32 KB total).
    cache_key: Option<(Side, u32)>,
    cache: [Option<CachedBitmap>; 2],
}

static STATE: Mutex<State> = Mutex::new(State {
    hwnd: 0,
    requested: Target::HIDDEN,
    applied: Target::HIDDEN,
    cache_key: None,
    cache: [None, None],
});

/// Logical dimensions of the resting side-edge sliver canvas (wide enough for both rest and hover).
const LOGICAL_W: f32 = 22.0;
const LOGICAL_H: f32 = 118.0;

#[derive(Clone, Copy)]
struct Profile {
    body_w: f32,
    corner_r: f32,
    shoulder: f32,
}

/// Tangent-matched C1 S-curve geometry (`shoulder + corner_r == body_w`).
/// Hovering subtly swells the tab from 13 -> 16 px with slightly brighter pearl reeds before
/// the WebView2 Answers sidebar glides open.
const fn profile_for(hovered: bool) -> Profile {
    if hovered {
        Profile { body_w: 16.0, corner_r: 7.0, shoulder: 9.0 }
    } else {
        Profile { body_w: 13.0, corner_r: 6.0, shoulder: 7.0 }
    }
}

/// Rightmost x of the left-anchored C1 S-curve sliver at distance `u` from the top or bottom end.
fn sliver_edge_x(u: f32, p: Profile) -> f32 {
    if u <= 0.0 {
        0.0
    } else if u <= p.shoulder {
        p.shoulder - (p.shoulder * p.shoulder - u * u).max(0.0).sqrt()
    } else if u <= p.shoulder + p.corner_r {
        let t = (p.shoulder + p.corner_r) - u;
        p.shoulder + (p.corner_r * p.corner_r - t * t).max(0.0).sqrt()
    } else {
        p.body_w
    }
}

/// Signed Euclidean distance to the left-anchored concave-shouldered sliver profile (negative = inside).
/// Right-edge mirrors `x -> width - x`. Has zero interior seams so the 1px inner rim traces only
/// the outer silhouette.
fn sliver_sdf(x: f32, y: f32, hovered: bool) -> f32 {
    let p = profile_for(hovered);
    let half_h = LOGICAL_H * 0.5;
    let u = half_h - (y - half_h).abs();

    // Distance to the 3 smooth silhouette pieces in the symmetric half-plane u in [0, half_h]:
    // 1) Concave shoulder quarter-arc: center (shoulder, 0), radius shoulder, angle in [pi/2, pi].
    let d_concave = if x <= p.shoulder && u >= 0.0 {
        let vx = x - p.shoulder;
        let vy = u;
        ((vx * vx + vy * vy).sqrt() - p.shoulder).abs()
    } else {
        let d0 = (x * x + u * u).sqrt();
        let d1 = ((x - p.shoulder).powi(2) + (u - p.shoulder).powi(2)).sqrt();
        d0.min(d1)
    };

    // 2) Convex corner quarter-arc: center (shoulder, shoulder + corner_r), radius corner_r,
    //    spanning x >= shoulder, u <= shoulder + corner_r.
    let cy_arc = p.shoulder + p.corner_r;
    let d_convex = if x >= p.shoulder && u <= cy_arc {
        let vx = x - p.shoulder;
        let vy = u - cy_arc;
        ((vx * vx + vy * vy).sqrt() - p.corner_r).abs()
    } else {
        let d0 = ((x - p.shoulder).powi(2) + (u - p.shoulder).powi(2)).sqrt();
        let d1 = ((x - p.body_w).powi(2) + (u - cy_arc).powi(2)).sqrt();
        d0.min(d1)
    };

    // 3) Straight outer edge: x = body_w, u in [cy_arc, half_h].
    let cu = u.clamp(cy_arc, half_h);
    let d_straight = ((x - p.body_w).powi(2) + (u - cu).powi(2)).sqrt();

    let dist = d_concave.min(d_convex).min(d_straight);
    let inside = x >= 0.0 && u >= 0.0 && x <= sliver_edge_x(u, p);
    if inside { -dist } else { dist }
}

/// Rasterize premultiplied BGRA pixels for the resting side-edge sliver at `scale`.
fn render_sliver_bgra(side: Side, scale: f32, hovered: bool) -> (i32, i32, Vec<u8>) {
    let p = profile_for(hovered);
    let w = (LOGICAL_W * scale).ceil().max(8.0) as i32;
    let h = (LOGICAL_H * scale).ceil().max(24.0) as i32;
    let mut buf = vec![0u8; (w * h * 4) as usize];

    let reed_x = p.body_w * 0.48;
    let reed_cy = LOGICAL_H * 0.5;
    let reed_hw = 1.0_f32;
    let reed_step = if hovered { 13.0_f32 } else { 11.5_f32 };
    let reeds: [(f32, f32, f32); 3] = if hovered {
        [(reed_cy - reed_step, 3.8, 0.68), (reed_cy, 7.2, 0.98), (reed_cy + reed_step, 3.8, 0.68)]
    } else {
        [(reed_cy - reed_step, 3.2, 0.48), (reed_cy, 6.0, 0.85), (reed_cy + reed_step, 3.2, 0.48)]
    };
    let rim_strength = if hovered { 0.27_f32 } else { 0.17_f32 };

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
                    let d = sliver_sdf(lx, ly, hovered);
                    if d <= 0.0 {
                        // Pure jet-black obsidian body (#020204) with a delicate inner glass rim.
                        let mut r = 2.0_f32;
                        let mut g = 2.0_f32;
                        let mut b = 4.0_f32;
                        let a = 0.98_f32;

                        // Luminous 1px inner edge highlight (not on the bezel edge x < 1).
                        if d > -1.05 && lx > 1.2 {
                            let rim = (1.0 + d / 1.05).clamp(0.0, 1.0) * rim_strength;
                            r += 255.0 * rim;
                            g += 255.0 * rim;
                            b += 255.0 * rim;
                        }

                        // Three machined vertical pearl micro-reeds centered inside the sliver
                        // (echoing the resting pill's reeds under DESIGN.md's Shape Rule).
                        for &(ry, half_len, ra) in &reeds {
                            let dx = (lx - reed_x).abs();
                            let dy = ((ly - ry).abs() - (half_len - reed_hw)).max(0.0);
                            if (dx * dx + dy * dy).sqrt() < reed_hw {
                                r = r * (1.0 - ra) + 244.0 * ra;
                                g = g * (1.0 - ra) + 244.0 * ra;
                                b = b * (1.0 - ra) + 248.0 * ra;
                            }
                        }

                        acc_r += r * a;
                        acc_g += g * a;
                        acc_b += b * a;
                        acc_a += a;
                    } else if d < 2.6 {
                        // Soft dark contact drop shadow so the sliver reads on bright wallpapers.
                        let sh = ((1.0 - d / 2.6).powi(2)) * if hovered { 0.38 } else { 0.30 };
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

/// Return cached BGRA pixels for `(side, scale_x100, hovered)`, rasterizing at most once per
/// hover state on the active monitor DPI and side.
fn cached_sliver_bgra(st: &mut State, side: Side, scale_x100: u32, hovered: bool) -> (i32, i32, &[u8]) {
    let key = (side, scale_x100);
    if st.cache_key != Some(key) {
        st.cache_key = Some(key);
        st.cache = [None, None];
    }
    let slot = usize::from(hovered);
    let entry = st.cache[slot].get_or_insert_with(|| {
        let scale = (scale_x100 as f32 / 100.0).clamp(1.0, 3.0);
        let (w, h, pixels) = render_sliver_bgra(side, scale, hovered);
        CachedBitmap { w, h, pixels }
    });
    (entry.w, entry.h, &entry.pixels)
}

/// Show the resting side-edge sliver at the middle of `work` `(left, top, right, bottom)`, or hide
/// it when `side` is `None`. Runs asynchronously on the main UI thread so callers never block.
pub fn sync(app: &AppHandle, side: Option<Side>, work: (i32, i32, i32, i32), scale: f64, hovered: bool) {
    let scale = scale.clamp(1.0, 3.0);
    let scale_x100 = (scale * 100.0).round() as u32;
    let w_px = (LOGICAL_W * scale as f32).ceil().max(8.0) as i32;
    let h_px = (LOGICAL_H * scale as f32).ceil().max(24.0) as i32;
    let pos = match side {
        Some(Side::Left) => (work.0, work.1 + ((work.3 - work.1) - h_px) / 2),
        Some(Side::Right) => (work.2 - w_px, work.1 + ((work.3 - work.1) - h_px) / 2),
        None => (0, 0),
    };

    let target = match side {
        Some(s) => Target { side: Some(s), hovered, scale_x100, pos },
        None => Target::HIDDEN,
    };

    // Fast path: compare against the latest *requested* state so a hide queued right after a show
    // is never skipped before the UI thread runs.
    {
        let mut st = STATE.lock();
        if st.requested == target {
            return;
        }
        st.requested = target;
    }

    let _ = app.run_on_main_thread(move || {
        apply_on_ui_thread();
    });
}

/// Convenience helper to hide the sliver immediately.
pub fn hide(app: &AppHandle) {
    sync(app, None, (0, 0, 0, 0), 1.0, false);
}

fn apply_on_ui_thread() {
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
    let target = st.requested;
    if st.applied == target {
        return;
    }
    let Some(side) = target.side else {
        if st.applied.side.is_some() && st.hwnd != 0 {
            let hwnd = HWND(st.hwnd as *mut _);
            unsafe {
                if IsWindow(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            }
        }
        st.applied = Target::HIDDEN;
        return;
    };

    let pos = target.pos;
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
                22,
                118,
                None,
                None,
                hinst,
                None,
            )
        }) else {
            return;
        };
        st.hwnd = h.0 as isize;
        st.applied = Target::HIDDEN;
        h
    };

    let (w, h, pixels) = cached_sliver_bgra(&mut st, side, target.scale_x100, target.hovered);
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
    st.applied = target;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliver_sdf_is_inside_tab_and_shoulders_and_outside_far_edge() {
        let rest = profile_for(false);
        let hover = profile_for(true);
        // Center of tab body is solidly inside in both rest and hover.
        assert!(sliver_sdf(rest.body_w * 0.5, LOGICAL_H * 0.5, false) < 0.0);
        assert!(sliver_sdf(hover.body_w * 0.5, LOGICAL_H * 0.5, true) < 0.0);
        // Hover expands body beyond resting edge (14.5 px is outside at rest, inside on hover).
        assert!(sliver_sdf(14.5, LOGICAL_H * 0.5, false) > 0.0);
        assert!(sliver_sdf(14.5, LOGICAL_H * 0.5, true) < 0.0);
        // Far right past the tab is outside.
        assert!(sliver_sdf(LOGICAL_W - 0.5, LOGICAL_H * 0.5, true) > 0.0);
        // Top-left bezel corner (inside concave shoulder) is inside; (body_w - 0.5, 1) is outside the curve.
        assert!(sliver_sdf(0.5, 4.0, false) < 0.0);
        assert!(sliver_sdf(rest.body_w - 0.5, 1.0, false) > 0.0);
    }

    #[test]
    fn sliver_renders_non_empty_pixels_for_both_sides_and_hover() {
        for side in [Side::Left, Side::Right] {
            let (w_r, h_r, px_r) = render_sliver_bgra(side, 1.5, false);
            let (w_h, h_h, px_h) = render_sliver_bgra(side, 1.5, true);
            assert_eq!((w_r, h_r), (w_h, h_h));
            assert_eq!(px_r.len(), (w_r * h_r * 4) as usize);
            let opaque_rest = px_r.chunks_exact(4).filter(|c| c[3] > 200).count();
            let opaque_hover = px_h.chunks_exact(4).filter(|c| c[3] > 200).count();
            assert!(opaque_rest > 0);
            assert!(opaque_hover > opaque_rest, "hovered sliver should subtly expand");
        }
    }

    #[test]
    fn sliver_cache_matches_fresh_render_and_invalidates_on_side_or_scale_change() {
        let mut st = State { hwnd: 0, requested: Target::HIDDEN, applied: Target::HIDDEN, cache_key: None, cache: [None, None] };
        let expected_left = render_sliver_bgra(Side::Left, 1.5, false);
        let (w1, h1, p1) = cached_sliver_bgra(&mut st, Side::Left, 150, false);
        assert_eq!((w1, h1), (expected_left.0, expected_left.1));
        assert_eq!(p1, expected_left.2.as_slice());
        // Second hover slot populates alongside rest without evicting rest.
        let expected_hover = render_sliver_bgra(Side::Left, 1.5, true);
        let (_, _, p2) = cached_sliver_bgra(&mut st, Side::Left, 150, true);
        assert_eq!(p2, expected_hover.2.as_slice());
        assert!(st.cache[0].is_some() && st.cache[1].is_some());
        // Switching side or DPI invalidates both slots cleanly.
        let expected_right = render_sliver_bgra(Side::Right, 1.5, false);
        let (_, _, p3) = cached_sliver_bgra(&mut st, Side::Right, 150, false);
        assert_eq!(p3, expected_right.2.as_slice());
        assert!(st.cache[0].is_some() && st.cache[1].is_none());
    }
}
