//! バイト列から数値を読む小さな関数(リトルエンディアン)。
//!
//! どれも範囲外なら `None` を返し、パニックしない。壊れたファイルを読んでも落ちないようにするため。

// `pub(crate)` は「このクレートの中からだけ使える」という公開範囲

pub(crate) fn u16_at(bytes: &[u8], offset: usize) -> Option<u16> {
    // `get(a..b)` は範囲外なら `None`。`try_into()` でスライスを固定長の配列 `[u8; 2]` にする
    let raw: [u8; 2] = bytes.get(offset..offset.checked_add(2)?)?.try_into().ok()?;
    Some(u16::from_le_bytes(raw))
}

pub(crate) fn i16_at(bytes: &[u8], offset: usize) -> Option<i16> {
    let raw: [u8; 2] = bytes.get(offset..offset.checked_add(2)?)?.try_into().ok()?;
    Some(i16::from_le_bytes(raw))
}

pub(crate) fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    let raw: [u8; 4] = bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_le_bytes(raw))
}

pub(crate) fn u64_at(bytes: &[u8], offset: usize) -> Option<u64> {
    let raw: [u8; 8] = bytes.get(offset..offset.checked_add(8)?)?.try_into().ok()?;
    Some(u64::from_le_bytes(raw))
}
