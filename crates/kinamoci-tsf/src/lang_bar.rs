//! タスクバーの入力モードの表示(言語バーの項目 `GUID_LBI_INPUTMODE`)。
//!
//! 左クリックで、ひらがなと英数を切り替える(半角/全角キーと同じ)。右クリックで、メニュー(`mode_menu.rs`)。
//! 入力モードはアプリごとなので、切り替わるのは、いま打っているアプリだけ。
//!
//! 出せなくても、入力は続ける(失敗は、ログに書くだけ)。

use std::cell::{Cell, RefCell};

use kinamoci_core::session::Mode;
use windows::Win32::Foundation::{E_INVALIDARG, E_NOTIMPL, E_POINTER, POINT, RECT};
use windows::Win32::UI::TextServices::{
    GUID_LBI_INPUTMODE, ITfLangBarItem_Impl, ITfLangBarItemButton, ITfLangBarItemButton_Impl,
    ITfLangBarItemMgr, ITfLangBarItemSink, ITfMenu, ITfSource, ITfSource_Impl, ITfThreadMgr,
    TF_LANGBARITEMINFO, TF_LBI_CLK_LEFT, TF_LBI_CLK_RIGHT, TF_LBI_ICON, TF_LBI_STYLE_BTN_BUTTON,
    TF_LBI_STYLE_SHOWNINTRAY, TF_LBI_TOOLTIP, TfLBIClick,
};
use windows::Win32::UI::WindowsAndMessaging::HICON;
use windows::core::{BOOL, BSTR, ComObject, GUID, IUnknown, Interface, Ref, Result, implement};

use crate::com::{KeepLoaded, call, guarded};
use crate::guids::CLSID_KINAMOCI;
use crate::log::log;
use crate::mode_icon;
use crate::mode_menu::{self, Command};
use crate::taskbar_theme::{self, Watcher};
use crate::text_service::TextService;

/// 通知先は 1 つだけなので、番号は決まった値でよい。
const SINK_COOKIE: u32 = 1;

/// 「通知先を登録できない」(`CONNECT_E_ADVISELIMIT` など。`olectl.h` の値)。
const CONNECT_E_NOCONNECTION: windows::core::HRESULT = windows::core::HRESULT(0x8004_0200_u32 as _);
const CONNECT_E_ADVISELIMIT: windows::core::HRESULT = windows::core::HRESULT(0x8004_0201_u32 as _);
const CONNECT_E_CANNOTCONNECT: windows::core::HRESULT =
    windows::core::HRESULT(0x8004_0202_u32 as _);

/// アイコンの文字。
fn label(mode: Mode) -> &'static str {
    match mode {
        Mode::Hiragana => "あ",
        Mode::Direct => "A",
    }
}

fn tooltip(mode: Mode) -> &'static str {
    match mode {
        Mode::Hiragana => "KinaMoci: ひらがな(クリックで英数)",
        Mode::Direct => "KinaMoci: 英数(クリックでひらがな)",
    }
}

#[implement(ITfLangBarItemButton, ITfSource)]
pub struct ModeButton {
    /// クリックを知らせる先。`remove` で手放す(テキストサービスと、互いに持ち合うので)
    service: RefCell<Option<ComObject<TextService>>>,
    /// 表示が変わったことを知らせる先(言語バー)
    sink: RefCell<Option<ITfLangBarItemSink>>,
    mode: Cell<Mode>,
    /// タスクバーの色が変わったことの知らせ。`remove` で手放す(この項目と、互いに持ち合うので)
    theme: RefCell<Option<Watcher>>,
    _keep: KeepLoaded,
}

/// 項目を作って、言語バーに足す。
pub fn add(
    thread_mgr: &ITfThreadMgr,
    service: ComObject<TextService>,
    mode: Mode,
) -> Result<ComObject<ModeButton>> {
    let manager: ITfLangBarItemMgr = thread_mgr.cast()?;
    let button = ComObject::new(ModeButton {
        service: RefCell::new(Some(service)),
        sink: RefCell::new(None),
        mode: Cell::new(mode),
        theme: RefCell::new(None),
        _keep: KeepLoaded::new(),
    });
    let item: ITfLangBarItemButton = button.to_interface();
    if let Err(e) = call!(manager.AddItem(&item)) {
        button.release();
        return Err(e);
    }
    let shown = button.clone();
    // 知らせを受け取れなくても、表示はする
    match Watcher::new(move || shown.redraw(TF_LBI_ICON)) {
        Ok(watcher) => {
            if let Ok(mut theme) = button.theme.try_borrow_mut() {
                *theme = Some(watcher);
            }
        }
        Err(e) => log!("{e}"),
    }
    Ok(button)
}

