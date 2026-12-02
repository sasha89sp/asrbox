use std::mem;
use std::path::{Path, PathBuf};

use asrbox_platform_api::RgbaImage;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::{
    IShellLinkW, SHGetFileInfoW, SHGetNameFromIDList, ShellLink, SHFILEINFOW, SHGFI_ICON,
    SHGFI_LARGEICON, SIGDN_DESKTOPABSOLUTEPARSING, SLGP_RAWPATH,
};
use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;

use crate::icons::{hicon_to_rgba, to_wide};

#[derive(Debug, Default)]
pub(crate) struct LnkIconInfo {
    pub icon_path: Option<PathBuf>,
    pub icon_index: i32,
    pub target_path: Option<PathBuf>,
}

pub(crate) fn resolve_lnk_icon_info(lnk_path: &Path) -> Option<LnkIconInfo> {
    let wide = to_wide(lnk_path);
    // SAFETY: COM is initialized on UI thread; COM interfaces are RAII-released.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;

        let mut icon_buf = [0u16; 520];
        let mut icon_index = 0i32;
        let icon_path = if link
            .GetIconLocation(&mut icon_buf, &mut icon_index as *mut i32)
            .is_ok()
        {
            extract_expanded_path(&icon_buf)
        } else {
            None
        };

        let mut target_buf = [0u16; 520];
        let target_path = if link
            .GetPath(&mut target_buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .is_ok()
        {
            extract_expanded_path(&target_buf)
        } else {
            None
        };

        Some(LnkIconInfo {
            icon_path,
            icon_index,
            target_path,
        })
    }
}

pub(crate) fn is_system_command_host(exe_name_lower: &str) -> bool {
    matches!(
        exe_name_lower,
        "explorer.exe"
            | "rundll32.exe"
            | "cmd.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "shutdown.exe"
            | "control.exe"
            | "wscript.exe"
            | "cscript.exe"
            | "conhost.exe"
            | "mmc.exe"
            | "msiexec.exe"
    )
}

pub(crate) fn lnk_has_arguments(lnk_path: &Path) -> bool {
    if !has_ext(lnk_path, "lnk") || !lnk_path.is_file() {
        return false;
    }
    let wide = to_wide(lnk_path);
    // SAFETY: Balanced STA COM init for IShellLinkW::GetArguments.
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let need_uninit = hr.is_ok();
        let has_args = (|| -> bool {
            let Ok(link) =
                CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
            else {
                return false;
            };
            let Ok(persist) = link.cast::<IPersistFile>() else {
                return false;
            };
            if persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).is_err() {
                return false;
            }
            let mut args_buf = [0u16; 520];
            if link.GetArguments(&mut args_buf).is_ok() {
                let end = args_buf
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(args_buf.len());
                return !String::from_utf16_lossy(&args_buf[..end]).trim().is_empty();
            }
            false
        })();
        if need_uninit {
            CoUninitialize();
        }
        has_args
    }
}

/// Resolves PIDL-only `.lnk` shortcuts pointing to virtual shell namespaces
/// (such as "This PC" / "Recycle Bin" `::{CLSID}`) so Explorer can launch them instantly.
pub(crate) fn resolve_lnk_virtual_shell_target(lnk_path: &Path) -> Option<String> {
    if !has_ext(lnk_path, "lnk") || !lnk_path.is_file() {
        return None;
    }
    let wide = to_wide(lnk_path);
    // SAFETY: Balanced STA COM init; PIDL and PWSTR are freed via CoTaskMemFree.
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let need_uninit = hr.is_ok();
        let res = (|| -> Option<String> {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist: IPersistFile = link.cast().ok()?;
            persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;

            let mut target_buf = [0u16; 520];
            if link
                .GetPath(&mut target_buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
                .is_ok()
                && extract_expanded_path(&target_buf).is_some()
            {
                return None;
            }
            let pidl = link.GetIDList().ok()?;
            if pidl.is_null() {
                return None;
            }
            let parsed = SHGetNameFromIDList(pidl.cast_const(), SIGDN_DESKTOPABSOLUTEPARSING)
                .ok()
                .map(|pw| {
                    let s = pw.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(pw.0.cast()));
                    s
                });
            CoTaskMemFree(Some(pidl.cast()));
            let raw = parsed?;
            let trimmed = raw.trim();
            let is_virtual =
                trimmed.starts_with("::{") || trimmed.to_ascii_lowercase().starts_with("shell:");
            is_virtual.then(|| trimmed.to_owned())
        })();
        if need_uninit {
            CoUninitialize();
        }
        res
    }
}

