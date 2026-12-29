//! 入力欄の性質(TSF の `input scope`)を読んで、学習しない場所かを調べる。
//!
//! パスワードの欄と、ブラウザーのプライベートの窓では、確定したものを覚えない([learning.md](../../../docs/dev/learning.md))。
//! アプリが `input scope` を付けないときは、分からないので、学習する(設定で、学習を止められる)。

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::TextServices::{
    GUID_PROP_INPUTSCOPE, IS_NUMERIC_PASSWORD, IS_NUMERIC_PIN, IS_PASSWORD, IS_PRIVATE, ITfContext,
    ITfInputScope, InputScope,
};
use windows::core::{IUnknown, Result};

use crate::com::call;

/// この `input scope` の並びのどれかがあれば、学習しない場所。
pub(crate) fn blocks_learning(scopes: &[InputScope]) -> bool {
    scopes
        .iter()
        .any(|s| [IS_PASSWORD, IS_NUMERIC_PASSWORD, IS_NUMERIC_PIN, IS_PRIVATE].contains(s))
}

/// 編集セッション(読み取り)の中で、いまの入力欄が、学習しない場所かを調べる。
/// 性質が付いていなければ、`false`。
pub(crate) fn is_private_field(context: &ITfContext, ec: u32) -> Result<bool> {
    let property = call!(context.GetProperty(&GUID_PROP_INPUTSCOPE))?;
    let range = call!(context.GetStart(ec))?;
    let value = call!(property.GetValue(ec, &range))?;
    // 付いていなければ、中身のない値(空)が返る
    let Ok(unknown) = IUnknown::try_from(&value) else {
        return Ok(false);
    };
    let Ok(scope) = windows::core::Interface::cast::<ITfInputScope>(&unknown) else {
        return Ok(false);
    };
    let mut scopes: *mut InputScope = std::ptr::null_mut();
    let mut count = 0u32;
    // SAFETY: 書き込み先は、このスレッドの変数。成功すると、`scopes` に `count` 個の並び(`CoTaskMemAlloc` で確保)が入る
    call!(scope.GetInputScopes(&mut scopes, &mut count))?;
    if scopes.is_null() {
        return Ok(false);
    }
    // SAFETY: 上で受け取った、`count` 個の並び。コピーしてから、確保した側の決まりどおり、解放する
    let list = unsafe { std::slice::from_raw_parts(scopes, count as usize) }.to_vec();
    // SAFETY: `GetInputScopes` が `CoTaskMemAlloc` で確保したもの
    unsafe { CoTaskMemFree(Some(scopes.cast())) };
    Ok(blocks_learning(&list))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::TextServices::{IS_DEFAULT, IS_URL};

    #[test]
    fn password_pin_and_private_fields_block_learning() {
        assert!(blocks_learning(&[IS_PASSWORD]));
        assert!(blocks_learning(&[IS_NUMERIC_PASSWORD]));
        assert!(blocks_learning(&[IS_NUMERIC_PIN]));
        assert!(blocks_learning(&[IS_URL, IS_PRIVATE]));
    }

    #[test]
    fn ordinary_fields_do_not() {
        assert!(!blocks_learning(&[]));
        assert!(!blocks_learning(&[IS_DEFAULT, IS_URL]));
    }
}
