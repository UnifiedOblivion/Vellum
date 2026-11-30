//! App icons for History: the icon of the program a dictation went into, extracted from its
//! .exe once and cached as a small PNG in the data folder.

use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::SHDefExtractIconW;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

/// Pixel size of the cached icon (shown at 18-20 px, so 2x for sharp edges on 150% displays).
const SIZE: u32 = 48;

fn cache_dir() -> PathBuf {
    let d = crate::settings::data_dir().join("icons");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// "slack.exe" -> a file name that is safe on disk.
fn cache_file(process: &str) -> Option<PathBuf> {
    let name: String = process.chars().filter(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ' | '(' | ')')).collect();
    let name = name.trim();
    (!name.is_empty() && name.len() < 120).then(|| cache_dir().join(format!("{name}.png")))
}

/// Full path of a running process with this exe name, if one is running.
fn running_path(process: &str) -> Option<String> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = None;
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                if String::from_utf16_lossy(&e.szExeFile[..len]).eq_ignore_ascii_case(process) {
                    if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) {
                        let mut buf = [0u16; 1024];
                        let mut n = buf.len() as u32;
                        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
                        let _ = CloseHandle(h);
                        if ok {
                            found = Some(String::from_utf16_lossy(&buf[..n as usize]));
                            break;
                        }
                    }
                }
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

/// Render the exe's main icon to RGBA PNG bytes.
fn extract_png(exe: &str) -> Option<Vec<u8>> {
    unsafe {
        let wide: Vec<u16> = exe.encode_utf16().chain(std::iter::once(0)).collect();
        let mut icon = HICON::default();
        // LOWORD is the large size we want; the small slot is unused.
        SHDefExtractIconW(PCWSTR(wide.as_ptr()), 0, 0, Some(&mut icon), None, SIZE).ok().ok()?;
        if icon.is_invalid() {
            return None;
        }
        let png = icon_to_png(icon);
        let _ = DestroyIcon(icon);
        png
    }
}

unsafe fn bitmap_bgra(dc: HDC, bmp: HBITMAP, w: i32, h: i32) -> Option<Vec<u8>> {
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut px = vec![0u8; (w * h * 4) as usize];
    let lines = GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
    (lines != 0).then_some(px)
}

unsafe fn icon_to_png(icon: HICON) -> Option<Vec<u8>> {
    let mut ii = ICONINFO::default();
    GetIconInfo(icon, &mut ii).ok()?;
    let mut bm = BITMAP::default();
    let got = GetObjectW(ii.hbmColor, std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _));
    let dc = GetDC(HWND::default());
    let result = (|| {
        if got == 0 || ii.hbmColor.is_invalid() {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight);
        let mut px = bitmap_bgra(dc, ii.hbmColor, w, h)?;
        // Icons without an alpha channel carry their shape in the AND mask instead.
        if px.chunks_exact(4).all(|p| p[3] == 0) {
            let mask = bitmap_bgra(dc, ii.hbmMask, w, h)?;
            for (p, m) in px.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
                p[3] = if m[0] == 0 { 255 } else { 0 };
            }
        }
        // BGRA -> RGBA
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.set_compression(png::Compression::Best);
            let mut wr = enc.write_header().ok()?;
            wr.write_image_data(&px).ok()?;
        }
        Some(out)
    })();
    ReleaseDC(HWND::default(), dc);
    let _ = DeleteObject(ii.hbmColor);
    let _ = DeleteObject(ii.hbmMask);
    result
}

/// Cache the icon for `process` from a known exe path (called after each dictation).
pub fn remember(process: &str, exe: &str) {
    let Some(file) = cache_file(process) else { return };
    if file.exists() || exe.is_empty() {
        return;
    }
    if let Some(png) = extract_png(exe) {
        let _ = std::fs::write(&file, png);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn extracts_a_real_icon() {
        let png = super::extract_png(r"C:\Windows\explorer.exe").expect("explorer icon");
        assert_eq!(&png[1..4], b"PNG");
        if let Ok(dir) = std::env::var("VELLUM_ICON_OUT") {
            std::fs::write(std::path::Path::new(&dir).join("explorer.png"), &png).unwrap();
            if let Some(p) = super::running_path("t3 code (nightly).exe") {
                std::fs::write(std::path::Path::new(&dir).join("t3.png"), super::extract_png(&p).unwrap()).unwrap();
            }
        }
    }
}

/// PNG bytes for `process`: from the cache, or extracted now from a running copy of the app.
pub fn get(process: &str) -> Option<Vec<u8>> {
    let file = cache_file(process)?;
    if let Ok(b) = std::fs::read(&file) {
        return Some(b);
    }
    let exe = running_path(process)?;
    let png = extract_png(&exe)?;
    let _ = std::fs::write(&file, &png);
    Some(png)
}
