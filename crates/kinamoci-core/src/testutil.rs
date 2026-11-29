//! テストで使う共通の部品。

use kinamoci_dict::{Connection, ConnectionBuilder, Dictionary, DictionaryBuilder, Entry};

use crate::Converter;

/// data/testdict のミニ辞書とテスト用の連接表から変換器を作る。
pub fn mini() -> Converter {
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
    let dict = Dictionary::from_bytes(builder.build().unwrap()).unwrap();
    Converter::new(vec![dict], connection).unwrap()
}
