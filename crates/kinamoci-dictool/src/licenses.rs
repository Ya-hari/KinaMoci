//! 辞書パック(`.kmdic`・`.kmcon`・`.kmlm`)と、モデル(`.gguf`)の META から、ライセンスの一覧を出す(`licenses`)。
//!
//! 配るときに、どのパックが、どの元データの、どのライセンスで、どんな表示と文書の同梱が要るかを、
//! パックのファイルだけから読めるようにする。パックごとのライセンスが、コードのライセンスと別であることの確認にも使う。

use std::collections::BTreeSet;
use std::error::Error;
use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};

use kinamoci_dict::ngram::NgramModel;
use kinamoci_dict::{Connection, Dictionary};
use serde_json::Value;

use crate::model;
use crate::sources::combined_license;

/// 出力の形。
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Format {
    Text,
    Markdown,
    Json,
}

/// 1 つの出典。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceInfo {
    pub id: String,
    pub name: String,
    pub homepage: String,
    pub revision: String,
    pub license: String,
    pub attribution: String,
    /// 同梱が必要な文書(パス, 本文)
    pub notices: Vec<(String, String)>,
}

/// 1 つのパック。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackInfo {
    pub path: PathBuf,
    /// 辞書・連接表・語のつながりの統計・かな漢字変換のモデル
    pub kind: &'static str,
    pub name: String,
    /// パック全体のライセンス
    pub license: String,
    pub sources: Vec<SourceInfo>,
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or("").to_string()
}

