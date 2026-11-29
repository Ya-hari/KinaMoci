//! KinaMoci の Windows 用の入力メソッド(TSF のテキストサービス)。
//!
//! `regsvr32` で登録する DLL を作る。アプリごとに読み込まれるので、できるだけ薄く保つ
//! (大きなデータは読まない。エンジンは、あとの PR で別のプロセスに置く)。
//!
//! - [`input`]: キー入力から、入力中の文字列の変化を決める(Windows に依存しない。どの OS でもテストできる)
//! - それ以外(COM のクラス・登録・下線・ログ)は、Windows でだけビルドする

pub mod input;

#[cfg(windows)]
mod com;
#[cfg(windows)]
mod display_attribute;
#[cfg(windows)]
mod fallback;
#[cfg(windows)]
mod guids;
#[cfg(windows)]
mod keys;
#[cfg(windows)]
mod log;
#[cfg(windows)]
mod registration;
#[cfg(windows)]
mod text_service;

// `regsvr32` やアプリが名前で探す、DLL の入り口。再公開しておくと、cdylib のエクスポートに確実に残る
#[cfg(windows)]
pub use com::{
    DllCanUnloadNow, DllGetClassObject, DllMain, DllRegisterServer, DllUnregisterServer,
};
