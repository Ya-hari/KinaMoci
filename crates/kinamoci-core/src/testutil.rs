//! テストで使う共通の部品。

use kinamoci_dict::{Connection, ConnectionBuilder, Dictionary, DictionaryBuilder, Entry};

use crate::Converter;

/// data/testdict のミニ辞書とテスト用の連接表から変換器を作る。
pub fn mini() -> Converter {
    mini_with(&[])
}

/// [`mini`] の辞書に、語(読み, 左 ID, 右 ID, コスト, 表記)を足した変換器。
pub fn mini_with(extra: &[(&str, u16, u16, i16, &str)]) -> Converter {
    build(extra, &[])
}

/// [`mini`] に、英単語の辞書(読み, 表記)を足した変換器。`name` は辞書の名前(英単語の辞書は `english`)。
pub fn mini_with_english(name: &str, words: &[(&str, &str)]) -> Converter {
    build(&[], &[(name, words)])
}

/// [`mini`] に、辞書パック(名前, (読み, 表記) の一覧)を、渡した順に足した変換器。
pub fn mini_with_packs(packs: &[Pack]) -> Converter {
    build(&[], packs)
}

/// [`mini_with`] と [`mini_with_packs`] の両方。
pub fn mini_with_words_and_packs(
    extra: &[(&str, u16, u16, i16, &str)],
    packs: &[Pack],
) -> Converter {
    build(extra, packs)
}

/// 辞書パックの名前と、語(読み, 表記)。
pub type Pack<'a> = (&'a str, &'a [(&'a str, &'a str)]);

/// [`mini`] に、オタクパックの、順位を決めた語(読み, 表記, 予測の順位, 変換の順位)を足して、オンにした変換器。
#[cfg(test)]
pub(crate) fn mini_with_ranked(words: &[(&str, &str, Option<u8>, Option<u8>)]) -> Converter {
    use crate::ranked::RankedWord;
    let words: Vec<RankedWord> = words
        .iter()
        .map(|&(reading, surface, predict, convert)| RankedWord {
            reading: reading.into(),
            surface: surface.into(),
            predict,
            convert,
            from: None,
        })
        .collect();
    mini_with_ranked_words(&words)
}

/// [`mini_with_ranked`] の、[`RankedWord`](crate::ranked::RankedWord) を渡す形。
#[cfg(test)]
pub(crate) fn mini_with_ranked_words(words: &[crate::ranked::RankedWord]) -> Converter {
    use crate::ranked::write_meta;
    let mut meta = serde_json::json!({"name": "otaku"});
    write_meta(&mut meta, words);
    let converter = build_with(&[], &[("otaku", &[])], &meta.to_string());
    converter.set_pack_enabled("otaku", true);
    converter
}

fn build(extra: &[(&str, u16, u16, i16, &str)], packs: &[Pack]) -> Converter {
    build_with(extra, packs, "")
}

/// `otaku_meta` は、オタクパックの META(空なら、名前だけ)。
fn build_with(
    extra: &[(&str, u16, u16, i16, &str)],
    packs: &[Pack],
    otaku_meta: &str,
) -> Converter {
    let conn_text = include_str!("../../../data/testdict/mini-connection.tsv");
    let conn_bytes = ConnectionBuilder::from_text(conn_text)
        .unwrap()
        .build()
        .unwrap();
    let connection = Connection::from_bytes(conn_bytes).unwrap();

    let mut builder = DictionaryBuilder::new(connection.pos_system_id());
    for line in include_str!("../../../data/testdict/mini.tsv").lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        let entry = Entry::new(
            f[4],
            f[1].parse().unwrap(),
            f[2].parse().unwrap(),
            f[3].parse().unwrap(),
        );
        builder.add(f[0], entry).unwrap();
    }
    for &(reading, left, right, cost, surface) in extra {
        let entry = Entry::new(surface, left, right, cost);
        builder.add(reading, entry).unwrap();
    }
    let dict = Dictionary::from_bytes(builder.build().unwrap()).unwrap();
    let mut dictionaries = vec![dict];
    for &(name, words) in packs {
        let mut b = DictionaryBuilder::new(connection.pos_system_id());
        b.set_meta_json(if name == "otaku" && !otaku_meta.is_empty() {
            otaku_meta.to_string()
        } else {
            format!(r#"{{"name":"{name}"}}"#)
        });
        for &(reading, surface) in words {
            b.add(reading, Entry::new(surface, 1, 1, 3000)).unwrap();
        }
        dictionaries.push(Dictionary::from_bytes(b.build().unwrap()).unwrap());
    }
    Converter::new(dictionaries, connection).unwrap()
}
