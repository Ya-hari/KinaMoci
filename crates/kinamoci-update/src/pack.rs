//! 辞書パックの一覧を読んで確かめ、パックをダウンロードして置く(設計は docs/dev/pkg.md)。
//!
//! 1. [`Index::fetch`][]: 一覧と、その来歴の証明を取って、確かめる。古い一覧に戻されていたら、使わない
//! 2. [`Index::offers`][]: この IME で使えるパックを、ID ごとに、いちばん新しい版だけ選ぶ
//! 3. [`Index::install`][]: 1 つを取り、大きさ・ハッシュ・辞書として読めるかを確かめて、置く
//!
//! つなぐのは、利用者が画面で押したときだけ。送るのは「このファイルをください」という頼みだけで、
//! 今あるパックの版なども送らない。新しいかどうかは、一覧を受け取ってから、この PC の中で比べる。
//!
//! 置き場所は `<パックのフォルダ>\<ID>\<版>\<ID>.kmdic`。確かめが全部通るまで、この場所には現れない。

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use kinamoci_dict::Dictionary;
use semver::Version;
use serde::Deserialize;

use crate::http::{self, HttpError};
use crate::model::{Fetch, ModelError, ModelFile, Part, Prove};
use crate::release::{self, DOWNLOAD_PREFIX};
use crate::verify::{self, VerifyError};
use crate::{MAX_LIST_BYTES, MAX_SMALL_BYTES};

/// 置き場所(Cloudflare R2)
const PKG_PREFIX: &str = "https://pkg.kinamoci.app/packs/";
const INDEX_NAME: &str = "index.json";
const BUNDLE_NAME: &str = "index.sigstore.json";
const INDEX_FORMAT: &str = "kinamoci-pack-index";
const INDEX_VERSION: u32 = 1;
/// これより小さい通し番号の一覧は使わない。初めて確かめる PC でも、古い一覧に戻されないように、ときどき上げる
const MIN_SERIAL: u64 = 1;
/// 前に見た一覧の通し番号を書くファイル(パックのフォルダの直下)
const SERIAL_FILE: &str = "last-serial.txt";
const RC_SERIAL_FILE: &str = "last-serial-rc.txt";
/// パック 1 つの上限
const MAX_PACK_BYTES: u64 = 256 * 1024 * 1024;

/// どこから取るか。勝手には切り替えない(つなぐ相手が変わるため、画面で押してもらう)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// pkg.kinamoci.app
    Pkg,
    /// GitHub のリリース(`packs-<通し番号>`)。pkg につながらないときの逃げ道
    GitHub,
}

/// どちらの一覧を読むか。RC で試したものを、あとで正式な版に出す。パックのファイルは、どちらも同じ場所
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    /// 正式な版
    Stable,
    /// 先行版(Alpha と RC)
    Rc,
}

impl Track {
    /// この版の KinaMoci が読む一覧
    pub fn of(version: &Version) -> Self {
        if version.pre.is_empty() {
            Self::Stable
        } else {
            Self::Rc
        }
    }

    /// 一覧の場所([`PKG_PREFIX`] のあと)
    fn dir(self) -> &'static str {
        match self {
            Self::Stable => "",
            Self::Rc => "rc/",
        }
    }

    /// GitHub のリリースのタグの、通し番号の前。一覧の `release` にも書いてあるので、取り違えると分かる
    fn tag_prefix(self) -> &'static str {
        match self {
            Self::Stable => "packs-",
            Self::Rc => "packs-rc-",
        }
    }

    /// 通し番号は別々に付けるので、前に見た番号も別々に書く
    fn serial_file(self) -> &'static str {
        match self {
            Self::Stable => SERIAL_FILE,
            Self::Rc => RC_SERIAL_FILE,
        }
    }

    fn tag(self, serial: u64) -> String {
        format!("{}{serial}", self.tag_prefix())
    }
}

#[derive(Debug)]
pub enum PackError {
    /// 取れない・確かめが通らない・置けない
    Fetch(ModelError),
    /// 一覧が読めない形
    BadIndex(String),
    /// 一覧の形が、この版の知らない新しいもの(KinaMoci を新しくしてもらう)
    NewerFormat,
    /// 前に見たものより古い一覧
    Stale,
    /// GitHub に、パックのリリースがない
    NoRelease,
    /// 取ったパックが、この IME の辞書として使えない
    BadPack(String),
}

impl PackError {
    /// 「GitHub から取る」を案内するか([`Source::Pkg`] につながらない・応答がおかしいとき)
    pub fn suggests_github(&self) -> bool {
        matches!(
            self,
            Self::Fetch(ModelError::Http(
                HttpError::Network(_) | HttpError::Status(_)
            ))
        )
    }

