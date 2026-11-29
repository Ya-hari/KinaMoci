//! ファイルのバイト列の持ち方(mmap かメモリ上か)と、安全な書き込み。
//!
//! このクレートの unsafe は、[`Storage::map`] の1か所だけ。

use std::fs::File;
use std::path::Path;

use crate::error::DictError;

/// 読み込んだファイルのバイト列。
pub(crate) enum Storage {
    /// ファイルをメモリに割り当てたもの(mmap)
    Mapped(memmap2::Mmap),
    /// メモリ上のバイト列(テスト用など)
    Owned(Vec<u8>),
}

impl Storage {
    /// ファイルを mmap で開く。
    ///
    /// 前提: 開いている間、ほかのプロセスがこのファイルの中身を書き換えたり切り詰めたりしないこと。
    /// KinaMoci の辞書ツールは [`write_atomically`] で書くので、この前提を守る。
    pub(crate) fn map(path: &Path) -> Result<Storage, DictError> {
        let file = File::open(path)?;
        // SAFETY: `Mmap::map` が unsafe なのは、割り当てたあとにファイルの中身が別のプロセスに
        // 書き換えられたり切り詰められたりすると、Rust の「借りている間は中身が変わらない」という
        // 約束が破れ、最悪の場合はプロセスが落ちる(SIGBUS など)ためである。
        // ここでは次の理由から、その状況は起きないものとして扱う。
        // - ファイルは読み取り専用で開いている。このプロセス自身は書き換えない
        // - 辞書・連接表は KinaMoci が配布・生成する読み取り専用のデータで、使用中に書き換える運用はしない
        // - KinaMoci の辞書ツールは、使用中のファイルに上書きせず、別名で書いてから名前を変える
        //   (Linux では古い中身が割り当てたまま残り、Windows では割り当て中のファイルは置き換えられない)
        // また、中身はすべて範囲を確かめながら読むので、ファイルが壊れていてもパニックや未定義動作にはならない。
        let map = unsafe { memmap2::Mmap::map(&file)? };
        Ok(Storage::Mapped(map))
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        match self {
            // `Mmap` は `&[u8]` として扱える(`Deref` を実装している)
            Storage::Mapped(map) => map,
            Storage::Owned(bytes) => bytes,
        }
    }
}

/// ファイルを書く。いったん `<path>.tmp` に書いてから名前を変えるので、
/// 途中で失敗しても元のファイルは壊れず、使用中のファイルの中身が書き換わることもない。
pub(crate) fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), DictError> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}
