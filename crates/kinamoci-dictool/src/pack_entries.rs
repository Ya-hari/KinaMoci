//! pkg.kinamoci.app の一覧(docs/dev/pkg.md)に書く、パックごとの項目を作る(`pack-entries`)。
//!
//! 版・ライセンス・出どころ・品詞の体系は、パックのファイルから読む(手で書くと、中身とずれるため)。
//! 通し番号を付けて一覧にするのは `scripts/packs/index.py`。

use std::collections::BTreeMap;
use std::error::Error;
use std::path::{Path, PathBuf};

use kinamoci_dict::{Connection, Dictionary};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::licenses;

/// `data/packs/catalog.toml` の、パック 1 つ
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Described {
    name: String,
    description: String,
    ime_min: String,
    ime_max: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Entry {
    id: String,
    name: String,
    description: String,
    pack_version: u64,
    size: u64,
    sha256: String,
    license: String,
    sources: Vec<Value>,
    ime_min: String,
    ime_max: Option<String>,
    pos_system_id: String,
}

/// `catalog` にある全部のパックの項目を、`files` から作る。足りないもの、余るものがあれば失敗する。
pub fn entries(
    catalog: &Path,
    connection: &Path,
    files: &[PathBuf],
) -> Result<Vec<Entry>, Box<dyn Error>> {
    let text = std::fs::read_to_string(catalog)
        .map_err(|e| format!("{} を読めません: {e}", catalog.display()))?;
    let mut catalog: BTreeMap<String, Described> = toml::from_str(&text)?;
    let pos_system_id = Connection::open(connection)?.pos_system_id();
    let mut entries = Vec::new();
    for path in files {
        // 全部の語も調べる(設定画面が、置く前に調べるのと同じ)
        let dictionary = Dictionary::open(path)?;
        let meta: Value = serde_json::from_str(dictionary.meta_json())?;
        let info = licenses::parse_meta(path, "辞書", dictionary.meta_json());
        let wrong = |what: &str| format!("{}: {what}", path.display());
        let described = catalog
            .remove(&info.name)
            .ok_or_else(|| wrong("catalog.toml にないか、2 つあります"))?;
        if dictionary.pos_system_id() != pos_system_id {
            return Err(wrong("品詞の体系が、連接表と違います").into());
        }
        // 版が書かれていない META は、版 1(サーバーと設定画面も、同じ決まりで読む)
        let pack_version = match meta.get("pack_version") {
            None => 1,
            Some(v) => v
                .as_u64()
                .filter(|v| *v > 0)
                .ok_or_else(|| wrong("pack_version が、正の整数ではありません"))?,
        };
        if info.license.is_empty() || info.sources.is_empty() {
            return Err(wrong("META に、ライセンスか出どころがありません").into());
        }
        let bytes = std::fs::read(path)?;
        entries.push(Entry {
            id: info.name,
            name: described.name,
            description: described.description,
            pack_version,
            size: bytes.len() as u64,
            sha256: Sha256::digest(&bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            license: info.license,
            sources: info
                .sources
                .iter()
                .map(|s| json!({"name": s.name, "homepage": s.homepage}))
                .collect(),
            ime_min: described.ime_min,
            ime_max: described.ime_max,
            pos_system_id: format!("{pos_system_id:016x}"),
        });
    }
    if let Some(id) = catalog.keys().next() {
        return Err(format!("catalog.toml にある {id} のファイルがありません").into());
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use kinamoci_dict::{ConnectionBuilder, DictionaryBuilder};

    use super::*;

    #[test]
    fn entries_are_read_from_the_files() {
        let dir =
            std::env::temp_dir().join(format!("kinamoci-pack-entries-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let text = include_str!("../../../data/testdict/mini-connection.tsv");
        let bytes = ConnectionBuilder::from_text(text).unwrap().build().unwrap();
        let connection = dir.join("mini.kmcon");
        std::fs::write(&connection, bytes).unwrap();
        let pos = Connection::open(&connection).unwrap().pos_system_id();
        let pack = |file: &str, pos: u64, mut meta: Value| {
            let source = json!({"id": "x", "name": "出どころ", "homepage": "https://example.com/", "license": "CC0-1.0"});
            meta["sources"] = json!([source]);
            let mut b = DictionaryBuilder::new(pos);
            b.set_meta_json(meta.to_string());
            let word = kinamoci_dict::Entry::new("黒子", 1, 1, 3000);
            b.add("くろこ", word).unwrap();
            let path = dir.join(file);
            std::fs::write(&path, b.build().unwrap()).unwrap();
            path
        };
        let catalog = dir.join("catalog.toml");
        let write = |ids: &[&str]| {
            let one =
                |id: &&str| format!("[{id}]\nname='名'\ndescription='説明'\nime_min='1.1.0'\n");
            std::fs::write(&catalog, ids.iter().map(one).collect::<String>()).unwrap();
        };
        let a = pack("a.kmdic", pos, json!({"name": "a"}));
        let b = pack("b.kmdic", pos, json!({"name": "b", "pack_version": 3}));
        write(&["a", "b"]);
        let both = [a.clone(), b.clone()];
        let made = entries(&catalog, &connection, &both).unwrap();
        assert_eq!((made[0].pack_version, made[1].pack_version), (1, 3));
        assert_eq!(made[0].license, "CC0-1.0");
        assert_eq!(made[0].pos_system_id, format!("{pos:016x}"));
        assert_eq!(made[0].size, std::fs::metadata(&a).unwrap().len());

        let fails = |files: &[PathBuf]| entries(&catalog, &connection, files).is_err();
        assert!(fails(std::slice::from_ref(&a)), "足りない");
        assert!(fails(&[a.clone(), a.clone(), b.clone()]), "2 つある");
        write(&["a"]);
        assert!(fails(&both), "余る");
        assert!(fails(&[pack("a.kmdic", pos + 1, json!({"name": "a"}))]));
        assert!(fails(&[pack(
            "a.kmdic",
            pos,
            json!({"name": "a", "pack_version": 0})
        )]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 一覧に書く 3 つは、版の一覧(versions.toml)と同じ
    #[test]
    fn the_catalog_has_the_same_packs_as_the_versions() {
        let read = |name: &str| -> Vec<String> {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../data/packs")
                .join(name);
            let table: toml::Table =
                toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
            let mut keys: Vec<_> = table.keys().cloned().collect();
            keys.sort();
            keys
        };
        assert_eq!(read("catalog.toml"), read("versions.toml"));
    }
}
