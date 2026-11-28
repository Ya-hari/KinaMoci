//! このクレートのエラー型。

use std::fmt;
use std::io;

/// 辞書の読み書きのエラー。
// enum の各バリアントに中身を持たせられる。`Io` は `io::Error` を、`Format` は説明の文字列を持つ
#[derive(Debug)]
pub enum DictError {
    /// ファイルの読み書きに失敗した
    Io(io::Error),
    /// ファイルの中身が形式に合わない、または書き込めない内容だった
    Format(String),
}

impl DictError {
    // `impl Into<String>` は「String に変換できるものなら何でも」という意味。
    // `&str` でも `String` でも渡せる
    pub(crate) fn format(message: impl Into<String>) -> DictError {
        DictError::Format(message.into())
    }
}

impl fmt::Display for DictError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // `match self` で、どのバリアントかによって表示を変える。中身は変数に取り出せる
        match self {
            DictError::Io(err) => write!(f, "ファイルの読み書きに失敗しました: {err}"),
            DictError::Format(message) => write!(f, "辞書の形式が正しくありません: {message}"),
        }
    }
}

impl std::error::Error for DictError {
    // 元になったエラーがあれば返す(エラーの原因をたどれるようにする)
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            DictError::Io(err) => Some(err),
            DictError::Format(_) => None,
        }
    }
}

// `From` を実装すると、`?` で `io::Error` が自動で `DictError` に変換される
impl From<io::Error> for DictError {
    fn from(err: io::Error) -> DictError {
        DictError::Io(err)
    }
}
