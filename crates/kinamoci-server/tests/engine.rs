//! 本物の辞書(リポジトリの `build/`)でのエンジンの読み込みと変換。`build/` は、取得スクリプトと辞書ツールで作るもので、
//! リポジトリには入っていない。なければ、このテストは何もしない(CI では動かない。手元と VM で動く)。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kinamoci_core::romaji::RomajiTable;
use kinamoci_core::session::{Key, KeyEvent, Session};
use kinamoci_ipc::protocol::EngineState;
use kinamoci_server::engine::{CONNECTION_FILE, DICTIONARY_FILES};
use kinamoci_server::state::ServerState;

fn build_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("build");
    let ready = dir.join(CONNECTION_FILE).exists()
        && DICTIONARY_FILES
            .iter()
            .any(|(f, _, _)| dir.join(f).exists());
    ready.then_some(dir)
}

#[test]
fn the_real_engine_loads_in_the_background_and_converts() {
    let Some(dir) = build_dir() else {
        eprintln!("build/ に辞書がないので、このテストは何もしません");
        return;
    };
    let state = Arc::new(ServerState::new("test", None));
    assert_eq!(state.engine_state(), EngineState::NotConnected);
    let started = Instant::now();
    state.start_engine_loading(dir, None);
    // 読み込みは、別のスレッド。読み込み中も、状態を答えられる
    assert!(matches!(
        state.engine_state(),
        EngineState::Loading | EngineState::Running
    ));
    while state.engine_state() == EngineState::Loading {
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "読み込みが終わりません"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(state.engine_state(), EngineState::Running);
    eprintln!("エンジンの読み込み: {:?}", started.elapsed());
    let status = state.status();
    assert!(
        status.dictionaries.iter().any(|d| d.id == "mozc"),
        "{:?}",
        status.dictionaries
    );

    // 本物の辞書で、Session の変換
    let engine = state.engine().expect("running なので、変換器がある");
    let mut session = Session::new(Arc::new(RomajiTable::builtin()));
    for c in "kyouhaiitenkidesune".chars() {
        session.send_key(&KeyEvent::char(c), Some(&engine));
    }
    let converted = session.send_key(&KeyEvent::new(Key::Space), Some(&engine));
    assert_eq!(converted.preedit.unwrap().text, "今日はいい天気ですね");
    // 候補は、選んでいる文節(最初の文節)のもの。読みのひらがなと、カタカナが入る
    let (candidates, _) = session.candidates().unwrap();
    for kana in ["きょうは", "キョウハ"] {
        assert!(candidates.iter().any(|c| c == kana), "{candidates:?}");
    }
}

#[test]
fn a_missing_data_dir_ends_in_the_error_state() {
    let state = Arc::new(ServerState::new("test", None));
    state.start_engine_loading(std::env::temp_dir().join("kinamoci-no-such-data-dir"), None);
    let started = Instant::now();
    while state.engine_state() == EngineState::Loading {
        assert!(started.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(state.engine_state(), EngineState::Error);
    assert!(state.engine().is_none());
}