/// 言語バーから外して、テキストサービスを手放す。
pub fn remove(thread_mgr: &ITfThreadMgr, button: &ComObject<ModeButton>) {
    if let Ok(manager) = thread_mgr.cast::<ITfLangBarItemMgr>() {
        let item: ITfLangBarItemButton = button.to_interface();
        if let Err(e) = call!(manager.RemoveItem(&item)) {
            log!("could not remove the mode indicator: {e}");
        }
    }
    button.release();
}

impl ModeButton {
    fn release(&self) {
        // 借りたまま手放さない(解放の中で、呼び戻されることがある)
        let service = self
            .service
            .try_borrow_mut()
            .ok()
            .and_then(|mut s| s.take());
        drop(service);
        let sink = self.sink.try_borrow_mut().ok().and_then(|mut s| s.take());
        drop(sink);
        let theme = self.theme.try_borrow_mut().ok().and_then(|mut t| t.take());
        drop(theme);
    }

    /// 入力モードが変わっていたら、表示を描き直してもらう。
    pub fn set_mode(&self, mode: Mode) {
        if self.mode.replace(mode) == mode {
            return;
        }
        self.redraw(TF_LBI_ICON | TF_LBI_TOOLTIP);
    }

    /// 言語バーに、`what`(`TF_LBI_*`)を読み直してもらう。
    fn redraw(&self, what: u32) {
        let sink = self.sink.try_borrow().ok().and_then(|s| s.clone());
        if let Some(sink) = sink
            && let Err(e) = call!(sink.OnUpdate(what))
        {
            log!("could not update the mode indicator: {e}");
        }
    }

    fn service(&self) -> Option<ComObject<TextService>> {
        self.service.try_borrow().ok().and_then(|s| s.clone())
    }
}

impl ITfLangBarItem_Impl for ModeButton_Impl {
    fn GetInfo(&self, pinfo: *mut TF_LANGBARITEMINFO) -> Result<()> {
        guarded("GetInfo", || {
            if pinfo.is_null() {
                return Err(E_POINTER.into());
            }
            let mut info = TF_LANGBARITEMINFO {
                clsidService: CLSID_KINAMOCI,
                guidItem: GUID_LBI_INPUTMODE,
                // `TF_LBI_STYLE_TEXTCOLORICON` は付けない(白黒 2 色のアイコンだけの印。`taskbar_theme.rs`)
                dwStyle: TF_LBI_STYLE_BTN_BUTTON | TF_LBI_STYLE_SHOWNINTRAY,
                ..TF_LANGBARITEMINFO::default()
            };
            // 最後の 0 を残す
            let room = info.szDescription.len() - 1;
            for (to, from) in info.szDescription[..room]
                .iter_mut()
                .zip("KinaMoci の入力モード".encode_utf16())
            {
                *to = from;
            }
            // SAFETY: 言語バーが渡す書き込み先。null でない(上で確かめた)。
            // 中身は未初期化かもしれないので、参照を作らずに書く
            unsafe { pinfo.write(info) };
            Ok(())
        })
    }

    fn GetStatus(&self) -> Result<u32> {
        Ok(0)
    }

    fn Show(&self, _fshow: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetTooltipString(&self) -> Result<BSTR> {
        guarded("GetTooltipString", || {
            Ok(BSTR::from(tooltip(self.mode.get())))
        })
    }
}

impl ITfLangBarItemButton_Impl for ModeButton_Impl {
    fn OnClick(&self, click: TfLBIClick, pt: &POINT, _prcarea: *const RECT) -> Result<()> {
        guarded("OnClick", || {
            let Some(service) = self.service() else {
                return Ok(());
            };
            let at = *pt;
            if click == TF_LBI_CLK_LEFT {
                service.toggle_mode();
            } else if click == TF_LBI_CLK_RIGHT {
                match mode_menu::show(at, self.mode.get(), service.voice_state()) {
                    Some(Command::Hiragana) => service.choose_mode(Mode::Hiragana),
                    Some(Command::Direct) => service.choose_mode(Mode::Direct),
                    Some(Command::Voice) => service.toggle_voice(),
                    Some(command) => mode_menu::open(command),
                    None => {}
                }
            }
            Ok(())
        })
    }

