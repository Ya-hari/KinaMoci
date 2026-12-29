//! KinaMoci の更新の確かめ。設定画面のプログラム(`kinamoci-settings`)だけが使う。
//! IME 本体(DLL・サーバー)は、ネットにつながない。
//!
//! - [`check`]: GitHub のリリースの一覧を読み、知らせる版を選ぶ(読むだけで、送るものはない)
//! - [`download_and_verify`]: setup.exe をダウンロードし、ハッシュと来歴の証明で本物かを確かめる
//! - [`State`]: 1 日 1 回、同じ版は 1 回、「あとで」の記録
//! - [`parse_link`]: 通知のボタンから届く `kinamoci:` のリンク
//! - [`background::run`]: サインインのときの確かめの流れ(1 日 1 回・同じ版は 1 回)
//! - [`background::refresh`]: 設定画面の中での確かめ(1 日 1 回かどうかは、呼ぶ側が見る)
//! - [`Model`]: 使う人だけがダウンロードするモデル(音声入力など。複数のファイルで 1 組)
//! - [`pack`][]: 辞書パックの一覧と、パックのダウンロード
//!
//! 入れる(setup.exe を動かす)のは、画面で持ち主が押したときだけ。この crate は動かさない。
//! 計画は docs/dev/update.md。

pub mod background;
pub mod channel;
pub mod http;
pub mod link;
pub mod model;
pub mod pack;
pub mod release;
pub mod state;
pub mod verify;

use std::fmt;
use std::path::{Path, PathBuf};

pub use channel::Channel;
pub use link::{Link, parse_link};
pub use model::{Model, ModelError};
pub use release::{Candidate, RELEASES_PAGE};
pub use semver::Version;
pub use state::State;
pub use verify::VerifyError;

/// 一覧の JSON の上限
const MAX_LIST_BYTES: u64 = 4 * 1024 * 1024;
/// SHA256SUMS.txt・証明の束の上限
const MAX_SMALL_BYTES: u64 = 1024 * 1024;
/// setup.exe の上限(今は約 80 MB)
const MAX_SETUP_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug)]
pub enum UpdateError {
    Http(http::HttpError),
    /// 一覧や添付が読めない形
    Parse(String),
    Verify(VerifyError),
    Io(std::io::Error),
}

impl UpdateError {
    /// 画面で「手で入れてください」とリリースのページ([`RELEASES_PAGE`])を案内するか
    pub fn suggests_manual_install(&self) -> bool {
        matches!(self, Self::Verify(e) if e.suggests_manual_install())
    }
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http(e) => e.fmt(f),
            Self::Parse(e) => write!(f, "読めない形です: {e}"),
            Self::Verify(e) => e.fmt(f),
            Self::Io(e) => write!(f, "ファイルを書けません: {e}"),
        }
    }
}

impl std::error::Error for UpdateError {}

impl From<http::HttpError> for UpdateError {
    fn from(e: http::HttpError) -> Self {
        Self::Http(e)
    }
}

impl From<std::io::Error> for UpdateError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// 今の版。先行版のビルドでは、`scripts/release/set-version.sh` が Cargo の版を `1.1.0-rc.1` などに替える
pub fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo の版は semver")
}

/// リリースの一覧を読み、知らせる版を選ぶ。なければ `None`
pub fn check(current: &Version, channel: Channel) -> Result<Option<Candidate>, UpdateError> {
    let mut body = Vec::new();
    http::get(
        release::RELEASES_URL,
        "application/vnd.github+json",
        MAX_LIST_BYTES,
        &mut body,
    )?;
    let text = String::from_utf8(body).map_err(|e| UpdateError::Parse(e.to_string()))?;
    let list = release::parse_releases(&text).map_err(|e| UpdateError::Parse(e.to_string()))?;
    Ok(release::pick(&list, current, channel))
}

/// `dir\<版>\` に setup.exe をダウンロードし、確かめる。確かめが通ったときだけ、setup.exe の場所を返す。
/// 通らなければ、ダウンロードしたものを消す。
/// `on_progress` には、setup.exe の受け取ったバイト数が届く(`c.setup.size` になったら、そこから確かめる)
pub fn download_and_verify(
    c: &Candidate,
    dir: &Path,
    on_progress: &mut dyn FnMut(u64),
) -> Result<PathBuf, UpdateError> {
    let dir = dir.join(c.version.to_string());
    std::fs::create_dir_all(&dir)?;
    let result = download_into(c, &dir, on_progress);
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    result
}

