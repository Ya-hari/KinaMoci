//! タスクバーに出す、入力モードのアイコン(「あ」「A」)。GDI で、そのつど描く。
//!
//! タスクバーの文字(時計や「日本」)になじむように、標準の太さで、Windows の画面と同じ書体で描く。
//! 4 倍の大きさで描いてから縮める(小さい字を直接描くより、線の太さがそろう)。
//!
//! 背景は透明にする。文字の色は、タスクバーの明るい・暗いに合わせて、呼ぶ側が決める(`taskbar_theme.rs`)。

use std::ffi::c_void;

use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateCompatibleDC,
    CreateDIBSection, CreateFontIndirectW, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER, DT_NOCLIP,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, FW_NORMAL, GdiFlush,
    HBITMAP, LOGFONTW, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow,
    SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, FindWindowW, HICON, ICONINFO};
use windows::core::{PCWSTR, w};

use crate::taskbar_theme::Ink;

/// 縮める前に、何倍の大きさで描くか。
const SUPERSAMPLE: usize = 4;

/// 100% のとき(16 画素の枠)の、書体と文字の大きさ(em の画素数)。
///
/// 仮名は枠いっぱいに字面があるので、欧文より小さくして、見た目の高さをそろえる。
fn font_of(text: &str) -> (PCWSTR, i32) {
    if text.is_ascii() {
        (w!("Segoe UI"), 15)
    } else {
        (w!("Yu Gothic UI"), 14)
    }
}

/// 拡大率(DPI)に合わせた、アイコンの 1 辺の画素数。100% で 16。
fn size_for(dpi: u32) -> i32 {
    ((16 * dpi + 48) / 96).clamp(16, 64) as i32
}

/// タスクバーの DPI。
///
/// この DLL は、打っているアプリの中で動くので、そのままだと、拡大率に対応していないアプリでは 96 が返り、
/// 引き伸ばされてぼやける。聞くあいだだけ、このスレッドを、モニターごとの DPI に対応させる。
fn taskbar_dpi() -> u32 {
    // SAFETY: このスレッドの設定を変えて、下で戻す
    let old = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    // SAFETY: 窓を探して、値を読むだけ。見つからなければ(AppContainer など)、システムの DPI
    let dpi = unsafe {
        FindWindowW(w!("Shell_TrayWnd"), None)
            .ok()
            .map(|taskbar| GetDpiForWindow(taskbar))
            .filter(|dpi| *dpi > 0)
            .unwrap_or_else(|| GetDpiForSystem())
    };
    if !old.0.is_null() {
        // SAFETY: 上で受け取った、元の設定
        unsafe { SetThreadDpiAwarenessContext(old) };
    }
    dpi
}

/// `text`(1 文字)のアイコンを、`ink` の色で作る。作れなければ `None`。受け取った側が、`DestroyIcon` する。
pub fn create(text: &str, ink: Ink) -> Option<HICON> {
    draw(text, size_for(taskbar_dpi()), ink)
}

fn draw(text: &str, size: i32, [red, green, blue]: Ink) -> Option<HICON> {
    let big = size as usize * SUPERSAMPLE;
    let alpha = shrink(&paint(text, size)?, big);
    let (color, bits) = bitmap(size)?;
    // SAFETY: `bits` は、`size` × `size` の 32 ビットの画素(`CreateDIBSection` が確保した)
    let pixels =
        unsafe { std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), (size * size) as usize) };
    for (pixel, alpha) in pixels.iter_mut().zip(alpha) {
        *pixel = [blue, green, red, alpha];
    }
    let icon = combine(size, color);
    // SAFETY: このモジュールが作って、どの DC にも選んでいないビットマップ(アイコンは、写しを持つ)
    let _ = unsafe { DeleteObject(color.into()) };
    icon
}

/// 上から下へ並ぶ、32 ビットのビットマップを作る(中身は 0)。呼んだ側が、`DeleteObject` する。
fn bitmap(size: i32) -> Option<(HBITMAP, *mut c_void)> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..BITMAPINFOHEADER::default()
        },
        ..BITMAPINFO::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    // SAFETY: `info` は有効。`bits` は有効な書き込み先
    let bitmap =
        unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
    if bits.is_null() {
        // SAFETY: 上で作ったビットマップ
        let _ = unsafe { DeleteObject(bitmap.into()) };
        return None;
    }
    Some((bitmap, bits))
}

