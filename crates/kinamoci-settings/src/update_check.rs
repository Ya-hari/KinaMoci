//! 更新の確かめの入り口と、「更新」のページ(`update_page.rs`)が使う、画面に依存しない処理。決まりは docs/dev/update.md。
//!
//! - `--check-update`: サインインのときに動く(インストーラーが Run に登録する)。
//!   本人の `HKCU\Software\KinaMoci` の `UpdateCheck` が 0 なら、つながずに終わる。
//!   新しい版があれば、打っている最中が終わるのを待ってから、Windows の通知で知らせる
//! - `--link <リンク>`: 通知のボタン(`kinamoci:open?v=…`・`kinamoci:later?v=…`)。
//!   リンクはどのアプリからも開けるので、1 つ目の引数が `--link` のときだけ受け付け、2 つ目だけを読む。
//!   「開く」は「更新」のページを開くだけで、入れる操作はしない

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kinamoci_update::{Candidate, Channel, Link, RELEASES_PAGE, State, UpdateError, Version};

use crate::open::Page;

/// 通知に出すアプリの ID(インストーラーが `AppUserModelId\Ya-hari.KinaMoci` に名前とアイコンを登録する)
#[cfg_attr(not(windows), allow(dead_code))]
const APP_ID: &str = "Ya-hari.KinaMoci";

/// キーボードとマウスが、これだけ止まっていたら「打っている最中ではない」とみなす
#[cfg_attr(not(windows), allow(dead_code))]
const IDLE_FOR: Duration = Duration::from_secs(10);
/// 打っている最中が、これより長く続いたら、今回は知らせない(次のサインインで、また知らせる)
#[cfg_attr(not(windows), allow(dead_code))]
const WAIT_AT_MOST: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    CheckUpdate,
    /// 読めたリンク。決まりの外のものは `Ignore`
    Link(Link),
    /// `--link` だったが、読めないリンク。何もしない
    Ignore,
}

/// 引数を読む。どちらも 1 つ目の引数のときだけ。ほかの引数(`--uninstall` など)より先に調べる
pub fn from_args(mut args: impl Iterator<Item = OsString>) -> Option<Request> {
    let first = args.next()?;
    if first == "--check-update" {
        return Some(Request::CheckUpdate);
    }
    if first == "--link" {
        // 2 つ目だけを読み、残りは捨てる
        let link = args.next().and_then(|a| a.into_string().ok());
        return Some(
            link.as_deref()
                .and_then(kinamoci_update::parse_link)
                .map_or(Request::Ignore, Request::Link),
        );
    }
    None
}

/// 行う。設定画面を開くときは、開くページを返す
pub fn run(request: Request) -> Option<Page> {
    match request {
        Request::CheckUpdate => check_update(),
        // 版は使わない。ページは、記録にある版か、開いたときに確かめた版を出す
        Request::Link(Link::Open(_)) => return Some(Page::Update),
        Request::Link(Link::Later(version)) => snooze(&version),
        Request::Ignore => {}
    }
    None
}

/// 「あとで」を記録する。次の版が出るまで、その版は知らせない
pub fn snooze(version: &Version) {
    let Some(path) = state_path() else { return };
    let mut state = State::load(&path);
    state.snooze(version);
    let _ = state.save(&path);
}

/// 今の UNIX 時刻(秒)
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// 確かめる設定か(`HKCU\Software\KinaMoci` の `UpdateCheck`)
pub fn enabled() -> bool {
    platform::update_check_enabled()
}

/// 確かめるかどうかを書く。インストーラーのチェック欄と同じ値
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    platform::set_update_check(enabled)
}

/// つないで確かめて、記録を書く。書いたあとの記録を返す
pub fn refresh(channel: Channel) -> Result<State, UpdateError> {
    let current = kinamoci_update::current_version();
    // 場所が分からないときは、書けないだけで、確かめた結果は返る
    let path = state_path().unwrap_or_default();
    kinamoci_update::background::refresh(&path, now(), || kinamoci_update::check(&current, channel))
}

/// ダウンロードした setup.exe の置き場所(`%LOCALAPPDATA%\KinaMoci\updates`)
fn updates_dir() -> Option<PathBuf> {
    state_path().map(|path| path.with_file_name("updates"))
}

/// 今入っている版以下の、ダウンロードした setup.exe を消す
pub fn remove_old_setups() {
    if let Some(dir) = updates_dir() {
        kinamoci_update::remove_installed(&dir, &kinamoci_update::current_version());
    }
}

/// 入れられなかったわけ
#[derive(Debug)]
pub enum InstallError {
    /// 置き場所が分からない
    NoFolder,
    Update(UpdateError),
    /// 確かめは通ったが、setup.exe を動かせなかった
    Open(std::io::Error),
}