    // `TF_LBI_STYLE_BTN_BUTTON` では、使われない(右クリックのメニューは、`OnClick` で出す)
    fn InitMenu(&self, _pmenu: Ref<ITfMenu>) -> Result<()> {
        Ok(())
    }

    fn OnMenuSelect(&self, _wid: u32) -> Result<()> {
        Ok(())
    }

    fn GetIcon(&self) -> Result<HICON> {
        guarded("GetIcon", || {
            mode_icon::create(label(self.mode.get()), taskbar_theme::ink())
                .ok_or_else(windows::core::Error::from_thread)
        })
    }

    fn GetText(&self) -> Result<BSTR> {
        guarded("GetText", || Ok(BSTR::from(label(self.mode.get()))))
    }
}

impl ITfSource_Impl for ModeButton_Impl {
    fn AdviseSink(&self, riid: *const GUID, punk: Ref<IUnknown>) -> Result<u32> {
        guarded("AdviseSink", || {
            // SAFETY: 言語バーが渡す GUID のポインタ。null なら `None`
            let iid = unsafe { riid.as_ref() }.ok_or(E_INVALIDARG)?;
            if *iid != ITfLangBarItemSink::IID {
                return Err(CONNECT_E_CANNOTCONNECT.into());
            }
            let sink: ITfLangBarItemSink = punk.ok()?.cast()?;
            let mut slot = self
                .sink
                .try_borrow_mut()
                .map_err(|_| windows::core::Error::from(CONNECT_E_CANNOTCONNECT))?;
            if slot.is_some() {
                return Err(CONNECT_E_ADVISELIMIT.into());
            }
            *slot = Some(sink);
            Ok(SINK_COOKIE)
        })
    }

    fn UnadviseSink(&self, dwcookie: u32) -> Result<()> {
        guarded("UnadviseSink", || {
            // 番号が違うときは、通知先に触らない
            if dwcookie != SINK_COOKIE {
                return Err(CONNECT_E_NOCONNECTION.into());
            }
            let sink = self.sink.try_borrow_mut().ok().and_then(|mut s| s.take());
            if sink.is_none() {
                return Err(CONNECT_E_NOCONNECTION.into());
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::TextServices::ITfLangBarItemSink_Impl;

    /// 言語バーなしで、項目の COM の口を確かめる(登録も、サーバーも要らない)。
    #[test]
    fn the_item_describes_itself_as_the_input_mode_button() {
        let button = ComObject::new(ModeButton {
            service: RefCell::new(None),
            sink: RefCell::new(None),
            mode: Cell::new(Mode::Hiragana),
            theme: RefCell::new(None),
            _keep: KeepLoaded::new(),
        });
        let item: ITfLangBarItemButton = button.to_interface();
        let mut info = TF_LANGBARITEMINFO::default();
        call!(item.GetInfo(&mut info)).unwrap();
        assert_eq!(info.guidItem, GUID_LBI_INPUTMODE);
        assert_eq!(info.clsidService, CLSID_KINAMOCI);
        assert_eq!(call!(item.GetText()).unwrap(), "あ");
        button.set_mode(Mode::Direct);
        assert_eq!(call!(item.GetText()).unwrap(), "A");
        // 言語バーは、`ITfSource` で通知先を登録する
        assert!(item.cast::<ITfSource>().is_ok());
    }

    #[implement(ITfLangBarItemSink)]
    struct Sink;

    impl ITfLangBarItemSink_Impl for Sink_Impl {
        fn OnUpdate(&self, _dwflags: u32) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_wrong_cookie_does_not_remove_the_sink() {
        let button = ComObject::new(ModeButton {
            service: RefCell::new(None),
            sink: RefCell::new(None),
            mode: Cell::new(Mode::Hiragana),
            theme: RefCell::new(None),
            _keep: KeepLoaded::new(),
        });
        let source: ITfSource = button.to_interface();
        let sink: ITfLangBarItemSink = Sink.into();
        let cookie = call!(source.AdviseSink(&ITfLangBarItemSink::IID, &sink)).unwrap();
        assert!(call!(source.UnadviseSink(cookie + 1)).is_err());
        call!(source.UnadviseSink(cookie)).unwrap();
        assert!(call!(source.UnadviseSink(cookie)).is_err());
    }
}
