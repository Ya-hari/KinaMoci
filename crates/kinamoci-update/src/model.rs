//! 使う人だけがダウンロードするモデル(音声入力の `voice-v1` など)。複数のファイルを、1 組として扱う。
//!
//! 一覧(`models/<タグ>.json`)に、ファイルの名前・大きさ・ハッシュ・取得元を書き、プログラムに埋め込む。
//! 同じ一覧から、`.github/workflows/model.yml` が、同じ名前のタグのリリースを作る。
//!
//! 1. 来歴の証明の束(`<タグ>.sigstore.json`)を読み、一覧のハッシュの全部について、確かめる(大きいファイルを取る前に)
//! 2. `<置き場所>.part` にダウンロードし、1 つずつハッシュを確かめる。途中で切れても、次はその続きから
//! 3. 全部そろったら、フォルダごと `<置き場所>` に名前を変える。**そろっていない組は、`<置き場所>` に現れない**
//!
//! 使う側(サーバー)には、置いたあとで設定の読み直し(`ReloadSettings`)を送れば、起動し直さずに使い始められる。
//! 入れ替えと削除の前には、設定をオフにして、ファイルを放してもらう(開いている間は [`ModelError::InUse`])。

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;

use crate::http::{self, HttpError};
use crate::release::DOWNLOAD_PREFIX;
use crate::verify::{self, VerifyError};
use crate::{Counted, MAX_SMALL_BYTES};

/// どの版のモデルかを書いておくファイル(中身はタグ)
const MARKER: &str = "kinamoci-model.txt";
/// 同時に 2 つの画面から、同じ場所にダウンロードしないための印
const LOCK: &str = "download.lock";

/// 1 組のモデル
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Model {
    /// リリースのタグ(`voice-v1` など)
    pub tag: String,
    pub files: Vec<ModelFile>,
}

/// モデルのファイル 1 つ
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct ModelFile {
    /// リリースの添付の名前で、置くときの名前
    pub name: String,
    pub size: u64,
    /// SHA-256(小文字の 16 進)
    pub sha256: String,
}

#[derive(Debug)]
pub enum ModelError {
    Http(HttpError),
    Verify(VerifyError),
    Io(io::Error),
    /// ディスクの空きが足りない
    DiskFull,
    /// 今あるモデルを、ほかのプログラムが使っている
    InUse,
    /// ほかの画面が、ダウンロードしている
    Busy,
    Cancelled,
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http(e) => e.fmt(f),
            Self::Verify(e) => e.fmt(f),
            Self::Io(e) => write!(f, "ファイルを書けません: {e}"),
            Self::DiskFull => f.write_str("ディスクの空きが足りません"),
            Self::InUse => f.write_str("モデルを使っている最中です"),
            Self::Busy => f.write_str("ほかの画面が、ダウンロードしています"),
            Self::Cancelled => f.write_str("やめました"),
        }
    }
}

impl std::error::Error for ModelError {}

impl From<io::Error> for ModelError {
    fn from(e: io::Error) -> Self {
        if e.kind() == io::ErrorKind::StorageFull {
            Self::DiskFull
        } else {
            Self::Io(e)
        }
    }
}

impl From<HttpError> for ModelError {
    fn from(e: HttpError) -> Self {
        match e {
            HttpError::Io(e) => e.into(),
            e => Self::Http(e),
        }
    }
}

/// `url` の `from` バイト目から先を、多くても `max` バイト、`out` に書く
pub(crate) type Fetch<'a> = &'a dyn Fn(&str, u64, u64, &mut dyn Write) -> Result<u64, HttpError>;
/// ハッシュと証明の束から、来歴を確かめる
pub(crate) type Prove<'a> = &'a dyn Fn(&str, &str) -> Result<(), VerifyError>;

impl Model {
    /// 音声入力のモデル(Haas-ja-v1.5 公式版、int8)
    pub fn voice() -> Self {
        Self::parse(include_str!("../models/voice-v1.json"))
    }

    /// zenz の補正のモデル(zenz-v3.2-xsmall)
    pub fn zenz() -> Self {
        Self::parse(include_str!("../models/zenz-v1.json"))
    }

    fn parse(json: &str) -> Self {
        serde_json::from_str(json).expect("埋め込んだ一覧は読める")
    }

