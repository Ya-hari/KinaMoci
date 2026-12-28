//! タスクバーの色に合わせた、アイコンの文字の色と、色が変わったことの知らせ。
//!
//! 言語バーの `TF_LBI_STYLE_TEXTCOLORICON`(Windows に塗り替えてもらう印)は、使えない。白黒 2 色のアイコンだけの印で、
//! 透明度を持つ 32 ビットのアイコンは、塗り替えられない。なので、色は自分で決める。
//!
//! 色を読むのは、アイコンを描くときだけ(打鍵では読まない)。テーマが変わったら、見えない窓が Windows の知らせを受けて、
//! 描き直しを頼む。この窓を作れなくても、入力は続ける(次にモードを変えたときに、色が合う)。

use std::cell::RefCell;
use std::mem::ManuallyDrop;
use std::rc::Rc;

use windows::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{COLOR_WINDOWTEXT, GetSysColor};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, RegisterClassExW,
    SPI_SETHIGHCONTRAST, SetTimer, UnregisterClassW, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE,
    WM_THEMECHANGED, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::candidate_glass::{high_contrast, personalize};
use crate::com::{guarded, module};

/// 文字の色(赤・緑・青)。
pub type Ink = [u8; 3];

const BLACK: Ink = [0, 0, 0];
const WHITE: Ink = [255, 255, 255];

/// 知らせが続けて来るので、最後の知らせから、これだけ待って 1 回だけ描き直す(ミリ秒)。
const SETTLE_MILLIS: u32 = 150;
const SETTLE_TIMER: usize = 1;

/// いまのタスクバーに合う、文字の色。
pub fn ink() -> Ink {
    let contrast = high_contrast().then(|| {
        // SAFETY: 番号を渡して、色を読むだけ
        unsafe { GetSysColor(COLOR_WINDOWTEXT) }
    });
    // タスクバーの明暗は「Windows モード」(`AppsUseLightTheme` は、アプリの明暗)
    choose(contrast, personalize(w!("SystemUsesLightTheme")))
}

/// `contrast` は、ハイコントラストのときの文字の色(`0x00BBGGRR`)。`light` は `SystemUsesLightTheme`(読めなければ、明るい)。
fn choose(contrast: Option<u32>, light: Option<u32>) -> Ink {
    match (contrast, light) {
        (Some(color), _) => [color as u8, (color >> 8) as u8, (color >> 16) as u8],
        (None, Some(0)) => WHITE,
        (None, _) => BLACK,
    }
}

type Changed = Rc<dyn Fn()>;

thread_local! {
    /// このスレッドの窓と、色が変わったときに呼ぶもの。`Watcher` を捨てずにスレッドが終わったときは、片付けない
    /// (スレッドやプロセスの終わりの途中で、COM のオブジェクトを手放すと危ないため)
    static WATCHERS: ManuallyDrop<RefCell<Vec<(isize, Changed)>>> =
        const { ManuallyDrop::new(RefCell::new(Vec::new())) };
}

/// 色が変わったことを受け取る、見えない窓。捨てると、窓も消える(作ったスレッドで捨てる)。
///
/// 知らせは、一番上の階層の窓にしか届かない(`HWND_MESSAGE` の窓には届かない)ので、表示しない普通の窓にする。
pub struct Watcher(HWND);

impl Watcher {
    pub fn new(changed: impl Fn() + 'static) -> Result<Watcher, &'static str> {
        register_class()?;
        let name = class_name();
        // SAFETY: 登録したクラスの、表示しない窓を作る。`name` は、呼び出しの間、有効
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(name.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance()),
                None,
            )
        };
        let Ok(hwnd) = hwnd else {
            unregister_class();
            return Err("could not create the theme watcher window");
        };
        let watcher = Watcher(hwnd);
        let stored = WATCHERS.try_with(|list| {
            list.try_borrow_mut()
                .map(|mut list| list.push((hwnd.0 as isize, Rc::new(changed))))
                .is_ok()
        });
        if stored != Ok(true) {
            return Err("could not remember the theme watcher");
        }
        Ok(watcher)
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let key = self.0.0 as isize;
        let removed = WATCHERS.try_with(|list| {
            let mut list = list.try_borrow_mut().ok()?;
            let at = list.iter().position(|(hwnd, _)| *hwnd == key)?;
            Some(list.swap_remove(at))
        });
        // 借りていない状態で捨てる(捨てる中で、呼び戻されることがある)
        drop(removed);
        // SAFETY: このスレッドが作った窓(タイマーも、一緒に消える)
        let _ = unsafe { DestroyWindow(self.0) };
        unregister_class();
    }
}

/// クラスの名前。DLL の読み込まれた場所を入れる(別の版の DLL が残したクラスを、使わないため)。
fn class_name() -> Vec<u16> {
    format!("KinaMociTheme-{:x}\0", module().0 as usize)
        .encode_utf16()
        .collect()
}

fn instance() -> HINSTANCE {
    HINSTANCE(module().0)
}

fn register_class() -> Result<(), &'static str> {
    let name = class_name();
    let class = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(window_proc),
        hInstance: instance(),
        lpszClassName: PCWSTR(name.as_ptr()),
        ..WNDCLASSEXW::default()
    };
    // SAFETY: `class` と、その指す名前は、呼び出しの間、有効。2 つめは、直前の失敗の理由を読むだけ
    let ok =
        unsafe { RegisterClassExW(&class) != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS };
    ok.then_some(())
        .ok_or("could not register the theme watcher class")
}

