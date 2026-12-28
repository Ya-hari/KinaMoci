//! GitHub のリリースの一覧(`GET /repos/{owner}/{repo}/releases`)を読み、知らせる版を選ぶ。

use semver::Version;
use serde::{Deserialize, Serialize};

use crate::channel::{Channel, Stage, version_from_tag};

/// リリースの一覧を読む URL。読むだけで、こちらから送るものはない
pub const RELEASES_URL: &str =
    "https://api.github.com/repos/Ya-hari/KinaMoci-ime/releases?per_page=100";
/// 添付のファイルの URL は、ここで始まるものだけを使う
pub const DOWNLOAD_PREFIX: &str = "https://github.com/Ya-hari/KinaMoci-ime/releases/download/";
/// リリースのページ(手で入れるときの案内)
pub const RELEASES_PAGE: &str = "https://github.com/Ya-hari/KinaMoci-ime/releases";

/// 一覧の 1 件(使うところだけ)
#[derive(Clone, Debug, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// 添付のファイル
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub browser_download_url: String,
}

/// 知らせる版と、入れるのに要るファイル
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Candidate {
    pub version: Version,
    pub tag: String,
    /// リリースのページ
    pub page_url: String,
    /// 説明文(Markdown のまま)
    pub notes: String,
    pub setup: Asset,
    pub sums: Asset,
    pub bundle: Asset,
}

/// 一覧の JSON を読む
pub fn parse_releases(json: &str) -> serde_json::Result<Vec<Release>> {
    serde_json::from_str(json)
}

/// 今の版より新しく、通道で認められ、ファイルがそろっている版のうち、いちばん新しいものを選ぶ。
/// 古い版には戻さない(Alpha から Stable に切り替えても、今より新しい Stable が出るまで知らせない)
pub fn pick(releases: &[Release], current: &Version, channel: Channel) -> Option<Candidate> {
    releases
        .iter()
        .filter_map(|r| candidate(r, channel))
        .filter(|c| c.version > *current)
        .max_by(|a, b| a.version.cmp(&b.version))
}

fn candidate(r: &Release, channel: Channel) -> Option<Candidate> {
    if r.draft {
        return None;
    }
    let version = version_from_tag(&r.tag_name)?;
    // 先行版の印と、GitHub の「先行リリース」の印が食い違うものは使わない
    if (Stage::of(&version)? != Stage::Stable) != r.prerelease || !channel.accepts(&version) {
        return None;
    }
    let find = |name: String| {
        r.assets
            .iter()
            .find(|a| {
                a.name == name
                    && a.browser_download_url == format!("{DOWNLOAD_PREFIX}{}/{name}", r.tag_name)
            })
            .cloned()
    };
    // 作っている途中(添付がそろっていない)のリリースは選ばない
    Some(Candidate {
        setup: find(format!("KinaMoci-{version}-setup.exe"))?,
        sums: find("SHA256SUMS.txt".to_owned())?,
        bundle: find(format!("KinaMoci-{version}.sigstore.json"))?,
        page_url: if r.html_url.starts_with(RELEASES_PAGE) {
            r.html_url.clone()
        } else {
            RELEASES_PAGE.to_owned()
        },
        notes: r.body.clone().unwrap_or_default(),
        tag: r.tag_name.clone(),
        version,
    })
}

