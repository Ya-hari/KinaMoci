//! `sources.toml`(辞書の元データの一覧)の読み込みと、辞書パックの META の組み立て。

use std::collections::BTreeMap;
use std::error::Error;
use std::path::Path;

use serde::Deserialize;

/// `sources.toml` 全体。
// `#[derive(Deserialize)]` を付けると、serde が TOML の中身をこの構造体に詰めてくれる。
// フィールド名は TOML のキーと同じにする
#[derive(Debug, Deserialize)]
pub struct SourcesFile {
    /// 出典の ID(`mozc` など) → 出典
    // BTreeMap はキーの順に並ぶ HashMap。出力の順番を毎回同じにするために使う
    pub sources: BTreeMap<String, Source>,
}

/// 1つの出典。
#[derive(Debug, Clone, Deserialize)]
pub struct Source {
    pub name: String,
    pub homepage: String,
    pub revision: String,
    /// SPDX の書き方のライセンス
    pub license: String,
    pub attribution: String,
    /// 同梱が必要な文書(取得したファイルの中の相対パス)
    #[serde(default)]
    pub notices: Vec<String>,
}

impl SourcesFile {
    pub fn load(path: &Path) -> Result<SourcesFile, Box<dyn Error>> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("{} を読めません: {e}", path.display()))?;
        Ok(toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?)
    }

    pub fn get(&self, id: &str) -> Result<&Source, Box<dyn Error>> {
        self.sources
            .get(id)
            .ok_or_else(|| format!("sources.toml に [sources.{id}] がありません").into())
    }
}

/// 出典のライセンスを、パック全体のライセンス(SPDX の式)にまとめる。同じものは 1 つにして、`AND` でつなぐ。
///
/// パックには、出典ごとのライセンスがすべて及ぶので、`AND` にする(`OR` を含む式は、かっこで囲む)。
pub fn combined_license<'a>(licenses: impl IntoIterator<Item = &'a str>) -> String {
    let mut unique: Vec<&str> = Vec::new();
    for license in licenses {
        if !unique.contains(&license) {
            unique.push(license);
        }
    }
    let wrap = unique.len() > 1;
    unique
        .iter()
        .map(|l| {
            if wrap && l.contains(" OR ") {
                format!("({l})")
            } else {
                (*l).to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// 辞書パックの META の JSON を作る。
///
/// `sources` は (出典の ID, 出典, 取得したファイルのある場所) の組。
/// 出典の番号(エントリの `source`)は、この並びの何番目か。
/// 同梱が必要な文書は、本文ごと META に入れる。辞書ファイルだけでライセンスの一覧を出せるようにするため。
pub fn meta_json(
    name: &str,
    domain: &str,
    description: &str,
    sources: &[(&str, &Source, &Path)],
) -> Result<String, Box<dyn Error>> {
    let mut list = Vec::new();
    for (id, source, dir) in sources {
        let mut notices = Vec::new();
        for path in &source.notices {
            let full = dir.join(path);
            let text = std::fs::read_to_string(&full)
                .map_err(|e| format!("{} を読めません: {e}", full.display()))?;
            notices.push(serde_json::json!({ "path": path, "text": text }));
        }
        list.push(serde_json::json!({
            "id": id,
            "name": source.name,
            "homepage": source.homepage,
            "revision": source.revision,
            "license": source.license,
            "attribution": source.attribution,
            "notices": notices,
        }));
    }
    let meta = serde_json::json!({
        "format": "kinamoci-meta",
        "version": 0,
        "name": name,
        "domain": domain,
        "description": description,
        // パック全体のライセンス(出典のライセンスの `AND`)。一覧を出すときに使う
        "license": combined_license(sources.iter().map(|(_, source, _)| source.license.as_str())),
        "sources": list,
    });
    Ok(meta.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn licenses_are_combined_with_and_without_duplicates() {
        assert_eq!(combined_license(["MIT"]), "MIT");
        assert_eq!(
            combined_license(["CC-BY-SA-4.0", "MIT", "CC-BY-SA-4.0"]),
            "CC-BY-SA-4.0 AND MIT"
        );
        assert_eq!(
            combined_license(["Apache-2.0 OR MIT", "BSD-3-Clause"]),
            "(Apache-2.0 OR MIT) AND BSD-3-Clause"
        );
        assert_eq!(combined_license([]), "");
    }

    #[test]
    fn every_license_in_sources_toml_is_a_valid_spdx_expression() {
        // SPDX にないものは `LicenseRef-` で書く決まり。ライセンスの書き間違いを、ここで止める
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sources.toml");
        let file = SourcesFile::load(&path).unwrap();
        for (id, source) in &file.sources {
            let parsed = spdx::Expression::parse(&source.license);
            assert!(
                parsed.is_ok(),
                "[sources.{id}] のライセンス「{}」が SPDX の式として読めません: {:?}",
                source.license,
                parsed.err()
            );
            assert!(
                !source.attribution.trim().is_empty(),
                "[sources.{id}] に attribution がありません"
            );
            assert!(
                source.homepage.starts_with("https://"),
                "[sources.{id}] の homepage が https:// で始まっていません"
            );
            assert!(
                !source.revision.trim().is_empty(),
                "[sources.{id}] に revision がありません"
            );
        }
    }

    #[test]
    fn repository_sources_toml_is_valid() {
        // リポジトリの sources.toml が読めて、mozc の項目があること
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sources.toml");
        let file = SourcesFile::load(&path).unwrap();
        let mozc = file.get("mozc").unwrap();
        assert_eq!(mozc.revision.len(), 40);
        assert!(mozc.license.contains("NAIST-2003"));
        assert!(mozc.notices.contains(&"LICENSE".to_string()));
        let sudachi = file.get("sudachi").unwrap();
        assert!(sudachi.license.contains("Apache-2.0"));
        assert!(sudachi.notices.contains(&"LEGAL".to_string()));
    }
}