/// `size` の `SUPERSAMPLE` 倍の枠の中央に文字を描いて、画素ごとの濃さを返す。
fn paint(text: &str, size: i32) -> Option<Vec<u8>> {
    let big = size * SUPERSAMPLE as i32;
    let (face, em) = font_of(text);
    let mut logfont = LOGFONTW {
        lfHeight: -(em * big / 16),
        lfWeight: FW_NORMAL.0 as i32,
        lfCharSet: DEFAULT_CHARSET,
        lfQuality: ANTIALIASED_QUALITY,
        ..LOGFONTW::default()
    };
    // SAFETY: `w!` の、0 で終わる文字列
    for (to, from) in logfont.lfFaceName.iter_mut().zip(unsafe { face.as_wide() }) {
        *to = *from;
    }
    let (color, bits) = bitmap(big)?;
    // SAFETY: 画面に合わせた、メモリの DC を作る(下で消す)
    let dc = unsafe { CreateCompatibleDC(None) };
    if dc.is_invalid() {
        // SAFETY: 上で作ったビットマップ
        let _ = unsafe { DeleteObject(color.into()) };
        return None;
    }
    // SAFETY: `logfont` は有効
    let font = unsafe { CreateFontIndirectW(&logfont) };
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: big,
        bottom: big,
    };
    // SAFETY: `dc`・`color`・`font`・`wide`・`rect` は有効。選んだものは、戻してから消す
    unsafe {
        let old_bitmap = SelectObject(dc, color.into());
        let old_font = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00FF_FFFF));
        DrawTextW(
            dc,
            &mut wide,
            &mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_NOCLIP,
        );
        let _ = GdiFlush();
        SelectObject(dc, old_font);
        SelectObject(dc, old_bitmap);
        let _ = DeleteObject(font.into());
        let _ = DeleteDC(dc);
    }
    // SAFETY: `bits` は、`big` × `big` の 32 ビットの画素。ビットマップは、まだ生きている
    let pixels =
        unsafe { std::slice::from_raw_parts(bits.cast::<[u8; 4]>(), (big * big) as usize) };
    // 白で描いたので、明るさがそのまま濃さになる
    let ink = pixels.iter().map(|p| p[0].max(p[1]).max(p[2])).collect();
    // SAFETY: このモジュールが作って、どの DC にも選んでいないビットマップ
    let _ = unsafe { DeleteObject(color.into()) };
    Some(ink)
}

/// 描いた字(`big` × `big`)を、字面が枠の中央に来るように置き直して、`1 / SUPERSAMPLE` に縮める。
///
/// 字の下の端は、縮めたあとの画素の境目に合わせる(下の線がぼやけないように)。
fn shrink(ink: &[u8], big: usize) -> Vec<u8> {
    let size = big / SUPERSAMPLE;
    let used = |i: &usize| ink[*i] > 0;
    let rows = || (0..ink.len()).filter(used).map(|i| i / big);
    let columns = || (0..ink.len()).filter(used).map(|i| i % big);
    let (Some(top), Some(bottom), Some(left), Some(right)) =
        (rows().min(), rows().max(), columns().min(), columns().max())
    else {
        return vec![0; size * size];
    };
    let (width, height) = (right - left + 1, bottom - top + 1);
    let new_left = (big - width) / 2;
    let new_bottom = ((big + height) / 2).next_multiple_of(SUPERSAMPLE).min(big);
    let (dx, dy) = (
        new_left as isize - left as isize,
        new_bottom as isize - (bottom + 1) as isize,
    );
    let at = |x: isize, y: isize| -> u32 {
        let inside = |v: isize| (0..big as isize).contains(&v);
        if inside(x) && inside(y) {
            u32::from(ink[y as usize * big + x as usize])
        } else {
            0
        }
    };
    let area = (SUPERSAMPLE * SUPERSAMPLE) as u32;
    (0..size * size)
        .map(|i| {
            let (x, y) = (i % size * SUPERSAMPLE, i / size * SUPERSAMPLE);
            let sum: u32 = (0..SUPERSAMPLE * SUPERSAMPLE)
                .map(|j| {
                    at(
                        (x + j % SUPERSAMPLE) as isize - dx,
                        (y + j / SUPERSAMPLE) as isize - dy,
                    )
                })
                .sum();
            darken(((sum + area / 2) / area) as u8)
        })
        .collect()
}

/// 縮めると、細い線が薄くなる。画面の文字(ヒンティングで線を画素にそろえる)に濃さを近づけるため、
/// 半端な濃さを少し濃くする(0 と 255 は、そのまま)。
fn darken(alpha: u8) -> u8 {
    let a = f32::from(alpha) / 255.0;
    (a.powf(0.7) * 255.0).round() as u8
}

