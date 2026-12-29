//! KinaMoci の辞書形式。
//!
//! - [`kana`] … 読みのかなを1バイトの符号にする
//! - [`trie`] … ダブル配列トライ(1文字ずつ進める操作つき)
//! - [`container`] … すべてのファイルに共通する入れ物(`KINAMOCI` ヘッダー + セクション)
//! - [`Dictionary`] / [`DictionaryBuilder`] … 辞書(`.kmdic`)の読み込みと書き込み
//! - [`Connection`] / [`ConnectionBuilder`] … 連接表(`.kmcon`)の読み込みと書き込み
//! - [`ngram`] … 語のつながりの統計(単語の 3-gram 言語モデル、`.kmlm`)
//!
//! エンジン(`kinamoci-core`)と辞書ツール(`kinamoci-dictool`)の両方から使うので、依存は最小限にする。
//! 形式の説明は `docs/dev/format.md` にある。

mod bytes;
mod connection;
pub mod container;
mod dictionary;
mod error;
pub mod kana;
pub mod ngram;
mod storage;
pub mod trie;

// `pub use` で、よく使う型をクレートの直下から使えるようにする(`kinamoci_dict::Dictionary` と書ける)
pub use connection::{CONN_VERSION, Connection, ConnectionBuilder, INVALID_COST, pos_system_id};
pub use dictionary::{DICT_VERSION, Dictionary, DictionaryBuilder, Entry, EntryRef};
pub use error::DictError;
