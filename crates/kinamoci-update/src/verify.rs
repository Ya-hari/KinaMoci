//! ダウンロードしたファイルが本物かを確かめる。
//!
//! 1. `SHA256SUMS.txt` の値と、ファイルのハッシュが合うか
//! 2. 来歴の証明(sigstore の束)で、このリポジトリの決まったワークフローが `main` から作ったものか
//!
//! 鍵の一覧(sigstore の trusted root)は、プログラムに埋め込んだものだけを使い、ネットにはつながない。

use std::fmt;
use std::io::Read;
use std::path::Path;

use sha2::{Digest, Sha256};
use sigstore_verify::error::{CertificateError, TransparencyLogError};
use sigstore_verify::trust_root::{SIGSTORE_PRODUCTION_TRUSTED_ROOT, TrustedRoot};
use sigstore_verify::types::{Bundle, Sha256Hash};
use sigstore_verify::{Error as SigError, VerificationPolicy, Verifier};

/// 証明を作ってよいワークフロー(`main` から動いたものだけ)。
/// prerelease.yml は Alpha・RC の版を出すワークフロー(docs/dev/release.md)
pub const ALLOWED_SIGNERS: &[&str] = &[
    "https://github.com/Ya-hari/KinaMoci-ime/.github/workflows/release.yml@refs/heads/main",
    "https://github.com/Ya-hari/KinaMoci-ime/.github/workflows/prerelease.yml@refs/heads/main",
];
/// モデルのリリース(`voice-v1` など)を作るワークフロー。setup.exe の証明には使わせない
pub const MODEL_SIGNERS: &[&str] =
    &["https://github.com/Ya-hari/KinaMoci-ime/.github/workflows/model.yml@refs/heads/main"];
/// 辞書パックの一覧を作るワークフロー。setup.exe やモデルの証明には使わせない
pub const PACK_SIGNERS: &[&str] =
    &["https://github.com/Ya-hari/KinaMoci-ime/.github/workflows/packs.yml@refs/heads/main"];
/// GitHub Actions の証明の発行元
pub const ISSUER: &str = "https://token.actions.githubusercontent.com";

/// 確かめられなかったわけ
#[derive(Debug)]
pub enum VerifyError {
    /// ファイルを読めない
    Io(std::io::Error),
    /// `SHA256SUMS.txt` に、このファイルの行がない
    NotListed,
    /// ハッシュが合わない
    HashMismatch,
    /// 証明の束を読めない
    BadBundle(String),
    /// 証明が合わない(偽物の恐れ)
    Forged(String),
    /// 埋め込んだ鍵の一覧が古くて、確かめられない(手で入れてもらう)
    TrustRootOutdated(String),
}

impl VerifyError {
    /// 埋め込んだ鍵が古いせいかもしれないもの。画面で「手で入れてください」とリリースのページを案内する
    pub fn suggests_manual_install(&self) -> bool {
        matches!(self, Self::TrustRootOutdated(_))
    }
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "ファイルを読めません: {e}"),
            Self::NotListed => f.write_str("SHA256SUMS.txt に、このファイルがありません"),
            Self::HashMismatch => f.write_str("ハッシュが合いません"),
            Self::BadBundle(e) => write!(f, "証明の束を読めません: {e}"),
            Self::Forged(e) => write!(f, "来歴の証明が合いません: {e}"),
            Self::TrustRootOutdated(e) => write!(f, "確かめるための鍵が古い可能性があります: {e}"),
        }
    }
}

impl std::error::Error for VerifyError {}

