//! 更新の通道(Stable / RC / Alpha)と、版の名前の読み方。

use semver::Version;

/// どの版まで知らせるか。設定の `update.channel`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Channel {
    /// 正式な版だけ(既定)
    #[default]
    Stable,
    /// 正式な版と `-rc.N`。設定に書く文字は、前の版(1.0.0 まで)と行き来できるように `beta` のまま
    Rc,
    /// 正式な版と `-rc.N` と `-alpha.N`
    Alpha,
}

impl Channel {
    /// 設定の文字(`stable`・`beta`・`alpha`)から。ほかの文字なら `None`
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "stable" => Some(Self::Stable),
            "beta" => Some(Self::Rc),
            "alpha" => Some(Self::Alpha),
            _ => None,
        }
    }

    /// 設定に書く文字
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Rc => "beta",
            Self::Alpha => "alpha",
        }
    }

    /// この通道で、その版を知らせてよいか。
    /// 先行版の印は `alpha.N`・`rc.N` と、前に使っていた `beta.N`(N は数)だけを認め、ほかの印の版は、どの通道でも知らせない
    pub fn accepts(self, version: &Version) -> bool {
        match Stage::of(version) {
            Some(Stage::Stable) => true,
            Some(Stage::Rc | Stage::Beta) => matches!(self, Self::Rc | Self::Alpha),
            Some(Stage::Alpha) => self == Self::Alpha,
            None => false,
        }
    }
}

/// 版の段階
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Stable,
    /// 正式版の候補
    Rc,
    /// 今は作らない。前の名前の版を読むためだけに残す
    Beta,
    Alpha,
}

impl Stage {
    /// 版の印から段階を読む。決まりの外の印(`pre.1`、`rc` だけ、ビルドの印つき)なら `None`
    pub fn of(version: &Version) -> Option<Self> {
        if !version.build.is_empty() {
            return None;
        }
        let pre = version.pre.as_str();
        if pre.is_empty() {
            return Some(Self::Stable);
        }
        let (label, number) = pre.split_once('.')?;
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        match label {
            "rc" => Some(Self::Rc),
            "beta" => Some(Self::Beta),
            "alpha" => Some(Self::Alpha),
            _ => None,
        }
    }
}

/// タグ(`v1.0.0`・`v1.1.0-rc.1`)から版を読む。`v` のないタグや、読めないタグは `None`
pub fn version_from_tag(tag: &str) -> Option<Version> {
    let v = Version::parse(tag.strip_prefix('v')?).ok()?;
    Stage::of(&v).map(|_| v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn 先行版の順は_alpha_beta_rc_正式() {
        assert!(v("0.6.0-alpha.3") < v("0.6.0-beta.1"));
        assert!(v("0.6.0-beta.2") < v("0.6.0-rc.1"));
        assert!(v("0.6.0-rc.9") < v("0.6.0-rc.10"));
        assert!(v("0.6.0-rc.10") < v("0.6.0"));
        assert!(v("0.6.0-alpha.9") < v("0.6.0-alpha.10"));
        assert!(v("0.5.1") < v("0.6.0-alpha.1"));
    }

    #[test]
    fn 通道ごとに知らせる版() {
        let stable = v("0.6.0");
        let rc = v("0.6.0-rc.1");
        let beta = v("0.6.0-beta.1");
        let alpha = v("0.6.0-alpha.1");
        assert!(Channel::Stable.accepts(&stable));
        assert!(!Channel::Stable.accepts(&rc));
        assert!(!Channel::Stable.accepts(&beta));
        assert!(!Channel::Stable.accepts(&alpha));
        assert!(Channel::Rc.accepts(&stable));
        assert!(Channel::Rc.accepts(&rc));
        assert!(Channel::Rc.accepts(&beta));
        assert!(!Channel::Rc.accepts(&alpha));
        assert!(Channel::Alpha.accepts(&alpha));
        assert!(Channel::Alpha.accepts(&rc));
        assert!(Channel::Alpha.accepts(&beta));
        assert!(Channel::Alpha.accepts(&stable));
    }

    #[test]
    fn 決まりの外の印は知らせない() {
        for s in [
            "0.6.0-pre.1",
            "0.6.0-rc",
            "0.6.0-rc.x",
            "0.6.0-rc.1.2",
            "0.6.0-rc1",
            "0.6.0-RC.1",
            "0.6.0-beta",
            "0.6.0-beta.x",
            "0.6.0-beta.1.2",
            "0.6.0+build.1",
        ] {
            assert!(!Channel::Alpha.accepts(&v(s)), "{s}");
        }
    }

    #[test]
    fn タグから版を読む() {
        assert_eq!(version_from_tag("v0.6.0-beta.2"), Some(v("0.6.0-beta.2")));
        assert_eq!(version_from_tag("v1.1.0-rc.1"), Some(v("1.1.0-rc.1")));
        assert_eq!(version_from_tag("0.6.0"), None);
        assert_eq!(version_from_tag("v0.6"), None);
        assert_eq!(version_from_tag("v0.6.0-pre.1"), None);
    }

    #[test]
    fn 設定の文字() {
        for c in [Channel::Stable, Channel::Rc, Channel::Alpha] {
            assert_eq!(Channel::parse(c.as_str()), Some(c));
        }
        // Beta を選んでいた人は、RC になる。書く文字は、前の版が読める `beta` のまま
        assert_eq!(Channel::parse("beta"), Some(Channel::Rc));
        assert_eq!(Channel::Rc.as_str(), "beta");
        assert_eq!(Channel::parse("rc"), None);
        assert_eq!(Channel::parse("Stable"), None);
        assert_eq!(Channel::default(), Channel::Stable);
    }
}
