//! 候補ウィンドウの背景を、透かしてよいか。
//!
//! 候補の窓は、画素ごとの透明度を持つ(`UpdateLayeredWindow`)ので、背景の画素を薄くするだけで、後ろが透ける。ぼかしは付けない。
//! 透かし方と、文字を読みやすくする工夫は `candidate_paint.rs`(`Glass`)。

use std::ffi::c_void;

use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{PCWSTR, w};

/// Windows の「個人用設定 → 色」の値。読めなければ `None`。
pub(crate) fn personalize(name: PCWSTR) -> Option<u32> {
    let mut value: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `value` は、`size` バイトの有効な書き込み先。`name` は、呼ぶ側が渡す 0 で終わる文字列
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast::<c_void>()),
            Some(&mut size),
        )
    };
    result.is_ok().then_some(value)
}

/// Windows の「透明効果」が入っているか。読めなければ、入っていないとする。
fn transparency_enabled() -> bool {
    personalize(w!("EnableTransparency")).is_some_and(|value| value != 0)
}

/// ハイコントラストか。
pub(crate) fn high_contrast() -> bool {
    let mut info = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..HIGHCONTRASTW::default()
    };
    // SAFETY: `info` は、大きさを入れた有効な書き込み先
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            info.cbSize,
            Some((&raw mut info).cast::<c_void>()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    read.is_ok() && info.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// いま、背景を透かしてよいか。窓を出すたびに聞く(Windows の設定を変えたら、次の窓から効く)。
pub fn available() -> bool {
    transparency_enabled() && !high_contrast()
}