/// `dir\<版>\` のうち、`current` 以下の版(もう要らない setup.exe)を消す。
/// 名前が版として読めないものと、フォルダでないもの(リンクも)には触らない。
/// 使用中で消せないものは残す(次に呼ばれたときに、また消す)
pub fn remove_installed(dir: &Path, current: &Version) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let installed = entry
            .file_name()
            .to_str()
            .and_then(|name| Version::parse(name).ok())
            .is_some_and(|v| v <= *current);
        if installed && entry.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// 書いたバイト数を知らせながら、`inner` に書く
struct Counted<'a, W> {
    inner: W,
    written: u64,
    on_progress: &'a mut dyn FnMut(u64),
}

impl<W: std::io::Write> std::io::Write for Counted<'_, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.written += n as u64;
        (self.on_progress)(self.written);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

fn download_into(
    c: &Candidate,
    dir: &Path,
    on_progress: &mut dyn FnMut(u64),
) -> Result<PathBuf, UpdateError> {
    let sums = fetch_text(&c.sums.browser_download_url)?;
    let bundle = fetch_text(&c.bundle.browser_download_url)?;

    if c.setup.size > MAX_SETUP_BYTES {
        return Err(http::HttpError::TooLarge.into());
    }
    let part = dir.join(format!("{}.part", c.setup.name));
    {
        let mut file = Counted {
            inner: std::io::BufWriter::new(std::fs::File::create(&part)?),
            written: 0,
            on_progress,
        };
        let n = http::get(
            &c.setup.browser_download_url,
            "application/octet-stream",
            c.setup.size,
            &mut file,
        )?;
        std::io::Write::flush(&mut file)?;
        if n != c.setup.size {
            return Err(UpdateError::Parse(format!(
                "大きさが合いません({n} / {})",
                c.setup.size
            )));
        }
    }
    verify::verify_download(&part, &c.setup.name, &sums, &bundle).map_err(UpdateError::Verify)?;
    let setup = dir.join(&c.setup.name);
    std::fs::rename(&part, &setup)?;
    Ok(setup)
}

fn fetch_text(url: &str) -> Result<String, UpdateError> {
    let mut body = Vec::new();
    http::get(url, "application/octet-stream", MAX_SMALL_BYTES, &mut body)?;
    String::from_utf8(body).map_err(|e| UpdateError::Parse(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 今の版を読める() {
        let v = current_version();
        assert!(v.major > 0 || v.minor > 0);
    }

    #[test]
    fn 入れた版までの_setup_だけを消す() {
        let root = std::env::temp_dir().join(format!("kinamoci-update-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // フォルダがなくても、何も起きない
        let current = Version::parse("0.6.0").unwrap();
        remove_installed(&root, &current);
        for name in [
            "0.5.2",
            "0.6.0-beta.1",
            "0.6.0",
            "0.6.1-alpha.1",
            "0.6.1",
            "メモ",
        ] {
            std::fs::create_dir_all(root.join(name)).unwrap();
            std::fs::write(root.join(name).join("setup.exe"), "x").unwrap();
        }
        std::fs::write(root.join("0.1.0"), "フォルダではない").unwrap();
        remove_installed(&root, &current);
        let mut left: Vec<_> = std::fs::read_dir(&root)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["0.1.0", "0.6.1", "0.6.1-alpha.1", "メモ"]);
        assert!(root.join("0.6.1").join("setup.exe").is_file());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn 書いた数を知らせる() {
        let mut seen = Vec::new();
        let mut out = Vec::new();
        {
            let mut w = Counted {
                inner: &mut out,
                written: 0,
                on_progress: &mut |n| seen.push(n),
            };
            std::io::Write::write_all(&mut w, b"abc").unwrap();
            std::io::Write::write_all(&mut w, b"de").unwrap();
        }
        assert_eq!(
            (out.as_slice(), seen.as_slice()),
            (&b"abcde"[..], &[3, 5][..])
        );
    }
}