/// META の JSON から、パックの情報を作る。
pub fn parse_meta(path: &Path, kind: &'static str, meta_json: &str) -> PackInfo {
    let meta: Value = serde_json::from_str(meta_json).unwrap_or_default();
    let sources: Vec<SourceInfo> = meta["sources"]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|s| SourceInfo {
                    id: text(s, "id"),
                    name: text(s, "name"),
                    homepage: text(s, "homepage"),
                    revision: text(s, "revision"),
                    license: text(s, "license"),
                    attribution: text(s, "attribution"),
                    notices: s["notices"]
                        .as_array()
                        .map(|n| {
                            n.iter()
                                .map(|n| (text(n, "path"), text(n, "text")))
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
    // パック全体のライセンスは、META にあればそれを、なければ(古いパック)出典のライセンスから作る
    let license = match meta["license"].as_str() {
        Some(l) if !l.is_empty() => l.to_string(),
        _ => combined_license(sources.iter().map(|s| s.license.as_str())),
    };
    PackInfo {
        path: path.to_path_buf(),
        kind,
        name: text(&meta, "name"),
        license,
        sources,
    }
}

/// ファイルを開いて、パックの情報を読む。拡張子で、種類を決める。
pub fn read_pack(path: &Path) -> Result<PackInfo, Box<dyn Error>> {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let open_error = |e: &dyn std::fmt::Display| format!("{} を開けません: {e}", path.display());
    Ok(match extension {
        "kmdic" => {
            let dict = Dictionary::open(path).map_err(|e| open_error(&e))?;
            parse_meta(path, "辞書", dict.meta_json())
        }
        "kmcon" => {
            let conn = Connection::open(path).map_err(|e| open_error(&e))?;
            parse_meta(path, "連接表", conn.meta_json())
        }
        "kmlm" => {
            let model = NgramModel::open(path).map_err(|e| open_error(&e))?;
            parse_meta(path, "語のつながりの統計", model.meta_json())
        }
        // 英語の表の META は、先頭の行にある
        "tsv" => {
            let table = std::fs::read_to_string(path).map_err(|e| open_error(&e))?;
            let meta = table
                .lines()
                .next()
                .and_then(|line| line.strip_prefix("#meta "))
                .ok_or_else(|| format!("{}: 先頭の行に META がありません", path.display()))?;
            let format: Value = serde_json::from_str(meta)
                .map_err(|e| format!("{}: META を読めません: {e}", path.display()))?;
            let kind = match text(&format, "format").as_str() {
                "kinamoci-typed-lang" => "英語の見分けの表",
                "kinamoci-spellings" => "英語のつづりの表",
                other => return Err(format!("{}: 知らない表です: {other}", path.display()).into()),
            };
            parse_meta(path, kind, meta)
        }
        // モデルの META は、隣のファイルにある。中身が META と違えば、エラーになる
        "gguf" => parse_meta(path, "かな漢字変換のモデル", &model::read_meta(path)?),
        _ => {
            return Err(format!(
                "{}: 拡張子が .kmdic・.kmcon・.kmlm・.tsv・.gguf のどれでもありません",
                path.display()
            )
            .into());
        }
    })
}

fn file_label(pack: &PackInfo) -> String {
    pack.path.to_string_lossy().replace('\\', "/")
}

/// 読みやすい文章で出す。
pub fn render_text(packs: &[PackInfo]) -> String {
    let mut out = String::new();
    for pack in packs {
        let _ = writeln!(out, "== {}({})", file_label(pack), pack.kind);
        let _ = writeln!(out, "  名前        {}", pack.name);
        let _ = writeln!(out, "  ライセンス  {}", pack.license);
        if pack.sources.is_empty() {
            let _ = writeln!(out, "  出典        (META に出典がありません)");
        }
        for source in &pack.sources {
            let _ = writeln!(out, "  出典 {}: {}", source.id, source.name);
            let _ = writeln!(out, "    ライセンス  {}", source.license);
            let _ = writeln!(out, "    取得した版  {}", source.revision);
            let _ = writeln!(out, "    入手先      {}", source.homepage);
            for line in source.attribution.lines() {
                let _ = writeln!(out, "    表示        {line}");
            }
            for (path, body) in &source.notices {
                let _ = writeln!(out, "    同梱する文書  {path}({} バイト)", body.len());
            }
        }
        out.push('\n');
    }
    let licenses: BTreeSet<&str> = packs.iter().map(|p| p.license.as_str()).collect();
    let _ = writeln!(
        out,
        "ライセンスの種類: {}",
        licenses.into_iter().collect::<Vec<_>>().join(" / ")
    );
    out
}

/// Markdown で出す(README やリリースの説明に貼る用)。
pub fn render_markdown(packs: &[PackInfo]) -> String {
    let mut out = String::from("| ファイル | 種類 | 名前 | ライセンス |\n|---|---|---|---|\n");
    for pack in packs {
        let _ = writeln!(
            out,
            "| `{}` | {} | {} | {} |",
            file_label(pack),
            pack.kind,
            pack.name,
            pack.license
        );
    }
    out.push_str("\n## 出典と表示\n");
    for pack in packs {
        for source in &pack.sources {
            let _ = writeln!(
                out,
                "\n### {} — {}({})\n\n- ライセンス: {}\n- 取得した版: {}\n- 入手先: <{}>",
                source.name,
                source.id,
                file_label(pack),
                source.license,
                source.revision,
                source.homepage
            );
            if !source.attribution.is_empty() {
                out.push_str("\n```text\n");
                out.push_str(&source.attribution);
                out.push_str("\n```\n");
            }
            if !source.notices.is_empty() {
                let names: Vec<&str> = source.notices.iter().map(|(p, _)| p.as_str()).collect();
                let _ = writeln!(out, "\n同梱する文書: {}", names.join("、"));
            }
        }
    }
    out
}

/// JSON で出す(文書の本文は省いて、バイト数だけにする)。
pub fn render_json(packs: &[PackInfo]) -> String {
    let list: Vec<Value> = packs
        .iter()
        .map(|pack| {
            serde_json::json!({
                "file": file_label(pack),
                "kind": pack.kind,
                "name": pack.name,
                "license": pack.license,
                "sources": pack.sources.iter().map(|s| serde_json::json!({
                    "id": s.id,
                    "name": s.name,
                    "homepage": s.homepage,
                    "revision": s.revision,
                    "license": s.license,
                    "attribution": s.attribution,
                    "notices": s.notices.iter().map(|(p, b)| serde_json::json!({"path": p, "bytes": b.len()})).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    serde_json::to_string_pretty(&list).unwrap_or_default()
}

/// 同梱する文書を、`dir/<パックのファイル名>/<出典の ID>/<文書のパス>` に書き出す。書いたファイルの一覧を返す。
pub fn write_notices(dir: &Path, packs: &[PackInfo]) -> Result<Vec<PathBuf>, Box<dyn Error>> {
    let mut written = Vec::new();
    for pack in packs {
        let stem = pack
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "pack".to_string());
        for source in &pack.sources {
            for (path, body) in &source.notices {
                let relative = safe_relative(path)
                    .ok_or_else(|| format!("同梱する文書のパス「{path}」が安全ではありません"))?;
                let id = safe_relative(&source.id)
                    .ok_or_else(|| format!("出典の ID「{}」が安全ではありません", source.id))?;
                let target = dir.join(&stem).join(id).join(relative);
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&target, body)?;
                written.push(target);
            }
        }
    }
    Ok(written)
}

/// `..` や絶対パスを含まない、相対パスだけを通す(META は外から来るファイルなので、書き出す場所を外に出させない)。
fn safe_relative(path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
    if path.as_os_str().is_empty() {
        return None;
    }
    path.components()
        .all(|c| matches!(c, Component::Normal(_)))
        .then(|| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    const META: &str = r#"{
        "format":"kinamoci-meta","version":0,"name":"テスト辞書","license":"CC-BY-SA-4.0",
        "sources":[{"id":"wiki","name":"Wikipedia","homepage":"https://ja.wikipedia.org/","revision":"20251229",
          "license":"CC-BY-SA-4.0","attribution":"Wikipedia の執筆者\nCC BY-SA 4.0",
          "notices":[{"path":"LICENSE","text":"本文"}]}]}"#;

    #[test]
    fn meta_is_read_into_pack_info() {
        let pack = parse_meta(Path::new("build/x.kmdic"), "辞書", META);
        assert_eq!(pack.name, "テスト辞書");
        assert_eq!(pack.license, "CC-BY-SA-4.0");
        assert_eq!(pack.sources.len(), 1);
        assert_eq!(
            pack.sources[0].notices,
            vec![("LICENSE".to_string(), "本文".to_string())]
        );
    }

    #[test]
    fn old_packs_without_a_pack_license_get_one_from_their_sources() {
        let meta = r#"{"name":"古い","sources":[
            {"id":"a","license":"Apache-2.0"},{"id":"b","license":"BSD-3-Clause"},{"id":"c","license":"Apache-2.0"}]}"#;
        let pack = parse_meta(Path::new("old.kmdic"), "辞書", meta);
        assert_eq!(pack.license, "Apache-2.0 AND BSD-3-Clause");
    }

    /// 設定画面の「辞書パック」のページ(サーバーが `DictionaryInfo::from_meta` で読む)と、同じライセンスと出どころになる。
    #[test]
    fn the_settings_window_shows_the_same_license() {
        use crate::sources::{SourcesFile, meta_json};
        use kinamoci_ipc::protocol::DictionaryInfo;

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut all = SourcesFile::load(&root.join("sources.toml")).unwrap();
        for ids in [
            vec!["mozc"],
            vec!["zipcode"],
            vec!["ejdict", "kinamoci-terms"],
        ] {
            for id in &ids {
                // 文書の本文は、ここでは要らない
                all.sources.get_mut(*id).unwrap().notices.clear();
            }
            let sources: Vec<_> = ids
                .iter()
                .map(|id| (*id, all.get(id).unwrap(), root.as_path()))
                .collect();
            let meta = meta_json("x", "general", "", &sources).unwrap();
            let pack = parse_meta(Path::new("x.kmdic"), "辞書", &meta);
            let shown = DictionaryInfo::from_meta("x", "x", &meta);
            assert!(!shown.license.is_empty());
            assert_eq!(shown.license, pack.license);
            let names = |list: Vec<(&String, &String)>| format!("{list:?}");
            assert_eq!(
                names(
                    shown
                        .sources
                        .iter()
                        .map(|s| (&s.name, &s.homepage))
                        .collect()
                ),
                names(
                    pack.sources
                        .iter()
                        .map(|s| (&s.name, &s.homepage))
                        .collect()
                )
            );
        }
    }

    /// 配布物に入れる表(`.tsv`)は、どれも、配布物を作る道具が、ライセンスと出典を読める。
    /// 一覧は、配布物を作るスクリプトから取る(表を足したら、ここでも確かめられるように)。
    #[test]
    fn every_packaged_table_has_its_license() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let tables = |script: &str| -> BTreeSet<String> {
            std::fs::read_to_string(root.join(script))
                .unwrap()
                .lines()
                .filter(|l| l.starts_with("$data = ") || l.trim().ends_with(".tsv"))
                .flat_map(|l| l.split([' ', ',', '\'']))
                .filter(|w| w.ends_with(".tsv"))
                .map(String::from)
                .collect()
        };
        let linux = tables("scripts/linux/package.sh");
        assert_eq!(linux, tables("packaging/package.ps1"));
        assert!(linux.contains("typed-lang.tsv") && linux.contains("wikipedia-spellings.tsv"));
        for name in linux {
            let pack = read_pack(&root.join("data/english").join(&name)).unwrap();
            assert!(
                !pack.license.is_empty() && !pack.sources.is_empty(),
                "{name}"
            );
            for source in &pack.sources {
                assert!(
                    !source.license.is_empty() && !source.attribution.is_empty(),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn broken_meta_does_not_panic() {
        let pack = parse_meta(Path::new("x.kmdic"), "辞書", "これは JSON ではない");
        assert!(pack.sources.is_empty() && pack.license.is_empty());
    }

    #[test]
    fn renderings_contain_license_attribution_and_notice_names() {
        let pack = parse_meta(Path::new("build/x.kmdic"), "辞書", META);
        let packs = [pack];
        let text = render_text(&packs);
        assert!(
            text.contains("CC-BY-SA-4.0")
                && text.contains("Wikipedia の執筆者")
                && text.contains("LICENSE(6 バイト)"),
            "{text}"
        );
        let md = render_markdown(&packs);
        assert!(
            md.contains("| `build/x.kmdic` | 辞書 | テスト辞書 | CC-BY-SA-4.0 |")
                && md.contains("同梱する文書: LICENSE"),
            "{md}"
        );
        let json: Value = serde_json::from_str(&render_json(&packs)).unwrap();
        assert_eq!(json[0]["sources"][0]["notices"][0]["bytes"], 6);
    }

    #[test]
    fn notices_are_written_under_the_pack_and_source_and_unsafe_paths_are_refused() {
        let dir = std::env::temp_dir().join(format!("kinamoci-lic-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let pack = parse_meta(Path::new("build/x.kmdic"), "辞書", META);
        let written = write_notices(&dir, std::slice::from_ref(&pack)).unwrap();
        assert_eq!(written, vec![dir.join("x").join("wiki").join("LICENSE")]);
        assert_eq!(std::fs::read_to_string(&written[0]).unwrap(), "本文");

        let evil = META.replace(r#""path":"LICENSE""#, r#""path":"../../evil""#);
        let pack = parse_meta(Path::new("build/x.kmdic"), "辞書", &evil);
        assert!(write_notices(&dir, &[pack]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
