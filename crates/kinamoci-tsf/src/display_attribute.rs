//! 入力中の文字列の見た目(下線)。
//!
//! アプリは、テキストサービスのクラス ID から `ITfDisplayAttributeProvider` を求め、
//! 文字列に付いた「見た目の ID」から、下線の種類や色を知る。
//! ここでは、「入力中(点線)」と「変換後(太い実線)」の2つを提供する。いまは「入力中」だけを使う。

use std::cell::Cell;

use windows::Win32::Foundation::{E_INVALIDARG, E_POINTER, S_FALSE};
use windows::Win32::UI::TextServices::{
    IEnumTfDisplayAttributeInfo, IEnumTfDisplayAttributeInfo_Impl, ITfDisplayAttributeInfo,
    ITfDisplayAttributeInfo_Impl, TF_ATTR_CONVERTED, TF_ATTR_INPUT, TF_DISPLAYATTRIBUTE, TF_LS_DOT,
    TF_LS_SOLID,
};
use windows::core::{BSTR, GUID, Result, implement};

use crate::guids::{GUID_DISPLAY_ATTRIBUTE_CONVERTED, GUID_DISPLAY_ATTRIBUTE_INPUT};

/// 提供する見た目の一覧(ID、説明、見た目)。
fn attributes() -> [(GUID, &'static str, TF_DISPLAYATTRIBUTE); 2] {
    [
        (
            GUID_DISPLAY_ATTRIBUTE_INPUT,
            "KinaMoci 入力中",
            TF_DISPLAYATTRIBUTE {
                lsStyle: TF_LS_DOT,
                bAttr: TF_ATTR_INPUT,
                ..TF_DISPLAYATTRIBUTE::default()
            },
        ),
        (
            GUID_DISPLAY_ATTRIBUTE_CONVERTED,
            "KinaMoci 変換後",
            TF_DISPLAYATTRIBUTE {
                lsStyle: TF_LS_SOLID,
                fBoldLine: true.into(),
                bAttr: TF_ATTR_CONVERTED,
                ..TF_DISPLAYATTRIBUTE::default()
            },
        ),
    ]
}

/// 見た目の1つ。
#[implement(ITfDisplayAttributeInfo)]
struct DisplayAttributeInfo {
    guid: GUID,
    description: &'static str,
    attribute: Cell<TF_DISPLAYATTRIBUTE>,
}

impl ITfDisplayAttributeInfo_Impl for DisplayAttributeInfo_Impl {
    fn GetGUID(&self) -> Result<GUID> {
        Ok(self.guid)
    }

    fn GetDescription(&self) -> Result<BSTR> {
        Ok(BSTR::from(self.description))
    }

    fn GetAttributeInfo(&self, pda: *mut TF_DISPLAYATTRIBUTE) -> Result<()> {
        if pda.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: `pda` は null でない(上で確かめた)。呼び出し側が、有効な領域を渡す約束になっている
        unsafe { pda.write(self.attribute.get()) };
        Ok(())
    }

    fn SetAttributeInfo(&self, pda: *const TF_DISPLAYATTRIBUTE) -> Result<()> {
        if pda.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: `pda` は null でない(上で確かめた)。呼び出し側が、有効な領域を渡す約束になっている
        self.attribute.set(unsafe { pda.read() });
        Ok(())
    }

    fn Reset(&self) -> Result<()> {
        Ok(())
    }
}

fn info_at(index: usize) -> Option<ITfDisplayAttributeInfo> {
    attributes()
        .get(index)
        .map(|(guid, description, attribute)| {
            DisplayAttributeInfo {
                guid: *guid,
                description,
                attribute: Cell::new(*attribute),
            }
            .into()
        })
}

/// ID から、見た目を探す。
pub fn find(guid: *const GUID) -> Result<ITfDisplayAttributeInfo> {
    if guid.is_null() {
        return Err(E_POINTER.into());
    }
    // SAFETY: `guid` は null でない(上で確かめた)。呼び出し側が、有効な領域を渡す約束になっている
    let wanted = unsafe { guid.read() };
    attributes()
        .iter()
        .position(|(g, _, _)| *g == wanted)
        .and_then(info_at)
        .ok_or_else(|| E_INVALIDARG.into())
}

/// 見た目の一覧を順に返す列挙子。
#[implement(IEnumTfDisplayAttributeInfo)]
struct EnumDisplayAttributeInfo {
    index: Cell<usize>,
}

/// 新しい列挙子。
pub fn new_enum() -> IEnumTfDisplayAttributeInfo {
    EnumDisplayAttributeInfo {
        index: Cell::new(0),
    }
    .into()
}

impl IEnumTfDisplayAttributeInfo_Impl for EnumDisplayAttributeInfo_Impl {
    fn Clone(&self) -> Result<IEnumTfDisplayAttributeInfo> {
        Ok(EnumDisplayAttributeInfo {
            index: Cell::new(self.index.get()),
        }
        .into())
    }

    fn Next(
        &self,
        ulcount: u32,
        rginfo: *mut Option<ITfDisplayAttributeInfo>,
        pcfetched: *mut u32,
    ) -> Result<()> {
        if rginfo.is_null() {
            return Err(E_POINTER.into());
        }
        let mut fetched = 0u32;
        while fetched < ulcount {
            let Some(info) = info_at(self.index.get()) else {
                break;
            };
            // SAFETY: `rginfo` は、`ulcount` 個分の領域を指す(COM の約束)。`fetched < ulcount` なので範囲の中。
            // 中身は未初期化かもしれないので、古い値を drop しない `write` で書く
            unsafe { rginfo.add(fetched as usize).write(Some(info)) };
            self.index.set(self.index.get() + 1);
            fetched += 1;
        }
        if !pcfetched.is_null() {
            // SAFETY: `pcfetched` は null でない(上で確かめた)
            unsafe { pcfetched.write(fetched) };
        }
        // 要求した数に足りなかったときは、S_FALSE(失敗ではない)を返す約束
        if fetched == ulcount {
            Ok(())
        } else {
            Err(S_FALSE.into())
        }
    }

    fn Reset(&self) -> Result<()> {
        self.index.set(0);
        Ok(())
    }

    fn Skip(&self, ulcount: u32) -> Result<()> {
        self.index.set(self.index.get() + ulcount as usize);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_attributes_by_guid() {
        let info = find(&GUID_DISPLAY_ATTRIBUTE_INPUT).unwrap();
        // SAFETY: 有効なインターフェースに対する呼び出し
        let guid = unsafe { info.GetGUID() }.unwrap();
        assert_eq!(guid, GUID_DISPLAY_ATTRIBUTE_INPUT);
        assert!(find(&GUID::from_u128(7)).is_err());
        assert!(find(std::ptr::null()).is_err());
    }

    #[test]
    fn enumerator_returns_both_attributes_then_stops() {
        let list = new_enum();
        let mut items: [Option<ITfDisplayAttributeInfo>; 3] = [None, None, None];
        let mut fetched = 0u32;
        // SAFETY: `items` は 3 個分の領域。`fetched` は有効な書き込み先
        // 3 個求めて 2 個しかないので、COM としては S_FALSE を返す(windows クレートの呼び出し側では、成功として見える)
        unsafe { list.Next(&mut items, &mut fetched) }.unwrap();
        assert_eq!(fetched, 2);
        assert!(items[0].is_some() && items[1].is_some() && items[2].is_none());
    }
}
