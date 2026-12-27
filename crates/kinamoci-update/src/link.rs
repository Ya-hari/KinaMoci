//! 通知のボタンから届く `kinamoci:` のリンクを読む。
//!
//! 受け付けるのは「開く」(`kinamoci:open?v=0.6.0`)と「あとで」(`kinamoci:later?v=0.6.0`)だけ。
//! リンクはほかのアプリやページからも開けるので、入れる操作はリンクからは受け付けない。

use semver::Version;

use crate::channel::Stage;

/// リンクの長さの上限(これより長いものは読まない)
const MAX_LEN: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// 設定画面の更新のページを開く
    Open(Option<Version>),
    /// その版のことは、次の版まで知らせない
    Later(Version),
}

/// リンクを読む。決まりの外のものは `None`(何もしない)
pub fn parse_link(s: &str) -> Option<Link> {
    if s.len() > MAX_LEN {
        return None;
    }
    let rest = s
        .get(..9)
        .filter(|p| p.eq_ignore_ascii_case("kinamoci:"))
        .map(|_| &s[9..])?;
    let (action, query) = match rest.split_once('?') {
        Some((a, q)) => (a, Some(q)),
        None => (rest, None),
    };
    let version = match query {
        None => None,
        Some(q) => {
            let v = q.strip_prefix("v=")?;
            let v = Version::parse(v).ok()?;
            Stage::of(&v)?;
            Some(v)
        }
    };
    match action {
        "open" => Some(Link::Open(version)),
        "later" => version.map(Link::Later),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn 開くとあとで() {
        assert_eq!(
            parse_link("kinamoci:open?v=0.6.0"),
            Some(Link::Open(Some(v("0.6.0"))))
        );
        assert_eq!(parse_link("KinaMoci:open"), Some(Link::Open(None)));
        assert_eq!(
            parse_link("kinamoci:later?v=0.6.0-beta.1"),
            Some(Link::Later(v("0.6.0-beta.1")))
        );
        assert_eq!(
            parse_link("kinamoci:later?v=1.1.0-rc.1"),
            Some(Link::Later(v("1.1.0-rc.1")))
        );
    }

    #[test]
    fn ほかは受け付けない() {
        for s in [
            "kinamoci:install?v=0.6.0",
            "kinamoci:later",
            "kinamoci:open?v=../../x",
            "kinamoci:open?v=0.6.0&x=1",
            "kinamoci:open?url=https://example.com",
            "kinamoci:later?v=0.6.0-pre.1",
            "kinamoci://open",
            "https://example.com",
            "kinamoci",
            "",
        ] {
            assert_eq!(parse_link(s), None, "{s}");
        }
        assert_eq!(
            parse_link(&format!("kinamoci:open?v=0.6.0-alpha.{}", "1".repeat(100))),
            None
        );
        // 文字の途中で切れない
        assert_eq!(parse_link("きなもち:open"), None);
    }
}
