//! KinaMoci の Windows 用の入力メソッド(TSF のテキストサービス)。
//!
//! `regsvr32` で登録する DLL を作る。アプリごとに読み込まれるので、できるだけ薄く保つ
//! (大きなデータは読まない。エンジンは、あとの PR で別のプロセスに置く)。
//!
//! - [`backend`]: キーの処理の担当。サーバーにつながっていればサーバーに任せ、つながらなければ、DLL の中の簡単な動きにする(Windows に依存しない。どの OS でもテストできる)
//! - それ以外(COM のクラス・登録・下線・ログ)は、Windows でだけビルドする

pub mod backend;
pub mod candidate_layout;
// 窓(Windows だけ)が使う、画素の計算。どの OS でもテストできるように、ここでもビルドする(Windows 以外では、使われない)
#[cfg_attr(not(windows), allow(dead_code))]
mod candidate_look;
#[cfg_attr(not(windows), allow(dead_code))]
mod candidate_motion;
#[cfg_attr(not(windows), allow(dead_code))]
mod candidate_paint;
pub mod stop;

#[cfg(windows)]
mod candidate_glass;
#[cfg(windows)]
mod candidate_window;
#[cfg(windows)]
mod com;
#[cfg(windows)]
mod context_state;
#[cfg(windows)]
mod display_attribute;
#[cfg(windows)]
mod fallback;
#[cfg(windows)]
mod guids;
#[cfg(windows)]
mod input_mode;
#[cfg(windows)]
mod input_scope;
#[cfg(windows)]
mod keys;
#[cfg(windows)]
mod lang_bar;
#[cfg(windows)]
mod launcher;
#[cfg(windows)]
mod log;
#[cfg(windows)]
mod mode_icon;
#[cfg(windows)]
mod mode_menu;
#[cfg(windows)]
mod mode_query;
#[cfg(windows)]
mod pipe_connector;
#[cfg(windows)]
mod preserved_keys;
#[cfg(windows)]
mod registration;
#[cfg(windows)]
mod review_overlay;
#[cfg(windows)]
mod review_timer;
#[cfg(windows)]
mod taskbar_theme;
#[cfg(windows)]
mod text_service;

// `regsvr32` やアプリが名前で探す、DLL の入り口。再公開しておくと、cdylib のエクスポートに確実に残る
#[cfg(windows)]
pub use com::{
    DllCanUnloadNow, DllGetClassObject, DllMain, DllRegisterServer, DllUnregisterServer,
};