    fn forged(&self) -> bool {
        matches!(
            self,
            Self::Fetch(ModelError::Verify(VerifyError::Forged(_)))
        )
    }
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fetch(ModelError::InUse) => f.write_str("辞書パックを使っている最中です"),
            Self::Fetch(e) => e.fmt(f),
            Self::BadIndex(e) => write!(f, "辞書パックの一覧を読めません: {e}"),
            Self::NewerFormat => {
                f.write_str("辞書パックの一覧が新しい形です。KinaMoci を新しくしてください")
            }
            Self::Stale => f.write_str("辞書パックの一覧が、前に見たものより古くなっています"),
            Self::NoRelease => f.write_str("GitHub に、辞書パックのリリースがありません"),
            Self::BadPack(e) => write!(f, "辞書パックを使えません: {e}"),
        }
    }
}

impl std::error::Error for PackError {}

impl<E: Into<ModelError>> From<E> for PackError {
    fn from(e: E) -> Self {
        Self::Fetch(e.into())
    }
}

/// パックを使う側(この PC の KinaMoci)
#[derive(Clone, Debug)]
pub struct Host {
    pub version: Version,
    /// 連接表(`mozc.kmcon`)の品詞の体系
    pub pos_system_id: u64,
}

/// 確かめの済んだ一覧
#[derive(Clone, Debug)]
pub struct Index {
    source: Source,
    /// [`Source::Pkg`] の置き場所([`PKG_PREFIX`])
    root: String,
    body: Body,
}

#[derive(Clone, Debug, Deserialize)]
struct Body {
    serial: u64,
    generated: String,
    release: String,
    packs: Vec<Pack>,
}

/// 一覧の、パック 1 つ
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Pack {
    pub id: String,
    pub name: String,
    pub description: String,
    pub pack_version: u32,
    pub size: u64,
    /// SHA-256(小文字の 16 進)
    sha256: String,
    pub license: String,
    pub sources: Vec<PackSource>,
    ime_min: Version,
    ime_max: Option<Version>,
    /// 品詞の体系(16 桁の、小文字の 16 進)
    pos_system_id: String,
}

/// パックの出どころ
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct PackSource {
    pub name: String,
    pub homepage: String,
}

impl Index {
    /// 一覧を取って、確かめる。`packs_dir` には、見た一覧の通し番号を書く
    pub fn fetch(source: Source, track: Track, packs_dir: &Path) -> Result<Self, PackError> {
        let fetch = &download;
        Self::fetch_with(source, track, packs_dir, fetch, &|sha256, bundle| {
            verify::verify_provenance_by(sha256, bundle, verify::PACK_SIGNERS)
        })
    }

