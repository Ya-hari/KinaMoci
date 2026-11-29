//! Windows の仮想キーコードを、[`Key`](crate::input::Key) に直す。

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, GetKeyboardLayout, GetKeyboardState, ToUnicodeEx,
};

use crate::input::Key;

/// 仮想キーコード(と、キーボードのスキャンコード)から、キーの種類を決める。
pub fn to_key(vk: u32, scancode: u32) -> Key {
    match vk {
        0x08 => Key::Backspace,
        0x0D => Key::Enter,
        0x20 => Key::Space,
        0x1B => Key::Escape,
        // Shift・Ctrl・Alt(と、左右)・CapsLock・NumLock・ScrollLock・Windows キー、
        // IME 用のキー(かな・半角/全角・変換・無変換など)、IME が処理中のキー、SendInput で送った文字
        0x10
        | 0x11
        | 0x12
        | 0x14
        | 0x90
        | 0x91
        | 0x5B
        | 0x5C
        | 0xA0..=0xA5
        | 0x15..=0x1A
        | 0x1C..=0x1F
        | 0xE5
        | 0xE7
        | 0xF0..=0xF5 => Key::Modifier,
        // 文字が出るキー(数字・英字・テンキー・記号)
        0x30..=0x39 | 0x41..=0x5A | 0x60..=0x6F | 0xBA..=0xC0 | 0xDB..=0xDF | 0xE2 => {
            translate_char(vk, scancode).map_or(Key::Other, Key::Char)
        }
        _ => Key::Other,
    }
}

/// いまのキーボードの状態(Shift・CapsLock)と配列で、このキーから出る1文字。出なければ `None`(デッドキーなど)。
fn translate_char(vk: u32, scancode: u32) -> Option<char> {
    let mut state = [0u8; 256];
    // SAFETY: `state` は 256 バイトの有効な書き込み先
    unsafe { GetKeyboardState(&mut state) }.ok()?;
    // SAFETY: 引数 0 は「呼び出したスレッド」の意味。ポインターは使わない
    let layout = unsafe { GetKeyboardLayout(0) };
    let mut buffer = [0u16; 8];
    // フラグの 0x4(ビット 2)は、キーボードの状態(デッドキーの待ち状態)を変えない指定
    // SAFETY: `state` と `buffer` は有効な領域。`ToUnicodeEx` は、バッファの長さまでしか書かない
    let n = unsafe { ToUnicodeEx(vk, scancode, &state, &mut buffer, 0x4, Some(layout)) };
    if n == 1 {
        char::from_u32(u32::from(buffer[0]))
    } else {
        None
    }
}

/// Ctrl か Alt が押されているか。
pub fn ctrl_or_alt_down() -> bool {
    let down = |vk: i32| {
        // SAFETY: 数値を渡して、キーの状態を読むだけ
        (unsafe { GetKeyState(vk) } as u16) & 0x8000 != 0
    };
    // VK_CONTROL = 0x11、VK_MENU(Alt)= 0x12
    down(0x11) || down(0x12)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_keys_are_recognized() {
        assert_eq!(to_key(0x08, 0), Key::Backspace);
        assert_eq!(to_key(0x0D, 0), Key::Enter);
        assert_eq!(to_key(0x20, 0), Key::Space);
        assert_eq!(to_key(0x1B, 0), Key::Escape);
    }

    #[test]
    fn modifier_and_ime_keys_are_left_alone() {
        for vk in [
            0x10, 0x11, 0x12, 0xA0, 0xA3, 0x14, 0x5B, 0x19, 0x1C, 0x1D, 0xE5,
        ] {
            assert_eq!(to_key(vk, 0), Key::Modifier, "vk = {vk:#x}");
        }
    }

    #[test]
    fn navigation_keys_are_other() {
        // 左・上・右・下の矢印、Delete、Tab、F1
        for vk in [0x25, 0x26, 0x27, 0x28, 0x2E, 0x09, 0x70] {
            assert_eq!(to_key(vk, 0), Key::Other, "vk = {vk:#x}");
        }
    }
}
