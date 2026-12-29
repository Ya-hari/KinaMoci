//! KinaMoci の変換エンジン本体。
//!
//! - ローマ字 → ひらがな([`romaji`]、PR1)
//! - ラティスの構築([`lattice`])とビタビ探索([`converter`]、PR4)
//! - N-best([`nbest`]、PR5)
//! - 不自然な候補を出にくくするペナルティ([`penalty`])
//! - 表記と読みがわかっている文を、KinaMoci の語の単位に区切り直す強制アラインメント([`align`]。コーパス用)
//! - 入力中の状態を持つ `Session` と差分更新
//!
//! OS への組み込み(TSF・fcitx5・macOS)はこのクレートの外で行う。
//!
//! ```no_run
//! use std::path::Path;
//! use kinamoci_core::Converter;
//! use kinamoci_dict::{Connection, Dictionary};
//!
//! let dict = Dictionary::open(Path::new("build/base-mozc.kmdic")).unwrap();
//! let conn = Connection::open(Path::new("build/mozc.kmcon")).unwrap();
//! let converter = Converter::new(vec![dict], conn).unwrap();
//! println!("{}", converter.convert("きょうはいいてんきですね").text());
//! for candidate in converter.nbest("きしゃ", 5) {
//!     println!("{} {}", candidate.text(), candidate.cost);
//! }
//! ```

// `pub mod romaji;` で、同じフォルダの romaji.rs をこのクレートのモジュールとして公開する
pub mod align;
mod alnum;
pub mod app_modes;
pub mod bunsetsu;
pub mod candidate_data;
pub mod converter;
mod emphatic;
pub mod imported;
pub mod lattice;
pub mod learning;
pub mod live;
pub mod lm_search;
pub mod more_candidates;
pub mod nbest;
pub mod penalty;
mod people;
pub mod predict;
pub mod ranked;
pub mod rerank;
pub mod review;
pub mod romaji;
pub mod romaji_word;
pub mod session;
pub mod typed_lang;
pub mod typo;
pub mod typo_event;
pub mod userdict;

// `#[cfg(test)]` を付けたものは、テストのときだけコンパイルされる
// テスト用の部品。ほかのクレートのテストでも使えるよう、機能 	estutil で公開できる
#[cfg(any(test, feature = "testutil"))]
pub mod testutil;

pub use converter::{Conversion, ConvertError, Converter, Segment};