    /// 公開の前の試し。`https://pkg.kinamoci.app/test/<name>/packs/` を、本番と同じ決まりで読む
    #[cfg(feature = "trial")]
    pub fn fetch_trial(name: &str, track: Track, packs_dir: &Path) -> Result<Self, PackError> {
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(PackError::BadIndex(format!("試しの場所の名前: {name:?}")));
        }
        let root = format!("https://pkg.kinamoci.app/test/{name}/packs/");
        Self::fetch_at(
            &root,
            Source::Pkg,
            track,
            packs_dir,
            &download,
            &|sha256, bundle| verify::verify_provenance_by(sha256, bundle, verify::PACK_SIGNERS),
        )
    }

    fn fetch_with(
        source: Source,
        track: Track,
        packs_dir: &Path,
        fetch: Fetch<'_>,
        prove: Prove<'_>,
    ) -> Result<Self, PackError> {
        Self::fetch_at(PKG_PREFIX, source, track, packs_dir, fetch, prove)
    }

    fn fetch_at(
        root: &str,
        source: Source,
        track: Track,
        packs_dir: &Path,
        fetch: Fetch<'_>,
        prove: Prove<'_>,
    ) -> Result<Self, PackError> {
        let tag = match source {
            Source::Pkg => None,
            Source::GitHub => Some(newest_release(track, fetch)?),
        };
        let base = match &tag {
            None => format!("{root}{}v{INDEX_VERSION}/", track.dir()),
            Some(tag) => format!("{DOWNLOAD_PREFIX}{tag}/"),
        };
        let text = match fetch_proven(&base, fetch, prove) {
            // 一覧と証明は別のファイルなので、公開の途中に読むと食い違う。もう 1 回だけ取り直す
            Err(e) if e.forged() => fetch_proven(&base, fetch, prove)?,
            other => other?,
        };
        let body = parse(&text, track)?;
        if tag.is_some_and(|tag| tag != body.release) {
            return Err(PackError::BadIndex("リリースのタグが違います".into()));
        }
        if body.serial < last_serial(packs_dir, track).max(MIN_SERIAL) {
            return Err(PackError::Stale);
        }
        fs::create_dir_all(packs_dir)?;
        fs::write(packs_dir.join(track.serial_file()), body.serial.to_string())?;
        Ok(Self {
            source,
            root: root.into(),
            body,
        })
    }

    /// 作った一覧を、公開の前に、設定画面と同じ決まりで読んでみる(`packs.yml`)。証明は確かめない
    pub fn check(json: &[u8], track: Track) -> Result<Self, PackError> {
        Ok(Self {
            source: Source::Pkg,
            root: PKG_PREFIX.into(),
            body: parse(json, track)?,
        })
    }

    /// 一覧を作った時刻(画面に出す)
    pub fn generated(&self) -> &str {
        &self.body.generated
    }

    /// `known`(本体が知っている ID)のうち、`host` で使えるもの。ID ごとに、いちばん新しい版だけ
    pub fn offers(&self, known: &[&str], host: &Host) -> Vec<&Pack> {
        known
            .iter()
            .filter_map(|id| {
                self.body
                    .packs
                    .iter()
                    .filter(|p| p.id == *id && p.fits(host))
                    .max_by_key(|p| p.pack_version)
            })
            .collect()
    }

    /// `pack` を取り、確かめて、`packs_dir` に置く。置いた `.kmdic` の場所を返す。
    /// `on_progress` には、取ってあるバイト数が届く。`cancel` が `true` になったら、やめる(次は続きから)。
    ///
    /// 前の版は、使われていなければ消す。使われていれば残る(次に入れたときに、また消す)
    pub fn install(
        &self,
        pack: &Pack,
        packs_dir: &Path,
        cancel: &AtomicBool,
        on_progress: &mut dyn FnMut(u64),
    ) -> Result<PathBuf, PackError> {
        self.install_with(pack, packs_dir, cancel, on_progress, &download)
    }

    fn install_with(
        &self,
        pack: &Pack,
        packs_dir: &Path,
        cancel: &AtomicBool,
        on_progress: &mut dyn FnMut(u64),
        fetch: Fetch<'_>,
    ) -> Result<PathBuf, PackError> {
        let name = format!("{}.kmdic", pack.id);
        let dir = packs_dir.join(&pack.id).join(pack.pack_version.to_string());
        let part = Part::open(&dir)?;
        let file = ModelFile {
            name: name.clone(),
            size: pack.size,
            sha256: pack.sha256.clone(),
        };
        part.fetch(&file, &self.url(pack), cancel, fetch, on_progress)?;
        let path = part.path().join(&name);
        if let Err(e) = pack.check_dictionary(&path) {
            fs::remove_file(path)?;
            return Err(PackError::BadPack(e));
        }
        part.place(&dir)?;
        remove_older(packs_dir, &pack.id, pack.pack_version);
        Ok(dir.join(name))
    }

    /// 取る場所。一覧には URL を書かず、ID と版から、決まった形で作る
    fn url(&self, pack: &Pack) -> String {
        let (id, version) = (&pack.id, pack.pack_version);
        match self.source {
            Source::Pkg => format!("{}files/{id}/{version}/{id}.kmdic", self.root),
            Source::GitHub => {
                format!(
                    "{DOWNLOAD_PREFIX}{}/{id}-{version}.kmdic",
                    self.body.release
                )
            }
        }
    }
}

impl Pack {
    /// `host` で使えるか。先行版(1.1.0-rc.1)は、その正式な版(1.1.0)として比べる
    fn fits(&self, host: &Host) -> bool {
        let v = &host.version;
        let version = Version::new(v.major, v.minor, v.patch);
        self.ime_min <= version
            && self.ime_max.as_ref().is_none_or(|max| version <= *max)
            && self.pos_system_id == pos_system_text(host.pos_system_id)
    }

    /// 一覧に書かれた形が、決まりのとおりか
    fn validate(&self) -> Result<(), String> {
        let id_ok = (1..=32).contains(&self.id.len())
            && !self.id.starts_with('-')
            && self
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !id_ok {
            return Err(format!("ID が決まりの外です: {:?}", self.id));
        }
        let bad = if self.pack_version == 0 {
            "版"
        } else if !(1..=MAX_PACK_BYTES).contains(&self.size) {
            "大きさ"
        } else if !is_hex(&self.sha256, 64) {
            "SHA-256"
        } else if !is_hex(&self.pos_system_id, 16) {
            "品詞の体系"
        } else {
            return Ok(());
        };
        Err(format!("{} の{bad}が決まりの外です", self.id))
    }