    /// 全部の大きさ(バイト)
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    /// この版が、`dir` にそろっているか(大きさまで見る。ハッシュは、置く前に確かめてある)
    pub fn installed(&self, dir: &Path) -> bool {
        fs::read_to_string(dir.join(MARKER)).is_ok_and(|tag| tag.trim() == self.tag)
            && self.files.iter().all(|f| len(&dir.join(&f.name)) == f.size)
    }

    /// 途中まで取ってあるバイト数(続きから始められる)
    pub fn partial(&self, dir: &Path) -> u64 {
        let part = beside(dir, ".part");
        self.files
            .iter()
            .map(|f| len(&part.join(&f.name)).min(f.size))
            .sum()
    }

    /// ダウンロードし、確かめて、`dir` に置く。`on_progress` には、取ってあるバイト数の合計が届く。
    /// `cancel` が `true` になったら、やめる(途中までのファイルは残る。消すのは [`remove`])
    pub fn download(
        &self,
        dir: &Path,
        cancel: &AtomicBool,
        on_progress: &mut dyn FnMut(u64),
    ) -> Result<(), ModelError> {
        self.download_with(
            dir,
            cancel,
            on_progress,
            &|url, from, max, out| http::get_from(url, "application/octet-stream", from, max, out),
            &|sha256, bundle| verify::verify_provenance_by(sha256, bundle, verify::MODEL_SIGNERS),
        )
    }

    fn url(&self, name: &str) -> String {
        format!("{DOWNLOAD_PREFIX}{}/{name}", self.tag)
    }

    fn download_with(
        &self,
        dir: &Path,
        cancel: &AtomicBool,
        on_progress: &mut dyn FnMut(u64),
        fetch: Fetch<'_>,
        prove: Prove<'_>,
    ) -> Result<(), ModelError> {
        let part = Part::open(dir)?;

        let mut bundle = Vec::new();
        let name = format!("{}.sigstore.json", self.tag);
        fetch(&self.url(&name), 0, MAX_SMALL_BYTES, &mut bundle)?;
        let bundle = String::from_utf8_lossy(&bundle);
        for file in &self.files {
            prove(&file.sha256, &bundle).map_err(ModelError::Verify)?;
        }

        let mut done = 0;
        for file in &self.files {
            part.fetch(file, &self.url(&file.name), cancel, fetch, &mut |n| {
                on_progress(done + n);
            })?;
            done += file.size;
        }
        fs::write(part.path().join(MARKER), &self.tag)?;
        part.place(dir)
    }
}

/// `<置き場所>.part`。そろうまで、ここに取る。開いている間は、ほかの画面から同じ場所に取れない
pub(crate) struct Part {
    path: PathBuf,
    lock: File,
}