/// setup.exe をダウンロードし、本物かを確かめて、通ったときだけ動かす。
/// 呼ぶのは、「ダウンロードして入れる」が押されたときだけ
pub fn download_and_open(
    candidate: &Candidate,
    on_progress: &mut dyn FnMut(u64),
) -> Result<(), InstallError> {
    let dir = updates_dir().ok_or(InstallError::NoFolder)?;
    let setup = kinamoci_update::download_and_verify(candidate, &dir, on_progress)
        .map_err(InstallError::Update)?;
    // 昇格はしない(インストーラーが、要るときに確認を出す)。前の選択は、インストーラーが引き継ぐ
    std::process::Command::new(setup)
        .spawn()
        .map(drop)
        .map_err(InstallError::Open)
}

/// `%LOCALAPPDATA%\KinaMoci\update-state.json`
pub fn state_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|dir| {
        PathBuf::from(dir)
            .join("KinaMoci")
            .join("update-state.json")
    })
}

/// 設定の `update.channel`。ない・読めないときは Stable
pub fn channel() -> Channel {
    kinamoci_ipc::settings::default_path()
        .and_then(|path| channel_in(&path))
        .unwrap_or_default()
}

pub(crate) fn channel_in(settings: &Path) -> Option<Channel> {
    let text = std::fs::read_to_string(settings).ok()?;
    // 手で直したファイルには、BOM が付いていることがある(`kinamoci_ipc::settings::load` と同じ)
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let root: serde_json::Value = serde_json::from_str(text).ok()?;
    Channel::parse(root.get("update")?.get("channel")?.as_str()?)
}

/// その版のリリースのページ
fn release_page(version: &Version) -> String {
    format!("{RELEASES_PAGE}/tag/v{version}")
}

/// リリースのページを、既定のブラウザで開く
pub fn open_release_page(version: &Version) {
    let _ = std::process::Command::new("explorer.exe")
        .arg(release_page(version))
        .spawn();
}

fn check_update() {
    if !platform::update_check_enabled() {
        return;
    }
    let Some(path) = state_path() else { return };
    let current = kinamoci_update::current_version();
    let channel = channel();
    let _ = kinamoci_update::background::run(
        &path,
        now(),
        || kinamoci_update::check(&current, channel),
        |c| platform::wait_until_idle() && platform::notify(&c.version),
    );
}

/// 通知の中身(XML)。版は semver なので記号は `.`・`-`・`+` だけだが、念のため直す
#[cfg_attr(not(windows), allow(dead_code))]
fn toast_xml(version: &Version) -> String {
    let v = escape(&version.to_string());
    format!(
        r#"<toast launch="kinamoci:open?v={v}" activationType="protocol">
  <visual>
    <binding template="ToastGeneric">
      <text>KinaMoci {v} が出ました</text>
      <text>「開く」で、変わったところを見られます。入れるのは、自分で入れたときだけです。</text>
    </binding>
  </visual>
  <actions>
    <action content="開く" activationType="protocol" arguments="kinamoci:open?v={v}"/>
    <action content="あとで" activationType="protocol" arguments="kinamoci:later?v={v}"/>
  </actions>
</toast>"#
    )
}

#[cfg_attr(not(windows), allow(dead_code))]
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(windows)]
mod platform {
    use std::time::{Duration, Instant};