    /// 取ったファイルが、この ID の辞書で、全部の語を読めるか
    fn check_dictionary(&self, path: &Path) -> Result<(), String> {
        let dictionary = Dictionary::open(path).map_err(|e| e.to_string())?;
        if pos_system_text(dictionary.pos_system_id()) != self.pos_system_id {
            return Err("品詞の体系が、一覧と違います".into());
        }
        let meta: serde_json::Value =
            serde_json::from_str(dictionary.meta_json()).map_err(|e| e.to_string())?;
        if meta["name"] != *self.id {
            return Err("別の辞書です".into());
        }
        // 版が書かれていない META は、版 1(版を足す前に作ったパック)。サーバーも、同じ決まりで読む
        if *meta.get("pack_version").unwrap_or(&1.into()) != self.pack_version {
            return Err("版が、一覧と違います".into());
        }
        Ok(())
    }
}

/// 入れてある、いちばん新しい版。なければ `None`
pub fn installed_version(packs_dir: &Path, id: &str) -> Option<u32> {
    versions(packs_dir, id)
        .filter(|(_, dir)| dir.join(format!("{id}.kmdic")).is_file())
        .map(|(version, _)| version)
        .max()
}

/// 入れたパックを、全部の版と、取りかけのものも含めて消す。本体に入っているパックには触らない。
/// 使っている最中なら、何も消さずに [`ModelError::InUse`]
pub fn remove(packs_dir: &Path, id: &str) -> Result<(), PackError> {
    Ok(crate::model::remove(&packs_dir.join(id))?)
}

fn remove_older(packs_dir: &Path, id: &str, keep: u32) {
    for (version, dir) in versions(packs_dir, id) {
        if version < keep {
            let _ = crate::model::remove(&dir);
        }
    }
}

/// `<パックのフォルダ>\<ID>\` の中の、版の名前のフォルダ(`2.part` などは入らない)
fn versions(packs_dir: &Path, id: &str) -> impl Iterator<Item = (u32, PathBuf)> + use<> {
    fs::read_dir(packs_dir.join(id))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let version: u32 = name.to_str()?.parse().ok()?;
            Some((version, entry.path()))
        })
}

fn last_serial(packs_dir: &Path, track: Track) -> u64 {
    fs::read_to_string(packs_dir.join(track.serial_file()))
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}

/// 一覧に書く、品詞の体系の形
pub fn pos_system_text(id: u64) -> String {
    format!("{id:016x}")
}

fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn download(url: &str, from: u64, max: u64, out: &mut dyn io::Write) -> Result<u64, HttpError> {
    http::get_from(url, accept(url), from, max, out)
}

/// 欲しい形。リリースの一覧(GitHub の API)は、`application/octet-stream` を頼むと、415 で断る
fn accept(url: &str) -> &'static str {
    if url == release::RELEASES_URL {
        "application/vnd.github+json"
    } else {
        "application/octet-stream"
    }
}

fn fetch_bytes(url: &str, max: u64, fetch: Fetch<'_>) -> Result<Vec<u8>, PackError> {
    let mut bytes = Vec::new();
    fetch(url, 0, max, &mut bytes)?;
    Ok(bytes)
}

/// 一覧と証明を取り、確かめてから、中身を返す(確かめる前には、読まない)
fn fetch_proven(base: &str, fetch: Fetch<'_>, prove: Prove<'_>) -> Result<Vec<u8>, PackError> {
    let bundle = fetch_bytes(&format!("{base}{BUNDLE_NAME}"), MAX_SMALL_BYTES, fetch)?;
    let index = fetch_bytes(&format!("{base}{INDEX_NAME}"), MAX_SMALL_BYTES, fetch)?;
    prove(
        &verify::sha256_bytes(&index),
        &String::from_utf8_lossy(&bundle),
    )
    .map_err(ModelError::Verify)?;
    Ok(index)
}

/// GitHub のリリースの一覧から、いちばん番号の大きい `packs-<通し番号>`(先行版は `packs-rc-<通し番号>`)を探す
fn newest_release(track: Track, fetch: Fetch<'_>) -> Result<String, PackError> {
    let list = fetch_bytes(release::RELEASES_URL, MAX_LIST_BYTES, fetch)?;
    let list = release::parse_releases(&String::from_utf8_lossy(&list))
        .map_err(|e| PackError::BadIndex(e.to_string()))?;
    list.iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            r.tag_name
                .strip_prefix(track.tag_prefix())?
                .parse::<u64>()
                .ok()
        })
        .max()
        .map(|serial| track.tag(serial))
        .ok_or(PackError::NoRelease)
}

