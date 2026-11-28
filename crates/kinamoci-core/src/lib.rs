//! KinaMoci の変換エンジン本体。
//!
//! - ローマ字 → ひらがな([`romaji`]、PR1)
//! - ラティスの構築とビタビ探索(PR4)
//! - N-best(PR5)
//! - 入力中の状態を持つ `Session` と差分更新(PR9)
//!
//! OS への組み込み(TSF・fcitx5・macOS)はこのクレートの外で行う。

// `pub mod romaji;` で、同じフォルダの romaji.rs をこのクレートのモジュールとして公開する
pub mod romaji;