    use kinamoci_update::Version;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD, RegGetValueW, RegSetKeyValueW,
    };
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    use windows::core::{HSTRING, w};

    use super::{APP_ID, IDLE_FOR, WAIT_AT_MOST, toast_xml};

    /// `HKCU\Software\KinaMoci` の `UpdateCheck`。値がない・読めないときは「確かめる」
    pub fn update_check_enabled() -> bool {
        let mut value = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: 書き先は u32 1 つで、大きさも渡している
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!("Software\\KinaMoci"),
                w!("UpdateCheck"),
                RRF_RT_REG_DWORD,
                None,
                Some((&raw mut value).cast()),
                Some(&raw mut size),
            )
        };
        status != ERROR_SUCCESS || value != 0
    }

    /// `UpdateCheck` を書く(キーがなければ作る)
    pub fn set_update_check(enabled: bool) -> Result<(), String> {
        let value = u32::from(enabled);
        // SAFETY: 渡すのは u32 1 つで、大きさも渡している
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                w!("Software\\KinaMoci"),
                w!("UpdateCheck"),
                REG_DWORD.0,
                Some((&raw const value).cast()),
                std::mem::size_of::<u32>() as u32,
            )
        };
        status.ok().map_err(|e| e.to_string())
    }

    /// 最後にキーボードかマウスを使ってからの時間
    fn idle_time() -> Option<Duration> {
        let mut info = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        // SAFETY: cbSize を入れた LASTINPUTINFO を渡す
        if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
            return None;
        }
        // SAFETY: 引数のない関数。どちらも 49.7 日で一周するので、差は wrapping で取る
        let now = unsafe { GetTickCount() };
        Some(Duration::from_millis(u64::from(
            now.wrapping_sub(info.dwTime),
        )))
    }

    /// 打っている最中が終わるまで待つ。長く続いたら `false`(今回は知らせない)
    pub fn wait_until_idle() -> bool {
        let start = Instant::now();
        loop {
            match idle_time() {
                Some(idle) if idle >= IDLE_FOR => return true,
                // 読めないときは待たない(通知はアプリの邪魔をしない形で出る)
                None => return true,
                Some(_) => {}
            }
            if start.elapsed() >= WAIT_AT_MOST {
                return false;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    /// Windows の通知を出す。出せたら `true`
    pub fn notify(version: &Version) -> bool {
        show(version).is_ok()
    }

    fn show(version: &Version) -> windows::core::Result<()> {
        // SAFETY: このスレッドで 1 回だけ。すでに初期化されていてもエラーで返るだけ
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(toast_xml(version)))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?
            .Show(&toast)?;
        // 出し終える前にプロセスが終わらないように、少しだけ待つ(未確認: 待たなくても出るかもしれない)
        std::thread::sleep(Duration::from_secs(2));
        Ok(())
    }
}

#[cfg(not(windows))]
mod platform {
    use kinamoci_update::Version;

    /// Windows のほかでは、確かめない(更新は Windows のインストーラーだけ)
    pub fn update_check_enabled() -> bool {
        false
    }

    pub fn set_update_check(_enabled: bool) -> Result<(), String> {
        Err("Windows だけの設定です".into())
    }

    pub fn wait_until_idle() -> bool {
        false
    }

    pub fn notify(_version: &Version) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> impl Iterator<Item = OsString> {
        list.iter()
            .map(OsString::from)
            .collect::<Vec<_>>()
            .into_iter()
    }

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn 一つ目の引数のときだけ受け付ける() {
        assert_eq!(
            from_args(args(&["--check-update"])),
            Some(Request::CheckUpdate)
        );
        assert_eq!(
            from_args(args(&["--link", "kinamoci:later?v=0.6.0"])),
            Some(Request::Link(Link::Later(v("0.6.0"))))
        );
        assert_eq!(
            from_args(args(&["--page", "about", "--check-update"])),
            None
        );
        assert_eq!(
            from_args(args(&["--page", "x", "--link", "kinamoci:open"])),
            None
        );
        assert_eq!(from_args(args(&[])), None);
    }

    #[test]
    fn リンクは二つ目だけを読み残りは捨てる() {
        // 引用符で引数を足されても、`--uninstall` などには進まない
        assert_eq!(
            from_args(args(&["--link", "kinamoci:open", "--uninstall", "all"])),
            Some(Request::Link(Link::Open(None)))
        );
        assert_eq!(
            from_args(args(&["--link", "kinamoci:install?v=0.6.0"])),
            Some(Request::Ignore)
        );
        assert_eq!(from_args(args(&["--link"])), Some(Request::Ignore));
    }

    #[test]
    fn リリースのページ() {
        assert_eq!(
            release_page(&v("0.6.0-beta.1")),
            format!("{RELEASES_PAGE}/tag/v0.6.0-beta.1")
        );
    }

    #[test]
    fn 開くリンクは更新のページを開く() {
        assert_eq!(
            run(Request::Link(Link::Open(Some(v("0.6.0"))))),
            Some(Page::Update)
        );
        assert_eq!(run(Request::Link(Link::Open(None))), Some(Page::Update));
        assert_eq!(run(Request::Ignore), None);
    }

    #[test]
    fn 通知の中身() {
        let xml = toast_xml(&v("0.6.0"));
        assert!(xml.contains(r#"arguments="kinamoci:open?v=0.6.0""#));
        assert!(xml.contains(r#"arguments="kinamoci:later?v=0.6.0""#));
        // 中身から読み直せるリンクだけを使う
        for link in ["kinamoci:open?v=0.6.0", "kinamoci:later?v=0.6.0"] {
            assert!(kinamoci_update::parse_link(link).is_some());
        }
        assert_eq!(escape(r#"<a&"'>"#), "&lt;a&amp;&quot;&apos;&gt;");
    }
}