impl From<std::io::Error> for VerifyError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// `SHA256SUMS.txt` から、そのファイルのハッシュ(小文字の 16 進)を探す。`\r\n` の行も読む
pub fn expected_hash(sums: &str, file_name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, name) = line.trim_end_matches('\r').split_once("  ")?;
        let name = name.strip_prefix('*').unwrap_or(name);
        (name == file_name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

/// ファイルの SHA-256(小文字の 16 進)
pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

/// 中身の SHA-256(小文字の 16 進)
pub fn sha256_bytes(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// ハッシュと来歴の両方を確かめる。`file_name` は `SHA256SUMS.txt` に書かれた名前
pub fn verify_download(
    path: &Path,
    file_name: &str,
    sums: &str,
    bundle_json: &str,
) -> Result<(), VerifyError> {
    let expected = expected_hash(sums, file_name).ok_or(VerifyError::NotListed)?;
    let actual = sha256_file(path)?;
    if actual != expected {
        return Err(VerifyError::HashMismatch);
    }
    // ファイルは、いま読んだハッシュで確かめる(もう一度読まない)
    verify_provenance(&actual, bundle_json)
}

/// 来歴の証明だけを、ファイルの SHA-256(16 進)で確かめる
pub fn verify_provenance(sha256_hex: &str, bundle_json: &str) -> Result<(), VerifyError> {
    verify_provenance_by(sha256_hex, bundle_json, ALLOWED_SIGNERS)
}

/// 証明を作ってよいワークフローを決めて、確かめる
pub fn verify_provenance_by(
    sha256_hex: &str,
    bundle_json: &str,
    signers: &[&str],
) -> Result<(), VerifyError> {
    verify_provenance_with_root(
        sha256_hex,
        bundle_json,
        signers,
        SIGSTORE_PRODUCTION_TRUSTED_ROOT,
    )
}

fn verify_provenance_with_root(
    sha256_hex: &str,
    bundle_json: &str,
    signers: &[&str],
    root_json: &str,
) -> Result<(), VerifyError> {
    let digest = Sha256Hash::from_hex(sha256_hex).map_err(|_| VerifyError::HashMismatch)?;
    let bundle =
        Bundle::from_json(bundle_json).map_err(|e| VerifyError::BadBundle(e.to_string()))?;
    let root = TrustedRoot::from_json(root_json)
        .map_err(|e| VerifyError::TrustRootOutdated(e.to_string()))?;
    let verifier =
        Verifier::new(&root).map_err(|e| VerifyError::TrustRootOutdated(e.to_string()))?;
    let mut mismatch = None;
    for signer in signers {
        let policy = VerificationPolicy::new(*signer, ISSUER);
        match verifier.verify(digest, &bundle, &policy) {
            Ok(_) => return Ok(()),
            // 作り手が違うだけなら、次の作り手で試す
            Err(e @ SigError::IdentityMismatch { .. }) => mismatch = Some(e),
            Err(e) => return Err(classify(e)),
        }
    }
    Err(classify(mismatch.expect("signers は空でない")))
}

/// 鍵の一覧が古いときに出るもの(知らない公開の記録、証明書をたどれない)は、手で入れてもらう。
/// それ以外は偽物の恐れとして扱う。どちらでも、ファイルは使わない
fn classify(e: SigError) -> VerifyError {
    let outdated = matches!(
        e,
        SigError::TransparencyLog(
            TransparencyLogError::UnknownLog { .. } | TransparencyLogError::LogKeyNotValidAt { .. }
        ) | SigError::Certificate(
            CertificateError::NoValidAuthority { .. } | CertificateError::ChainInvalid(_)
        )
    );
    match e {
        SigError::ArtifactRead(io) => VerifyError::Io(io),
        SigError::InvalidBundle(_) | SigError::UnsupportedBundle(_) | SigError::Bundle(_) => {
            VerifyError::BadBundle(e.to_string())
        }
        _ if outdated => VerifyError::TrustRootOutdated(e.to_string()),
        _ => VerifyError::Forged(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUMS: &str = "cb7d84eaf3e35a33c15bc754a793387ed2a73ebc8bcaa3ea2ba06810bc43424a  KinaMoci-0.5.0-windows-x64.zip\r\n1A8D985510FBE4E99153969F3280D3F68ADEEEE84EB22CA7D8C5BE308D49B17E  KinaMoci-0.5.0-setup.exe\r\n";

    #[test]
    fn sums_から探す() {
        assert_eq!(
            expected_hash(SUMS, "KinaMoci-0.5.0-setup.exe").as_deref(),
            Some("1a8d985510fbe4e99153969f3280d3f68adeeee84eb22ca7d8c5be308d49b17e")
        );
        assert!(expected_hash(SUMS, "KinaMoci-0.5.0-windows-x64.zip").is_some());
        assert_eq!(expected_hash(SUMS, "setup.exe"), None);
        assert_eq!(
            expected_hash("abc  KinaMoci-0.5.0-setup.exe", "KinaMoci-0.5.0-setup.exe"),
            None
        );
    }

    #[test]
    fn ハッシュ() {
        let dir = std::env::temp_dir().join(format!("kinamoci-update-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.txt");
        std::fs::write(&f, b"abc").unwrap();
        assert_eq!(
            sha256_file(&f).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let sums = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  a.txt\n";
        // ハッシュは合うが、束が読めない
        assert!(matches!(
            verify_download(&f, "a.txt", sums, "{}"),
            Err(VerifyError::BadBundle(_))
        ));
        std::fs::write(&f, b"abd").unwrap();
        assert!(matches!(
            verify_download(&f, "a.txt", sums, "{}"),
            Err(VerifyError::HashMismatch)
        ));
        assert!(matches!(
            verify_download(&f, "b.txt", sums, "{}"),
            Err(VerifyError::NotListed)
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 0.5.0 の本物の束(GitHub の証明の API から取ったもの。公開されている)
    const BUNDLE_050: &str = include_str!("../tests/data/KinaMoci-0.5.0.sigstore.json");
    const SETUP_050: &str = "1a8d985510fbe4e99153969f3280d3f68adeeee84eb22ca7d8c5be308d49b17e";
    const ZIP_050: &str = "cb7d84eaf3e35a33c15bc754a793387ed2a73ebc8bcaa3ea2ba06810bc43424a";

    #[test]
    fn 本物の束で確かめる() {
        verify_provenance(SETUP_050, BUNDLE_050).unwrap();
        verify_provenance(ZIP_050, BUNDLE_050).unwrap();
    }

    #[test]
    fn 違うファイルは偽物() {
        let other = "0".repeat(64);
        assert!(matches!(
            verify_provenance(&other, BUNDLE_050),
            Err(VerifyError::Forged(_))
        ));
    }

    #[test]
    fn ほかのワークフローでは_setup_の証明を認めない() {
        for signers in [MODEL_SIGNERS, PACK_SIGNERS] {
            assert!(matches!(
                verify_provenance_by(SETUP_050, BUNDLE_050, signers),
                Err(VerifyError::Forged(_))
            ));
        }
    }

    #[test]
    fn 署名を壊した束は偽物() {
        let mut b: serde_json::Value = serde_json::from_str(BUNDLE_050).unwrap();
        let sig = b["dsseEnvelope"]["signatures"][0]["sig"]
            .as_str()
            .unwrap()
            .to_owned();
        let broken = format!(
            "{}{}",
            if sig.starts_with('A') { 'B' } else { 'A' },
            &sig[1..]
        );
        b["dsseEnvelope"]["signatures"][0]["sig"] = broken.into();
        let r = verify_provenance(SETUP_050, &b.to_string());
        assert!(matches!(r, Err(VerifyError::Forged(_))), "{r:?}");
    }

    #[test]
    fn 埋め込んだ鍵が古いと_手で入れる案内になる() {
        // 本番の鍵を知らない一覧(sigstore の staging)を、古い一覧の代わりに使う
        let r = verify_provenance_with_root(
            SETUP_050,
            BUNDLE_050,
            ALLOWED_SIGNERS,
            sigstore_verify::trust_root::SIGSTORE_STAGING_TRUSTED_ROOT,
        );
        let e = r.unwrap_err();
        assert!(e.suggests_manual_install(), "{e:?}");
    }

    #[test]
    fn 鍵が古いときは_手で入れる案内() {
        assert!(VerifyError::TrustRootOutdated(String::new()).suggests_manual_install());
        assert!(!VerifyError::Forged(String::new()).suggests_manual_install());
        assert!(!VerifyError::HashMismatch.suggests_manual_install());
    }
}