/// ほかのスレッドの窓が残っていれば、失敗する(そのスレッドが捨てるときに、消える)。
fn unregister_class() {
    let name = class_name();
    // SAFETY: 自分が登録したクラスの名前
    let _ = unsafe { UnregisterClassW(PCWSTR(name.as_ptr()), Some(instance())) };
}

/// 色が変わったことの知らせか。
fn is_color_change(message: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
    match message {
        WM_SYSCOLORCHANGE | WM_THEMECHANGED => true,
        WM_SETTINGCHANGE => {
            wparam.0 == SPI_SETHIGHCONTRAST.0 as usize || is_immersive_color_set(lparam)
        }
        _ => false,
    }
}

/// 明るい・暗いを変えたときの知らせに付く名前か。
fn is_immersive_color_set(lparam: LPARAM) -> bool {
    let text = lparam.0 as *const u16;
    // 番号など、アドレスではない小さい値は、読まない
    if (lparam.0 as usize) < 0x1_0000 {
        return false;
    }
    "ImmersiveColorSet\0"
        .encode_utf16()
        .enumerate()
        // SAFETY: `WM_SETTINGCHANGE` の `lParam` は、0 で終わる文字列。違う文字(0 も)で止まるので、終わりより先は読まない
        .all(|(i, expected)| unsafe { text.add(i).read_unaligned() } == expected)
}

fn handle(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if is_color_change(message, wparam, lparam) {
        // SAFETY: 自分の窓のタイマー。もう掛かっていれば、掛け直しになる
        unsafe { SetTimer(Some(hwnd), SETTLE_TIMER, SETTLE_MILLIS, None) };
    } else if message == WM_TIMER && wparam.0 == SETTLE_TIMER {
        // SAFETY: 自分の窓のタイマーを止める
        let _ = unsafe { KillTimer(Some(hwnd), SETTLE_TIMER) };
        let changed = WATCHERS.try_with(|list| {
            let list = list.try_borrow().ok()?;
            let found = list.iter().find(|(h, _)| *h == hwnd.0 as isize)?;
            Some(Rc::clone(&found.1))
        });
        // 借りていない状態で呼ぶ
        if let Ok(Some(changed)) = changed {
            changed();
        }
        return LRESULT(0);
    }
    // SAFETY: 既定の処理に渡す
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    guarded("the theme watcher", || {
        Ok(handle(hwnd, message, wparam, lparam))
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::time::{Duration, Instant};
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, IsWindow, MSG, PM_REMOVE, PeekMessageW, SendMessageW,
    };

    #[test]
    fn the_ink_is_white_only_on_a_dark_taskbar() {
        assert_eq!(choose(None, Some(0)), WHITE);
        assert_eq!(choose(None, Some(1)), BLACK);
        // 読めなければ、明るいとする
        assert_eq!(choose(None, None), BLACK);
    }

    #[test]
    fn high_contrast_uses_the_color_of_windows() {
        // 0x00BBGGRR
        assert_eq!(choose(Some(0x0033_2211), Some(0)), [0x11, 0x22, 0x33]);
        assert_eq!(choose(Some(0x0033_2211), Some(1)), [0x11, 0x22, 0x33]);
    }

    fn pump(for_ms: u64) {
        let end = Instant::now() + Duration::from_millis(for_ms);
        let mut msg = MSG::default();
        while Instant::now() < end {
            // SAFETY: このスレッドのメッセージを読んで、そのまま渡す
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_theme_change_asks_for_one_redraw() {
        let count = Rc::new(Cell::new(0));
        let seen = Rc::clone(&count);
        let watcher = Watcher::new(move || seen.set(seen.get() + 1)).unwrap();
        let hwnd = watcher.0;
        let send = |message, wparam, lparam| {
            // SAFETY: このスレッドの窓に、同じスレッドから送る
            unsafe { SendMessageW(hwnd, message, Some(WPARAM(wparam)), Some(LPARAM(lparam))) }
        };
        let name = |name: PCWSTR| name.as_ptr() as isize;

        // 関係のない設定の知らせでは、描き直さない
        send(WM_SETTINGCHANGE, 0, 0);
        send(WM_SETTINGCHANGE, 0, name(w!("Environment")));
        send(WM_SETTINGCHANGE, 0, name(w!("Immersive")));
        pump(300);
        assert_eq!(count.get(), 0);

        // 続けて来ても、1 回だけ
        send(WM_SETTINGCHANGE, 0, name(w!("ImmersiveColorSet")));
        send(WM_SETTINGCHANGE, 0, name(w!("ImmersiveColorSet")));
        send(WM_SYSCOLORCHANGE, 0, 0);
        pump(400);
        assert_eq!(count.get(), 1);

        send(WM_SETTINGCHANGE, SPI_SETHIGHCONTRAST.0 as usize, 0);
        pump(400);
        assert_eq!(count.get(), 2);

        // 待っている間に捨てても、呼ばれない
        send(WM_THEMECHANGED, 0, 0);
        drop(watcher);
        pump(300);
        assert_eq!(count.get(), 2);
        // SAFETY: 窓があるかを聞くだけ
        assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());
        assert_eq!(Rc::strong_count(&count), 1);
    }
}