fn parse(json: &[u8], track: Track) -> Result<Body, PackError> {
    #[derive(Deserialize)]
    struct Head {
        format: String,
        version: u32,
    }
    let bad = |e: serde_json::Error| PackError::BadIndex(e.to_string());
    // 新しい形は、ほかの項目が読めなくても、そうだと分かるように、先に見る
    let head: Head = serde_json::from_slice(json).map_err(bad)?;
    if head.format != INDEX_FORMAT {
        return Err(PackError::BadIndex("辞書パックの一覧ではありません".into()));
    }
    if head.version != INDEX_VERSION {
        return Err(PackError::NewerFormat);
    }
    let body: Body = serde_json::from_slice(json).map_err(bad)?;
    if body.release != track.tag(body.serial) {
        return Err(PackError::BadIndex("リリースのタグが違います".into()));
    }
    for pack in &body.packs {
        pack.validate().map_err(PackError::BadIndex)?;
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use kinamoci_dict::{DictionaryBuilder, Entry};
    use serde_json::{Value, json};

    use super::*;

    const POS: u64 = 0xab;

    /// テストごとのフォルダ。終わったら消す
    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("kinamoci-pack-test-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn dictionary(meta: Value) -> Vec<u8> {
        let mut b = DictionaryBuilder::new(POS);
        b.set_meta_json(meta.to_string());
        b.add("くろこ", Entry::new("黒子", 1, 1, 3000)).unwrap();
        b.build().unwrap()
    }

    fn entry(id: &str, version: u32, body: &[u8]) -> Value {
        json!({
            "id": id, "name": "名前", "description": "説明", "pack_version": version,
            "size": body.len(), "sha256": verify::sha256_bytes(body),
            "license": "CC0-1.0", "sources": [{"name": "出どころ", "homepage": "https://example.com/"}],
            "ime_min": "1.1.0", "ime_max": null, "pos_system_id": pos_system_text(POS), "later": 1
        })
    }

    fn index(serial: u64, packs: &[Value]) -> Value {
        json!({
            "format": INDEX_FORMAT, "version": 1, "serial": serial, "later": {},
            "generated": "2027-01-10T00:00:00Z", "release": Track::Stable.tag(serial), "packs": packs
        })
    }

    fn host(version: &str) -> Host {
        Host {
            version: Version::parse(version).unwrap(),
            pos_system_id: POS,
        }
    }

    /// URL ごとの中身から答える。頼まれた URL も残す
    struct Site {
        files: Vec<(String, Vec<u8>)>,
        asked: RefCell<Vec<String>>,
    }

    impl Site {
        fn new(files: Vec<(String, Vec<u8>)>) -> Self {
            Self {
                files,
                asked: RefCell::default(),
            }
        }

        fn pkg(index: &Value) -> Self {
            Self::new(vec![
                (format!("{PKG_PREFIX}v1/index.json"), bytes(index)),
                (format!("{PKG_PREFIX}v1/index.sigstore.json"), b"b".into()),
            ])
        }

        fn get(
            &self,
            url: &str,
            from: u64,
            max: u64,
            out: &mut dyn io::Write,
        ) -> Result<u64, HttpError> {
            http::split_url(url)?;
            self.asked.borrow_mut().push(url.into());
            let (_, body) = self
                .files
                .iter()
                .find(|(u, _)| u == url)
                .ok_or(HttpError::Status(404))?;
            let rest = &body[from as usize..];
            if rest.len() as u64 > max {
                return Err(HttpError::TooLarge);
            }
            out.write_all(rest).map_err(HttpError::Io)?;
            Ok(rest.len() as u64)
        }

        fn index(&self, source: Source, dir: &Dir) -> Result<Index, PackError> {
            let get = |u: &str, f, m, o: &mut dyn io::Write| self.get(u, f, m, o);
            Index::fetch_with(source, Track::Stable, &dir.0, &get, &|_, _| Ok(()))
        }

        fn install(&self, index: &Index, id: &str, dir: &Dir) -> Result<PathBuf, PackError> {
            let get = |u: &str, f, m, o: &mut dyn io::Write| self.get(u, f, m, o);
            let pack = index.offers(&[id], &host("1.1.0"))[0];
            index.install_with(pack, &dir.0, &AtomicBool::new(false), &mut |_| {}, &get)
        }
    }

    fn bytes(v: &Value) -> Vec<u8> {
        v.to_string().into_bytes()
    }

    #[test]
    fn the_release_list_is_asked_for_as_json() {
        assert_eq!(accept(release::RELEASES_URL), "application/vnd.github+json");
        let index = format!("{PKG_PREFIX}v1/{INDEX_NAME}");
        assert_eq!(accept(&index), "application/octet-stream");
    }

    #[test]
    fn 一覧を読んで_使えるものを選ぶ() {
        let dir = Dir::new("offers");
        let with = |mut e: Value, key: &str, value: Value| {
            e[key] = value;
            e
        };
        let packs = [
            entry("names", 1, b"a"),
            entry("names", 2, b"a"),
            with(entry("names", 3, b"a"), "ime_min", json!("1.2.0")),
            with(
                entry("names", 4, b"a"),
                "pos_system_id",
                json!("0".repeat(16)),
            ),
            with(entry("otaku", 5, b"a"), "ime_max", json!("1.1.0")),
            entry("future", 1, b"a"),
        ];
        let index = Site::pkg(&index(3, &packs))
            .index(Source::Pkg, &dir)
            .unwrap();
        let offers = |v: &str| {
            index
                .offers(&["otaku", "names", "literature"], &host(v))
                .iter()
                .map(|p| (p.id.clone(), p.pack_version))
                .collect::<Vec<_>>()
        };
        let both = [("otaku".into(), 5), ("names".into(), 2)];
        assert_eq!(offers("1.1.0"), both);
        // 先行版でも、その正式な版と同じものが使える
        assert_eq!(offers("1.1.0-rc.1"), both);
        assert_eq!(offers("1.2.0"), [("names".into(), 3)]);
        assert!(offers("1.0.0").is_empty());
        assert_eq!(index.generated(), "2027-01-10T00:00:00Z");
    }

    #[test]
    fn 古い一覧に戻されたら使わない() {
        let dir = Dir::new("stale");
        let at = |serial| Site::pkg(&index(serial, &[])).index(Source::Pkg, &dir);
        assert!(matches!(at(0), Err(PackError::Stale)));
        at(3).unwrap();
        assert!(matches!(at(2), Err(PackError::Stale)));
        at(3).unwrap();
        at(4).unwrap();
        assert_eq!(last_serial(&dir.0, Track::Stable), 4);
        // 記録が壊れていても、止まらない
        fs::write(dir.0.join(SERIAL_FILE), "壊れた").unwrap();
        at(1).unwrap();
    }

    #[test]
    fn 証明が合わなければ_読まずに_記録もしない() {
        let dir = Dir::new("forged");
        let site = Site::pkg(&index(9, &[]));
        let get = |u: &str, f, m, o: &mut dyn io::Write| site.get(u, f, m, o);
        let forged = |_: &str, _: &str| Err(VerifyError::Forged("x".into()));
        let e = Index::fetch_with(Source::Pkg, Track::Stable, &dir.0, &get, &forged).unwrap_err();
        assert!(e.forged() && !e.suggests_github());
        assert_eq!(last_serial(&dir.0, Track::Stable), 0);
        assert_eq!(site.asked.borrow().len(), 4); // 1 回だけ取り直す

        // 公開の途中で食い違っただけなら、取り直して通る
        let tried = RefCell::new(0);
        let hash = verify::sha256_bytes(&bytes(&index(9, &[])));
        let second = |sha256: &str, bundle: &str| {
            assert_eq!((sha256, bundle), (&*hash, "b"));
            *tried.borrow_mut() += 1;
            match *tried.borrow() {
                1 => Err(VerifyError::Forged("x".into())),
                _ => Ok(()),
            }
        };
        Index::fetch_with(Source::Pkg, Track::Stable, &dir.0, &get, &second).unwrap();
    }

    #[test]
    fn 決まりの外の一覧() {
        let parse = |v: &Value| super::parse(&bytes(v), Track::Stable);
        parse(&index(1, &[entry("a-1", 1, b"a")])).unwrap();
        let change = |key: &str, value: Value| {
            let mut v = index(1, &[]);
            v[key] = value;
            parse(&v)
        };
        assert!(matches!(
            change("version", json!(2)),
            Err(PackError::NewerFormat)
        ));
        for (key, value) in [("format", json!("x")), ("release", json!("packs-2"))] {
            assert!(matches!(change(key, value), Err(PackError::BadIndex(_))));
        }
        for (key, value) in [
            ("id", json!("../x")),
            ("id", json!("")),
            ("id", json!("-x")),
            ("id", json!("Names")),
            ("pack_version", json!(0)),
            ("size", json!(0)),
            ("size", json!(MAX_PACK_BYTES + 1)),
            ("sha256", json!("A".repeat(64))),
            ("pos_system_id", json!("ab")),
        ] {
            let mut e = entry("names", 1, b"a");
            e[key] = value.clone();
            assert!(
                matches!(parse(&index(1, &[e])), Err(PackError::BadIndex(_))),
                "{key} {value}"
            );
        }
    }

    #[test]
    fn 取って_確かめて_置く() {
        let dir = Dir::new("install");
        let install = |serial: u64, version: u32| {
            let body = dictionary(json!({"name": "otaku", "pack_version": version}));
            let mut site = Site::pkg(&index(serial, &[entry("otaku", version, &body)]));
            let url = format!("{PKG_PREFIX}files/otaku/{version}/otaku.kmdic");
            site.files.push((url, body));
            let index = site.index(Source::Pkg, &dir).unwrap();
            site.install(&index, "otaku", &dir).unwrap()
        };
        assert_eq!(installed_version(&dir.0, "otaku"), None);
        let first = install(1, 1);
        assert_eq!(first, dir.0.join("otaku").join("1").join("otaku.kmdic"));
        assert_eq!(installed_version(&dir.0, "otaku"), Some(1));

        // 新しい版は、別のフォルダに置き、前の版は消す
        assert_eq!(Dictionary::open(&install(2, 10)).unwrap().entry_count(), 1);
        assert_eq!(installed_version(&dir.0, "otaku"), Some(10));
        assert!(!first.exists());

        // 取りかけのものは、入っていると見なさない
        fs::create_dir_all(dir.0.join("otaku").join("11.part")).unwrap();
        fs::create_dir_all(dir.0.join("otaku").join("12")).unwrap();
        assert_eq!(installed_version(&dir.0, "otaku"), Some(10));
        remove(&dir.0, "otaku").unwrap();
        remove(&dir.0, "otaku").unwrap();
        assert_eq!(installed_version(&dir.0, "otaku"), None);
    }

    #[test]
    fn 使えないパックは置かない() {
        for (name, body) in [
            ("name", dictionary(json!({"name": "names"}))),
            (
                "version",
                dictionary(json!({"name": "otaku", "pack_version": 2})),
            ),
            ("broken", b"kmdic".to_vec()),
        ] {
            let dir = Dir::new(name);
            let mut site = Site::pkg(&index(1, &[entry("otaku", 1, &body)]));
            site.files
                .push((format!("{PKG_PREFIX}files/otaku/1/otaku.kmdic"), body));
            let index = site.index(Source::Pkg, &dir).unwrap();
            assert!(matches!(
                site.install(&index, "otaku", &dir),
                Err(PackError::BadPack(_))
            ));
            assert_eq!(installed_version(&dir.0, "otaku"), None);
        }
        // 一覧と違う中身
        let dir = Dir::new("hash");
        let mut site = Site::pkg(&index(1, &[entry("otaku", 1, b"abc")]));
        let url = format!("{PKG_PREFIX}files/otaku/1/otaku.kmdic");
        site.files.push((url, b"abd".into()));
        let index = site.index(Source::Pkg, &dir).unwrap();
        assert!(matches!(
            site.install(&index, "otaku", &dir),
            Err(PackError::Fetch(ModelError::Verify(
                VerifyError::HashMismatch
            )))
        ));
        assert_eq!(installed_version(&dir.0, "otaku"), None);
    }

    #[test]
    fn github_からも取れる() {
        let dir = Dir::new("github");
        let body = dictionary(json!({"name": "otaku", "pack_version": 3}));
        let release = |tag: &str, draft: bool| json!({"tag_name": tag, "draft": draft, "prerelease": true, "html_url": "", "body": null, "assets": []});
        let list = json!([
            release("v1.1.0", false),
            release("packs-9", false),
            release("packs-10", false),
            release("packs-11", true),
            release("packs-x", false),
            release("packs-rc-99", false)
        ]);
        let base = format!("{DOWNLOAD_PREFIX}packs-10/");
        let mut site = Site::new(vec![
            (release::RELEASES_URL.into(), bytes(&list)),
            (
                format!("{base}index.json"),
                bytes(&index(10, &[entry("otaku", 3, &body)])),
            ),
            (format!("{base}index.sigstore.json"), b"b".into()),
            (format!("{base}otaku-3.kmdic"), body),
        ]);
        let found = site.index(Source::GitHub, &dir).unwrap();
        site.install(&found, "otaku", &dir).unwrap();
        assert_eq!(installed_version(&dir.0, "otaku"), Some(3));

        // 別のリリースの一覧が置かれていたら、使わない
        site.files[1].1 = bytes(&index(12, &[]));
        assert!(matches!(
            site.index(Source::GitHub, &dir),
            Err(PackError::BadIndex(_))
        ));
        site.files[0].1 = b"[]".into();
        assert!(matches!(
            site.index(Source::GitHub, &dir),
            Err(PackError::NoRelease)
        ));
    }

    #[test]
    fn 試しの場所では_一覧もパックも_そこから取る() {
        let dir = Dir::new("trial");
        let root = "https://pkg.kinamoci.app/test/packs-1-1/packs/";
        let body = dictionary(json!({"name": "otaku"}));
        let site = Site::new(vec![
            (
                format!("{root}v1/index.json"),
                bytes(&index(1, &[entry("otaku", 1, &body)])),
            ),
            (format!("{root}v1/index.sigstore.json"), b"b".into()),
            (format!("{root}files/otaku/1/otaku.kmdic"), body),
        ]);
        let get = |u: &str, f, m, o: &mut dyn io::Write| site.get(u, f, m, o);
        let prove = |_: &str, _: &str| Ok(());
        let index =
            Index::fetch_at(root, Source::Pkg, Track::Stable, &dir.0, &get, &prove).unwrap();
        site.install(&index, "otaku", &dir).unwrap();
        assert_eq!(installed_version(&dir.0, "otaku"), Some(1));
    }

    #[test]
    fn 先行版は_先行版の一覧を読む() {
        let track = |v: &str| Track::of(&Version::parse(v).unwrap());
        assert_eq!(track("1.1.0"), Track::Stable);
        assert_eq!(track("1.1.0-rc.1"), Track::Rc);
        assert_eq!(track("1.1.0-alpha.2"), Track::Rc);

        let dir = Dir::new("rc");
        let mut body = index(7, &[]);
        body["release"] = json!("packs-rc-7");
        let list = json!([{"tag_name": "packs-rc-7", "draft": false, "prerelease": true, "html_url": "", "body": null, "assets": []},
            {"tag_name": "packs-9", "draft": false, "prerelease": true, "html_url": "", "body": null, "assets": []}]);
        let mut files = vec![(release::RELEASES_URL.into(), bytes(&list))];
        for base in [
            format!("{PKG_PREFIX}rc/v1/"),
            format!("{DOWNLOAD_PREFIX}packs-rc-7/"),
            // 正式な版の場所に、先行版の一覧を置かれたとき
            format!("{PKG_PREFIX}v1/"),
        ] {
            files.push((format!("{base}index.json"), bytes(&body)));
            files.push((format!("{base}index.sigstore.json"), b"b".into()));
        }
        let site = Site::new(files);
        let get = |u: &str, f, m, o: &mut dyn io::Write| site.get(u, f, m, o);
        let fetch = |source, track| Index::fetch_with(source, track, &dir.0, &get, &|_, _| Ok(()));
        fetch(Source::Pkg, Track::Rc).unwrap();
        fetch(Source::GitHub, Track::Rc).unwrap();
        // 通し番号は別々なので、正式な版に上げても「古い一覧」にならない
        assert_eq!(last_serial(&dir.0, Track::Rc), 7);
        assert_eq!(last_serial(&dir.0, Track::Stable), 0);
        assert!(matches!(
            fetch(Source::Pkg, Track::Stable),
            Err(PackError::BadIndex(_))
        ));
        assert!(Index::check(&bytes(&body), Track::Rc).is_ok());
        assert!(Index::check(&bytes(&body), Track::Stable).is_err());
    }

    #[test]
    fn pkg_につながらなければ_github_を案内する() {
        let dir = Dir::new("down");
        let e = Site::new(vec![]).index(Source::Pkg, &dir).unwrap_err();
        assert!(e.suggests_github());
        assert!(!PackError::Stale.suggests_github());
        assert!(!PackError::from(ModelError::Cancelled).suggests_github());
    }

    #[cfg(windows)]
    #[test]
    fn 使っている版は消さない() {
        let dir = Dir::new("inuse");
        let old = dir.0.join("otaku").join("1");
        fs::create_dir_all(&old).unwrap();
        fs::write(
            old.join("otaku.kmdic"),
            dictionary(json!({"name": "otaku"})),
        )
        .unwrap();
        let open = Dictionary::open(&old.join("otaku.kmdic")).unwrap();
        assert!(matches!(
            remove(&dir.0, "otaku"),
            Err(PackError::Fetch(ModelError::InUse))
        ));
        remove_older(&dir.0, "otaku", 2);
        assert_eq!(installed_version(&dir.0, "otaku"), Some(1));
        drop(open);
        remove_older(&dir.0, "otaku", 2);
        assert_eq!(installed_version(&dir.0, "otaku"), None);
    }
}
