//! 辞書と言語モデルを、メモリに固定する。
//!
//! 辞書・連接表・言語モデルは mmap で開く。しばらく使わないと、Windows がそのページをメモリから追い出し、
//! 次の打鍵で読み直しになる(実機で 483 ms。DLL は 200 ms で時間切れになり、ひらがなだけの動きになる)。
//! `VirtualLock` で固定すると、追い出されない。管理者の権限は要らない。固定する量はファイルの大きさの合計
//! (配る辞書と言語モデルで約 250 MB)。

use std::sync::Arc;

use kinamoci_core::Converter;
use kinamoci_dict::Dictionary;

/// `converter` の mmap しているファイルを固定する。結果はログに書く。失敗しても、変換はそのまま使える。
pub fn keep(converter: &Converter) {
    keep_with(converter, &[]);
}

/// `converter` のファイルと、これから付ける辞書 `more` を固定する(固定できる量は合計で決まるので、いつも全部を渡す)。
pub fn keep_with(converter: &Converter, more: &[Arc<Dictionary>]) {
    let mut regions = converter.mapped_regions();
    regions.extend(more.iter().filter_map(|d| d.mapped_bytes()));
    if regions.is_empty() {
        return;
    }
    let started = std::time::Instant::now();
    match lock(&regions) {
        Ok(bytes) => crate::log!(
            "kept {} MB of dictionaries in memory in {:?}",
            bytes >> 20,
            started.elapsed()
        ),
        Err(message) => crate::log!("cannot keep dictionaries in memory: {message}"),
    }
}

/// 固定する量のほかに、ワーキングセットの最小に足しておく余裕(固定には、少しの余りが要る)。
#[cfg(windows)]
const MARGIN: usize = 64 << 20;

/// ワーキングセットの最大を、最小よりこれだけ大きくする。
#[cfg(windows)]
const HEADROOM: usize = 512 << 20;

/// `regions` を固定する。固定したバイト数を返す。
#[cfg(windows)]
fn lock(regions: &[&[u8]]) -> Result<usize, String> {
    use windows::Win32::System::Memory::VirtualLock;
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};

    let total: usize = regions.iter().map(|r| r.len()).sum();
    let min = total + MARGIN;
    // 固定できる量は、ワーキングセットの最小で決まるので、先に広げる
    // SAFETY: `GetCurrentProcess` は、このプロセスを指す疑似ハンドルを返すだけで、失敗しない。
    // `SetProcessWorkingSetSize` は、大きさの数値を受け取るだけ
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), min, min + HEADROOM) }
        .map_err(|e| format!("SetProcessWorkingSetSize({} MB): {e}", min >> 20))?;
    for region in regions {
        // SAFETY: `region` は、呼んでいる間、割り当てたままの読める範囲。`VirtualLock` は、中身を書き換えない。
        // 固定は、割り当てを解くとき(変換器を捨てるときか、プロセスの終了)に、自動で外れる
        unsafe { VirtualLock(region.as_ptr().cast(), region.len()) }
            .map_err(|e| format!("VirtualLock({} MB): {e}", region.len() >> 20))?;
    }
    Ok(total)
}

#[cfg(not(windows))]
fn lock(_regions: &[&[u8]]) -> Result<usize, String> {
    Err("Windows でだけ固定できます".to_string())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn locks_the_given_regions() {
        let data = vec![1u8; 3 << 20];
        assert_eq!(lock(&[&data[..], &data[..1000]]), Ok((3 << 20) + 1000));
    }

    #[test]
    fn nothing_to_lock_without_mapped_files() {
        let converter = kinamoci_core::testutil::mini();
        assert!(converter.mapped_regions().is_empty());
        keep(&converter);
    }
}