impl Part {
    pub(crate) fn open(dir: &Path) -> Result<Self, ModelError> {
        let path = beside(dir, ".part");
        fs::create_dir_all(&path)?;
        let lock = File::create(path.join(LOCK))?;
        match lock.try_lock() {
            Ok(()) => Ok(Self { path, lock }),
            Err(fs::TryLockError::WouldBlock) => Err(ModelError::Busy),
            Err(fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// フォルダごと、`dir` に名前を変える。前のものがあれば、入れ替える
    pub(crate) fn place(self, dir: &Path) -> Result<(), ModelError> {
        let Self { path, lock } = self;
        // 印のファイルは、開いたままだとフォルダの名前を変えられない
        drop(lock);
        fs::remove_file(path.join(LOCK))?;
        let old = set_aside(dir)?;
        if let Err(e) = fs::rename(&path, dir) {
            if let Some(old) = old {
                let _ = fs::rename(old, dir);
            }
            return Err(e.into());
        }
        if let Some(old) = old {
            let _ = fs::remove_dir_all(old);
        }
        Ok(())
    }

    /// 1 つを取り、ハッシュを確かめる。途中まであれば、続きから。
    /// `on_progress` には、このファイルの取ってあるバイト数が届く
    pub(crate) fn fetch(
        &self,
        file: &ModelFile,
        url: &str,
        cancel: &AtomicBool,
        fetch: Fetch<'_>,
        on_progress: &mut dyn FnMut(u64),
    ) -> Result<(), ModelError> {
        let fetched = self.fetch_inner(file, url, cancel, fetch, on_progress);
        if cancel.load(Ordering::Relaxed) {
            return Err(ModelError::Cancelled);
        }
        fetched
    }

    fn fetch_inner(
        &self,
        file: &ModelFile,
        url: &str,
        cancel: &AtomicBool,
        fetch: Fetch<'_>,
        on_progress: &mut dyn FnMut(u64),
    ) -> Result<(), ModelError> {
        let path = self.path.join(&file.name);
        let mut have = len(&path);
        if have > file.size {
            fs::remove_file(&path)?;
            have = 0;
        }
        while have < file.size {
            let mut out = Cancellable {
                cancel,
                inner: Counted {
                    inner: OpenOptions::new().create(true).append(true).open(&path)?,
                    written: have,
                    on_progress: &mut *on_progress,
                },
            };
            match fetch(url, have, file.size - have, &mut out) {
                Ok(n) if have + n == file.size => break,
                // 正しく終わったのに短い。一覧と違うものが置いてある
                Ok(_) => {
                    fs::remove_file(&path)?;
                    return Err(ModelError::Verify(VerifyError::HashMismatch));
                }
                Err(HttpError::NoRange) if have > 0 => {
                    fs::remove_file(&path)?;
                    have = 0;
                }
                Err(e) => return Err(e.into()),
            }
        }
        on_progress(file.size);
        if verify::sha256_file(&path)? != file.sha256 {
            fs::remove_file(&path)?;
            return Err(ModelError::Verify(VerifyError::HashMismatch));
        }
        Ok(())
    }
}

/// `dir` のモデルと、途中まで取ったものを消す。なければ何もしない。
/// 使っている最中なら、何も消さずに [`ModelError::InUse`]
pub fn remove(dir: &Path) -> Result<(), ModelError> {
    if let Some(old) = set_aside(dir)? {
        fs::remove_dir_all(old)?;
    }
    remove_dir(&beside(dir, ".part"))
}

/// 今あるものを `<dir>.old` にする。開いているファイルがあると、Windows では名前を変えられないので、
/// 半分だけ消えることがない
fn set_aside(dir: &Path) -> Result<Option<PathBuf>, ModelError> {
    let old = beside(dir, ".old");
    remove_dir(&old)?;
    match fs::rename(dir, &old) {
        Ok(()) => Ok(Some(old)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) if in_use(&e) => Err(ModelError::InUse),
        Err(e) => Err(e.into()),
    }
}

fn remove_dir(dir: &Path) -> Result<(), ModelError> {
    match fs::remove_dir_all(dir) {
        Err(e) if in_use(&e) => Err(ModelError::InUse),
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// ほかのプログラムが開いているとき、Windows は ACCESS_DENIED(5)か SHARING_VIOLATION(32)を返す
fn in_use(e: &io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32))
}

/// `dir` の隣の、名前の終わりに `suffix` を足した場所
fn beside(dir: &Path, suffix: &str) -> PathBuf {
    let mut path = dir.as_os_str().to_owned();
    path.push(suffix);
    path.into()
}

fn len(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |m| m.len())
}

/// `cancel` が `true` になったら、書くのを断って、ダウンロードを止める
struct Cancellable<'a, W> {
    cancel: &'a AtomicBool,
    inner: W,
}

impl<W: Write> Write for Cancellable<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(io::Error::other("cancelled"));
        }
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    const FILES: [(&str, &[u8]); 2] = [("a.bin", b"0123456789"), ("a.bin.meta.json", b"{}")];

    /// テストごとのフォルダ。終わったら消す
    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("kinamoci-model-test-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn model(&self) -> PathBuf {
            self.0.join("model")
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<_> = fs::read_dir(&self.0)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn model(tag: &str, dir: &Dir) -> Model {
        let files = FILES
            .iter()
            .map(|(name, body)| {
                let path = dir.0.join("hash");
                fs::write(&path, body).unwrap();
                let sha256 = verify::sha256_file(&path).unwrap();
                fs::remove_file(path).unwrap();
                ModelFile {
                    name: (*name).into(),
                    size: body.len() as u64,
                    sha256,
                }
            })
            .collect();
        Model {
            tag: tag.into(),
            files,
        }
    }

    fn body(url: &str) -> &'static [u8] {
        let name = url.rsplit('/').next().unwrap();
        FILES
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(b"bundle", |(_, b)| b)
    }

    fn serve(url: &str, from: u64, max: u64, out: &mut dyn Write) -> Result<u64, HttpError> {
        assert!(url.starts_with(DOWNLOAD_PREFIX), "{url}");
        let rest = &body(url)[from as usize..];
        assert!(rest.len() as u64 <= max);
        out.write_all(rest).map_err(HttpError::Io)?;
        Ok(rest.len() as u64)
    }

    fn proven(_: &str, bundle: &str) -> Result<(), VerifyError> {
        assert_eq!(bundle, "bundle");
        Ok(())
    }

    fn get(m: &Model, dir: &Dir, fetch: Fetch<'_>, prove: Prove<'_>) -> Result<(), ModelError> {
        m.download_with(
            &dir.model(),
            &AtomicBool::new(false),
            &mut |_| {},
            fetch,
            prove,
        )
    }

    #[test]
    fn 埋め込んだ一覧() {
        let (voice, zenz) = (Model::voice(), Model::zenz());
        assert_eq!([&*voice.tag, &*zenz.tag], ["voice-v1", "zenz-v1"]);
        for f in voice.files.iter().chain(&zenz.files) {
            assert!(f.size > 0 && f.sha256.len() == 64, "{}", f.name);
            assert!(
                f.sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                "{}",
                f.name
            );
            // フォルダの外に書かない。GitHub が添付の名前を変えない字だけ
            assert!(
                f.name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                    && !f.name.starts_with('.'),
                "{}",
                f.name
            );
        }
    }

    /// `kinamoci-zenz` は、起動のときにモデルを META と照らす。一覧と食い違うと、置いても動かない
    #[test]
    fn zenz_の_meta_は_一覧のモデルを指す() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("models/zenz.gguf.meta.json");
        let [model, meta] = &Model::zenz().files[..] else {
            panic!("2 つのはず");
        };
        assert_eq!(model.name, "zenz.gguf");
        assert_eq!(meta.name, "zenz.gguf.meta.json");
        assert_eq!(meta.size, len(&path));
        assert_eq!(meta.sha256, verify::sha256_file(&path).unwrap());
        let json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(json["file"]["size"], model.size);
        assert_eq!(json["file"]["sha256"], model.sha256);
    }

    #[test]
    fn そろってから_まとめて置く() {
        let dir = Dir::new("whole");
        let m = model("x-v1", &dir);
        let seen = RefCell::new(Vec::new());
        let fetch = |url: &str, from, max, out: &mut dyn Write| {
            // 取っている間は、置き場所には何もない
            assert!(!dir.model().exists());
            serve(url, from, max, out)
        };
        m.download_with(
            &dir.model(),
            &AtomicBool::new(false),
            &mut |n| seen.borrow_mut().push(n),
            &fetch,
            &proven,
        )
        .unwrap();
        assert!(m.installed(&dir.model()));
        assert_eq!(dir.names(), ["model"]);
        assert_eq!(fs::read(dir.model().join("a.bin")).unwrap(), FILES[0].1);
        assert_eq!(seen.borrow().last(), Some(&m.size()));
        assert!(seen.borrow().is_sorted());

        // 次の版は、大きさが同じでも、入っていないとみなし、入れ替える
        let next = model("x-v2", &dir);
        assert!(!next.installed(&dir.model()));
        get(&next, &dir, &serve, &proven).unwrap();
        assert!(next.installed(&dir.model()) && !m.installed(&dir.model()));
        assert_eq!(dir.names(), ["model"]);

        remove(&dir.model()).unwrap();
        remove(&dir.model()).unwrap();
        assert!(dir.names().is_empty());
    }

    #[test]
    fn 切れたら続きから() {
        let dir = Dir::new("resume");
        let m = model("x-v1", &dir);
        let cut = |url: &str, _: u64, _: u64, out: &mut dyn Write| {
            if url.ends_with("a.bin") {
                out.write_all(b"0123").map_err(HttpError::Io)?;
                return Err(HttpError::Network("切れた".into()));
            }
            serve(url, 0, u64::MAX, out)
        };
        assert!(matches!(
            get(&m, &dir, &cut, &proven),
            Err(ModelError::Http(HttpError::Network(_)))
        ));
        assert!(!dir.model().exists());
        assert_eq!(m.partial(&dir.model()), 4);

        let asked = RefCell::new(Vec::new());
        let fetch = |url: &str, from, max, out: &mut dyn Write| {
            asked.borrow_mut().push(from);
            serve(url, from, max, out)
        };
        get(&m, &dir, &fetch, &proven).unwrap();
        assert_eq!(*asked.borrow(), [0, 4, 0]); // 束、a.bin の続き、もう 1 つ
        assert!(m.installed(&dir.model()));
    }

    #[test]
    fn 続きをもらえなければ_はじめから() {
        let dir = Dir::new("norange");
        let m = model("x-v1", &dir);
        let part = beside(&dir.model(), ".part");
        fs::create_dir_all(&part).unwrap();
        fs::write(part.join("a.bin"), b"012").unwrap();
        let fetch = |url: &str, from, max, out: &mut dyn Write| {
            if from > 0 {
                return Err(HttpError::NoRange);
            }
            serve(url, from, max, out)
        };
        get(&m, &dir, &fetch, &proven).unwrap();
        assert!(m.installed(&dir.model()));
    }

    #[test]
    fn 中身が違えば_消して置かない() {
        let dir = Dir::new("hash");
        let m = model("x-v1", &dir);
        let fetch = |url: &str, from, max, out: &mut dyn Write| {
            if url.ends_with("a.bin") {
                out.write_all(b"012345678X").map_err(HttpError::Io)?;
                return Ok(10);
            }
            serve(url, from, max, out)
        };
        assert!(matches!(
            get(&m, &dir, &fetch, &proven),
            Err(ModelError::Verify(VerifyError::HashMismatch))
        ));
        assert!(!dir.model().exists());
        assert_eq!(m.partial(&dir.model()), 0);
    }

    #[test]
    fn 来歴が違えば_ファイルを取らない() {
        let dir = Dir::new("forged");
        let m = model("x-v1", &dir);
        let asked = RefCell::new(0);
        let fetch = |url: &str, from, max, out: &mut dyn Write| {
            *asked.borrow_mut() += 1;
            serve(url, from, max, out)
        };
        let forged = |_: &str, _: &str| Err(VerifyError::Forged("x".into()));
        assert!(matches!(
            get(&m, &dir, &fetch, &forged),
            Err(ModelError::Verify(VerifyError::Forged(_)))
        ));
        assert_eq!(*asked.borrow(), 1); // 束だけ
        assert!(!dir.model().exists());
    }

    #[test]
    fn やめる() {
        let dir = Dir::new("cancel");
        let m = model("x-v1", &dir);
        let cancel = AtomicBool::new(false);
        let fetch = |url: &str, from, max, out: &mut dyn Write| {
            if url.ends_with("a.bin") {
                out.write_all(b"01").map_err(HttpError::Io)?;
                cancel.store(true, Ordering::Relaxed);
                out.write_all(b"23").map_err(HttpError::Io)?;
                panic!("書けないはず");
            }
            serve(url, from, max, out)
        };
        assert!(matches!(
            m.download_with(&dir.model(), &cancel, &mut |_| {}, &fetch, &proven),
            Err(ModelError::Cancelled)
        ));
        assert_eq!(m.partial(&dir.model()), 2);
        remove(&dir.model()).unwrap();
        assert!(dir.names().is_empty());
    }

    #[test]
    fn 同時に二つは取らない() {
        let dir = Dir::new("busy");
        let m = model("x-v1", &dir);
        let fetch = |url: &str, from, max, out: &mut dyn Write| {
            assert!(matches!(
                get(&m, &dir, &serve, &proven),
                Err(ModelError::Busy)
            ));
            serve(url, from, max, out)
        };
        get(&m, &dir, &fetch, &proven).unwrap();
        assert!(m.installed(&dir.model()));
    }

    #[cfg(windows)]
    #[test]
    fn 使っている間は_消さず_入れ替えない() {
        let dir = Dir::new("inuse");
        let m = model("x-v1", &dir);
        get(&m, &dir, &serve, &proven).unwrap();
        let open = File::open(dir.model().join("a.bin")).unwrap();
        assert!(matches!(remove(&dir.model()), Err(ModelError::InUse)));
        assert!(m.installed(&dir.model()));
        assert!(matches!(
            get(&model("x-v2", &dir), &dir, &serve, &proven),
            Err(ModelError::InUse)
        ));
        assert!(m.installed(&dir.model()));
        drop(open);
        // 取ってあるので、次はファイルを取り直さずに置ける
        get(&model("x-v2", &dir), &dir, &serve, &proven).unwrap();
        assert!(model("x-v2", &dir).installed(&dir.model()));
    }
}