/// Resolves a `.lnk` directly to its target `.exe` only when the shortcut is a plain app launch
/// without CLI arguments, custom icon, custom working directory, or system command host.
pub fn resolve_simple_lnk_exe(lnk_path: &Path) -> Option<PathBuf> {
    if !has_ext(lnk_path, "lnk") || !lnk_path.is_file() {
        return None;
    }
    let wide = to_wide(lnk_path);
    // SAFETY: Balanced STA COM init for IShellLinkW; interfaces are RAII-released.
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let need_uninit = hr.is_ok();
        let res = (|| -> Option<PathBuf> {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist: IPersistFile = link.cast().ok()?;
            persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;

            let mut args_buf = [0u16; 520];
            if link.GetArguments(&mut args_buf).is_ok() {
                let end = args_buf
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(args_buf.len());
                if !String::from_utf16_lossy(&args_buf[..end]).trim().is_empty() {
                    return None;
                }
            }

            let mut target_buf = [0u16; 520];
            link.GetPath(&mut target_buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
                .ok()?;
            let target = extract_expanded_path(&target_buf)?;
            if !has_ext(&target, "exe") || !target.is_file() {
                return None;
            }
            let exe_lower = target
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if is_system_command_host(&exe_lower) {
                return None;
            }

            let mut wd_buf = [0u16; 520];
            if link.GetWorkingDirectory(&mut wd_buf).is_ok() {
                if let Some(wd) = extract_expanded_path(&wd_buf) {
                    let parent_same = target.parent().is_some_and(|p| {
                        p.to_string_lossy()
                            .trim_end_matches('\\')
                            .eq_ignore_ascii_case(wd.to_string_lossy().trim_end_matches('\\'))
                    });
                    if !parent_same {
                        return None;
                    }
                }
            }

            let mut icon_buf = [0u16; 520];
            let mut icon_index = 0i32;
            if link
                .GetIconLocation(&mut icon_buf, &mut icon_index as *mut i32)
                .is_ok()
            {
                if let Some(icon_p) = extract_expanded_path(&icon_buf) {
                    let same = icon_p
                        .to_string_lossy()
                        .eq_ignore_ascii_case(&target.to_string_lossy());
                    if !same || icon_index != 0 {
                        return None;
                    }
                }
            }
            Some(target)
        })();
        if need_uninit {
            CoUninitialize();
        }
        res
    }
}

pub(crate) fn resolve_url_icon_info(url_path: &Path) -> Option<(PathBuf, i32)> {
    let text = std::fs::read_to_string(url_path).ok()?;
    let mut icon_file: Option<PathBuf> = None;
    let mut icon_index = 0i32;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("IconFile") && !val.is_empty() {
                let wide: Vec<u16> = val.encode_utf16().chain(std::iter::once(0)).collect();
                icon_file = extract_expanded_path(&wide).or_else(|| Some(PathBuf::from(val)));
            } else if key.eq_ignore_ascii_case("IconIndex") {
                icon_index = val.parse::<i32>().unwrap_or(0);
            }
        }
    }
    icon_file.map(|p| (p, icon_index))
}

pub(crate) fn load_shgetfileinfo_icon(path: &Path, size_px: u32) -> Result<RgbaImage, String> {
    let wide = to_wide(path);
    let mut info = SHFILEINFOW::default();
    let cb = u32::try_from(mem::size_of::<SHFILEINFOW>()).unwrap_or(0);
    // SAFETY: `wide` is NUL-terminated; returned HICON is destroyed after rasterization.
    let mut ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info as *mut SHFILEINFOW),
            cb,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if ok == 0 || info.hIcon.is_invalid() {
        let is_dir_like = path.extension().is_none() || path.is_dir();
        let attrs = FILE_FLAGS_AND_ATTRIBUTES(if is_dir_like { 0x0010 } else { 0x0080 });
        let flags =
            SHGFI_ICON | SHGFI_LARGEICON | windows::Win32::UI::Shell::SHGFI_FLAGS(0x0000_0010);
        // SAFETY: `wide` is NUL-terminated; fallback uses SHGFI_USEFILEATTRIBUTES.
        ok = unsafe {
            SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                attrs,
                Some(&mut info as *mut SHFILEINFOW),
                cb,
                flags,
            )
        };
    }
    if ok == 0 || info.hIcon.is_invalid() {
        return Err("SHGetFileInfoW returned no icon".to_owned());
    }
    let res = hicon_to_rgba(info.hIcon, size_px);
    // SAFETY: `info.hIcon` was created by SHGetFileInfoW and is destroyed once.
    unsafe {
        let _ = DestroyIcon(info.hIcon);
    }
    res
}

/// Detects the hollow gray border box Windows Explorer draws around legacy 32px icons
/// when `IShellItemImageFactory::GetImage(128x128, SIIGBF_ICONONLY)` is called.
pub(crate) fn has_explorer_frame_box(img: &RgbaImage) -> bool {
    let (w, h) = (img.width as usize, img.height as usize);
    if w < 48 || h < 48 || img.pixels.len() < w * h * 4 {
        return false;
    }
    if !perimeter_looks_like_gray_border(img, w, h) {
        return false;
    }
    inner_moat_is_empty(img, w, h)
}