#[cfg(test)]
impl Candidate {
    /// テスト用の、中身のない版
    pub(crate) fn for_test(v: &str) -> Self {
        let asset = |name: &str| Asset {
            name: name.to_owned(),
            size: 1,
            browser_download_url: String::new(),
        };
        Self {
            version: Version::parse(v).unwrap(),
            tag: format!("v{v}"),
            page_url: RELEASES_PAGE.to_owned(),
            notes: String::new(),
            setup: asset("setup.exe"),
            sums: asset("SHA256SUMS.txt"),
            bundle: asset("bundle"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, prerelease: bool, files: &[&str]) -> Release {
        Release {
            tag_name: tag.to_owned(),
            draft: false,
            prerelease,
            html_url: format!("{RELEASES_PAGE}/tag/{tag}"),
            body: Some("notes".to_owned()),
            assets: files
                .iter()
                .map(|f| Asset {
                    name: (*f).to_owned(),
                    size: 1,
                    browser_download_url: format!("{DOWNLOAD_PREFIX}{tag}/{f}"),
                })
                .collect(),
        }
    }

    fn full(tag: &str, prerelease: bool) -> Release {
        let v = tag.trim_start_matches('v');
        release(
            tag,
            prerelease,
            &[
                &format!("KinaMoci-{v}-setup.exe"),
                &format!("KinaMoci-{v}-windows-x64.zip"),
                "SHA256SUMS.txt",
                &format!("KinaMoci-{v}.sigstore.json"),
            ],
        )
    }

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    fn list() -> Vec<Release> {
        vec![
            full("v0.6.0-alpha.2", true),
            full("v0.6.0-beta.1", true),
            full("v0.6.0-alpha.1", true),
            full("v0.5.2", false),
            full("v0.5.1", false),
        ]
    }

    #[test]
    fn 通道ごとに一番新しい版を選ぶ() {
        let now = v("0.5.1");
        assert_eq!(pick(&list(), &now, Channel::Stable).unwrap().tag, "v0.5.2");
        assert_eq!(
            pick(&list(), &now, Channel::Rc).unwrap().tag,
            "v0.6.0-beta.1"
        );
        assert_eq!(
            pick(&list(), &now, Channel::Alpha).unwrap().tag,
            "v0.6.0-beta.1"
        );
    }

    #[test]
    fn rc_は_rc_と_alpha_の人に知らせる() {
        let mut l = list();
        l.push(full("v0.6.0-rc.2", true));
        l.push(full("v0.6.0-rc.10", true));
        l.push(full("v0.7.0-alpha.1", true));
        let now = v("0.5.1");
        let tag = |now: &Version, channel| pick(&l, now, channel).map(|c| c.tag);
        assert_eq!(tag(&now, Channel::Stable).unwrap(), "v0.5.2");
        assert_eq!(tag(&now, Channel::Rc).unwrap(), "v0.6.0-rc.10");
        assert_eq!(tag(&now, Channel::Alpha).unwrap(), "v0.7.0-alpha.1");
        // alpha・rc を入れている人に、次の rc と正式な版を知らせる
        assert_eq!(
            tag(&v("0.6.0-alpha.2"), Channel::Rc).unwrap(),
            "v0.6.0-rc.10"
        );
        assert_eq!(tag(&v("0.6.0-rc.10"), Channel::Rc), None);
        l.push(full("v0.6.0", false));
        for channel in [Channel::Stable, Channel::Rc] {
            assert_eq!(pick(&l, &v("0.6.0-rc.10"), channel).unwrap().tag, "v0.6.0");
        }
    }

    #[test]
    fn 今より新しくなければ知らせない_古い版には戻さない() {
        assert_eq!(pick(&list(), &v("0.5.2"), Channel::Stable), None);
        // Alpha の版を入れたまま Stable に切り替えた
        assert_eq!(pick(&list(), &v("0.6.0-alpha.2"), Channel::Stable), None);
        assert_eq!(pick(&list(), &v("0.6.0-beta.1"), Channel::Alpha), None);
    }

    #[test]
    fn 添付がそろっていない版は選ばない() {
        let mut l = list();
        l.insert(
            0,
            release(
                "v0.5.3",
                false,
                &["KinaMoci-0.5.3-setup.exe", "SHA256SUMS.txt"],
            ),
        );
        assert_eq!(
            pick(&l, &v("0.5.1"), Channel::Stable).unwrap().tag,
            "v0.5.2"
        );
    }

    #[test]
    fn 下書きと_印が食い違う版は選ばない() {
        let mut draft = full("v0.5.3", false);
        draft.draft = true;
        let mismatched = full("v0.5.4", true);
        let mismatched_pre = full("v0.6.0-beta.2", false);
        let l = vec![draft, mismatched, mismatched_pre, full("v0.5.2", false)];
        assert_eq!(pick(&l, &v("0.5.1"), Channel::Alpha).unwrap().tag, "v0.5.2");
    }

    #[test]
    fn ほかの場所を指す添付は使わない() {
        let mut r = full("v0.5.3", false);
        r.assets[0].browser_download_url =
            "https://example.com/KinaMoci-0.5.3-setup.exe".to_owned();
        assert_eq!(pick(&[r], &v("0.5.1"), Channel::Stable), None);
    }

    #[test]
    fn ページの_url_がほかの場所なら_リリースのページにする() {
        let mut r = full("v0.5.3", false);
        r.html_url = "https://example.com/".to_owned();
        assert_eq!(
            pick(&[r], &v("0.5.1"), Channel::Stable).unwrap().page_url,
            RELEASES_PAGE
        );
    }

    #[test]
    fn 一覧の_json_を読む() {
        let json = r#"[{"tag_name":"v0.5.1","draft":false,"prerelease":false,"html_url":"https://github.com/Ya-hari/KinaMoci-ime/releases/tag/v0.5.1","body":null,
            "assets":[{"name":"SHA256SUMS.txt","size":189,"browser_download_url":"https://github.com/Ya-hari/KinaMoci-ime/releases/download/v0.5.1/SHA256SUMS.txt","id":1}],"id":2}]"#;
        let l = parse_releases(json).unwrap();
        assert_eq!(l[0].assets[0].size, 189);
        assert_eq!(l[0].body, None);
    }
}