fn combine(size: i32, color: HBITMAP) -> Option<HICON> {
    // 1 ビットのマスク(全部 0。透明さは、色の側の不透明度で決まる)。1 行は、2 バイトの倍数
    let zeros = vec![0u8; ((size + 15) / 16 * 2 * size) as usize];
    // SAFETY: `zeros` は、この大きさのビットマップに足りる
    let mask = unsafe { CreateBitmap(size, size, 1, 1, Some(zeros.as_ptr().cast())) };
    if mask.is_invalid() {
        return None;
    }
    let info = ICONINFO {
        fIcon: true.into(),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask,
        hbmColor: color,
    };
    // SAFETY: `info` の 2 つのビットマップは有効
    let icon = unsafe { CreateIconIndirect(&info) }.ok();
    // SAFETY: このモジュールが作ったビットマップ
    let _ = unsafe { DeleteObject(mask.into()) };
    icon
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx};

    #[test]
    fn the_size_follows_the_scale_of_the_taskbar() {
        // 100%・125%・150%・175%・200%
        let sizes: Vec<i32> = [96, 120, 144, 168, 192].into_iter().map(size_for).collect();
        assert_eq!(sizes, [16, 20, 24, 28, 32]);
    }

    #[test]
    fn the_ink_is_centered_with_its_bottom_on_a_pixel_edge() {
        // 32 × 32 に、左上へ寄った 8 × 8 の四角を描いた形
        let big = 32;
        let ink: Vec<u8> = (0..big * big)
            .map(|i| {
                if (1..9).contains(&(i % big)) && (3..11).contains(&(i / big)) {
                    255
                } else {
                    0
                }
            })
            .collect();
        let small = shrink(&ink, big);
        // 8 × 8 の中央の 2 × 2 が、ぼやけずに塗られる
        let expected: Vec<u8> = (0..64)
            .map(|i| {
                if (3..5).contains(&(i % 8)) && (3..5).contains(&(i / 8)) {
                    255
                } else {
                    0
                }
            })
            .collect();
        assert_eq!(small, expected);
    }

    #[test]
    fn the_glyph_fits_in_the_icon_at_every_scale() {
        for text in ["あ", "A"] {
            for size in [16, 20, 24, 28, 32] {
                let alpha = shrink(&paint(text, size).unwrap(), size as usize * SUPERSAMPLE);
                let n = size as usize;
                assert!(
                    alpha.iter().any(|a| *a > 128),
                    "{text} {size}: 字が薄すぎる"
                );
                // 左右の端の列まで字が届かない(切れていない)
                assert!((0..n).all(|y| alpha[y * n] < 64 && alpha[y * n + n - 1] < 64));
            }
        }
    }

    /// アイコンを、`back` の色の上に描いた画素(青・緑・赤・不透明度)。
    fn on(back: u8, text: &str, size: i32, ink: Ink) -> Vec<[u8; 4]> {
        let icon = draw(text, size, ink).unwrap();
        let (canvas, bits) = bitmap(size).unwrap();
        // SAFETY: `bits` は、`size` × `size` の 32 ビットの画素。ビットマップは、読み終わるまで生きている
        unsafe {
            let pixels =
                std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), (size * size) as usize);
            pixels.fill([back, back, back, 255]);
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, canvas.into());
            DrawIconEx(dc, 0, 0, icon, size, size, 0, None, DI_NORMAL).unwrap();
            let _ = GdiFlush();
            SelectObject(dc, old);
            let _ = DeleteDC(dc);
            let seen = pixels.to_vec();
            let _ = DeleteObject(canvas.into());
            DestroyIcon(icon).unwrap();
            seen
        }
    }

    #[test]
    fn the_glyph_is_drawn_in_the_given_color() {
        for text in ["あ", "A"] {
            for size in [16, 24, 32] {
                // 暗いタスクバーに白。背景より暗い画素(黒い縁)は、できない
                let dark = on(32, text, size, [255; 3]);
                assert!(dark.iter().any(|p| p[..3].iter().all(|v| *v > 200)));
                assert!(dark.iter().all(|p| p[..3].iter().all(|v| *v >= 31)));
                // 明るいタスクバーに黒
                let light = on(240, text, size, [0; 3]);
                assert!(light.iter().any(|p| p[..3].iter().all(|v| *v < 80)));
                // 色の並び(赤・緑・青)
                let yellow = on(0, text, size, [255, 255, 0]);
                assert!(yellow.iter().any(|p| p[0] == 0 && p[1] > 200 && p[2] > 200));
            }
        }
    }

    #[test]
    fn icons_can_be_created_for_both_modes() {
        for text in ["あ", "A"] {
            for size in [16, 20, 32] {
                let icon = draw(text, size, [255; 3]).expect("アイコンを作れる");
                // SAFETY: 上で作ったアイコン
                unsafe { DestroyIcon(icon) }.unwrap();
            }
        }
    }
}