fn perimeter_looks_like_gray_border(img: &RgbaImage, w: usize, h: usize) -> bool {
    let mut total = 0usize;
    let mut gray_edge = 0usize;
    for x in 0..w {
        for y in [0, h - 1] {
            total += 1;
            if is_low_chroma_border_pixel(pixel_at(img, w, x, y)) {
                gray_edge += 1;
            }
        }
    }
    for y in 1..h.saturating_sub(1) {
        for x in [0, w - 1] {
            total += 1;
            if is_low_chroma_border_pixel(pixel_at(img, w, x, y)) {
                gray_edge += 1;
            }
        }
    }
    total > 0 && gray_edge * 100 >= total * 78
}

fn inner_moat_is_empty(img: &RgbaImage, w: usize, h: usize) -> bool {
    let m0 = (w.min(h) / 14).clamp(4, 10);
    let m1 = (m0 + 4).min(w.min(h) / 4);
    let mut total = 0usize;
    let mut sparse = 0usize;
    let sample = pixel_at(img, w, m0, m0);

    for d in m0..m1 {
        for x in d..w.saturating_sub(d) {
            for y in [d, h - 1 - d] {
                total += 1;
                if is_moat_pixel(pixel_at(img, w, x, y), sample) {
                    sparse += 1;
                }
            }
        }
        for y in (d + 1)..h.saturating_sub(d + 1) {
            for x in [d, w - 1 - d] {
                total += 1;
                if is_moat_pixel(pixel_at(img, w, x, y), sample) {
                    sparse += 1;
                }
            }
        }
    }
    total > 0 && sparse * 100 >= total * 80
}

fn pixel_at(img: &RgbaImage, w: usize, x: usize, y: usize) -> [u8; 4] {
    let i = (y * w + x) * 4;
    [
        img.pixels[i],
        img.pixels[i + 1],
        img.pixels[i + 2],
        img.pixels[i + 3],
    ]
}

fn is_low_chroma_border_pixel(px: [u8; 4]) -> bool {
    if px[3] < 24 {
        return false;
    }
    let hi = px[0].max(px[1]).max(px[2]);
    let lo = px[0].min(px[1]).min(px[2]);
    hi.saturating_sub(lo) <= 36
}

fn is_moat_pixel(px: [u8; 4], sample: [u8; 4]) -> bool {
    if px[3] <= 42 {
        return true;
    }
    let hi = px[0].max(px[1]).max(px[2]);
    let lo = px[0].min(px[1]).min(px[2]);
    if hi.saturating_sub(lo) > 22 || hi > 92 {
        return false;
    }
    let diff = (i16::from(px[0]) - i16::from(sample[0])).abs()
        + (i16::from(px[1]) - i16::from(sample[1])).abs()
        + (i16::from(px[2]) - i16::from(sample[2])).abs()
        + (i16::from(px[3]) - i16::from(sample[3])).abs();
    diff <= 32
}

fn extract_expanded_path(buf: &[u16]) -> Option<PathBuf> {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    if end == 0 {
        return None;
    }
    let raw = String::from_utf16_lossy(&buf[..end]);
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let expanded = expand_env_vars(trimmed);
    Some(PathBuf::from(expanded))
}

pub(crate) fn expand_env_vars(raw: &str) -> String {
    if !raw.contains('%') {
        return raw.to_owned();
    }
    let wide: Vec<u16> = raw.encode_utf16().chain(std::iter::once(0)).collect();
    let mut out = [0u16; 1024];
    // SAFETY: `wide` is NUL-terminated; `out` buffer length matches slice capacity.
    let len = unsafe { ExpandEnvironmentStringsW(PCWSTR(wide.as_ptr()), Some(&mut out)) };
    if len == 0 || (len as usize) > out.len() {
        return raw.to_owned();
    }
    let valid = (len as usize).saturating_sub(1);
    String::from_utf16_lossy(&out[..valid])
}

pub(crate) fn has_ext(path: &Path, expected: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case(expected))
        .unwrap_or(false)
}

pub(crate) fn is_executable_ext(path: &Path) -> bool {
    has_ext(path, "exe") || has_ext(path, "dll") || has_ext(path, "icl")
}

pub(crate) fn is_image_ext(path: &Path) -> bool {
    has_ext(path, "png") || has_ext(path, "jpg") || has_ext(path, "jpeg") || has_ext(path, "bmp")
}

pub(crate) fn recover_alpha_from_black_white(black: &mut [u8], white: &[u8]) {
    for (b_px, w_px) in black
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(white.as_chunks::<4>().0.iter())
    {
        let diff = w_px[0]
            .saturating_sub(b_px[0])
            .max(w_px[1].saturating_sub(b_px[1]))
            .max(w_px[2].saturating_sub(b_px[2]));
        b_px[3] = 255u8.saturating_sub(diff);
    }
}

pub(crate) fn bgra_to_rgba(pixels: &mut [u8]) {
    let mut any_alpha = false;
    let mut any_color = false;
    for chunk in pixels.as_chunks_mut::<4>().0 {
        chunk.swap(0, 2);
        if chunk[3] != 0 {
            any_alpha = true;
        }
        if chunk[0] != 0 || chunk[1] != 0 || chunk[2] != 0 {
            any_color = true;
        }
    }
    if !any_alpha && any_color {
        for chunk in pixels.as_chunks_mut::<4>().0 {
            chunk[3] = 255;
        }
    }
}
