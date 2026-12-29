//! ユーザー辞書の一覧・削除・表記の直し・取り込み(管理用パイプの要求)。画面は `user_words_page.rs`。
//!
//! ここの関数はパイプを待つので、画面のスレッドでは呼ばない(`docs/dev/ipc.md`)。

use std::collections::HashSet;
use std::io::{Read, Write};

use kinamoci_core::userdict;
use kinamoci_ipc::client::{ClientError, ControlClient};
use kinamoci_ipc::protocol::{UserWordInfo, UserWordKey};

/// 1 回の要求で送る語の数。通信の 1 通の大きさには、上限(1 MiB)がある。
const CHUNK: usize = 500;

/// 取り込むファイルの大きさの上限(10 万語の書き出しでも、これより小さい)。
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// 通信の失敗を、画面に出す一言にする。
pub fn explain(error: &ClientError) -> &'static str {
    match error {
        ClientError::Timeout => "サーバーから返事がありません",
        ClientError::Server(_) => "サーバーが受け付けませんでした(版が古いかもしれません)",
        // 一覧が 1 通の上限(1 MiB。およそ 1 万語)を超えたときも、ここに来る
        _ => "サーバーとの通信に失敗しました",
    }
}

fn key(word: &UserWordInfo) -> (&str, &str) {
    (&word.reading, &word.surface)
}

/// 一覧(新しく登録したものが先)。
pub fn list<T: Read + Write>(
    client: &mut ControlClient<T>,
) -> Result<Vec<UserWordInfo>, &'static str> {
    let mut words = client.list_user_words().map_err(|e| explain(&e))?;
    words.reverse();
    Ok(words)
}

/// 消して、消した数を返す。
pub fn remove<T: Read + Write>(
    client: &mut ControlClient<T>,
    keys: Vec<UserWordKey>,
) -> Result<usize, &'static str> {
    let mut removed = 0;
    for chunk in keys.chunks(CHUNK) {
        removed += client
            .remove_user_words(chunk.to_vec())
            .map_err(|e| explain(&e))?;
    }
    Ok(removed)
}

/// 直した表記を調べる。変わっていなければ `Ok(None)`。`words` は、いまの一覧。
pub fn check_rename(
    words: &[UserWordInfo],
    word: &UserWordInfo,
    surface: &str,
) -> Result<Option<UserWordInfo>, &'static str> {
    let surface = surface.trim();
    if surface.is_empty() {
        return Err("表記を入れてください");
    }
    if surface.chars().any(char::is_control) {
        return Err("タブや改行は入れられません");
    }
    if surface == word.surface {
        return Ok(None);
    }
    // サーバーは、直した先と同じ語があると、そちらを消して置き換えるので、先に断る
    if words
        .iter()
        .any(|w| key(w) == (word.reading.as_str(), surface))
    {
        return Err("同じ読みと表記の語が、すでにあります");
    }
    Ok(Some(UserWordInfo {
        surface: surface.to_string(),
        ..word.clone()
    }))
}

/// 表記を直す。品詞・メモ・登録した日は、そのまま。
pub fn rename<T: Read + Write>(
    client: &mut ControlClient<T>,
    old: &UserWordInfo,
    new: UserWordInfo,
) -> Result<(), &'static str> {
    client
        .update_user_word(&old.reading, &old.surface, new)
        .map_err(|e| explain(&e))
}

/// 取り込む前に見せる内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// 取り込む語(辞書にまだないもの)
    pub words: Vec<UserWordInfo>,
    /// すでにあるので、取り込まない数
    pub already: usize,
    /// 読めなかった行と、取り込めない語(ATOK の動詞と形容詞)の数
    pub skipped: usize,
    /// 品詞が KinaMoci にないので、名詞にする数
    pub pos_defaulted: usize,
}

/// 取り込みの下見。同じ読みと表記がすでにある語は、取り込まない(`docs/dev/learning.md`)。
pub fn plan_import(bytes: &[u8], existing: &[UserWordInfo]) -> Result<Plan, &'static str> {
    // 日付は 0(サーバーが今日にする)
    let result = userdict::read_export(bytes, 0).ok_or("このファイルは読めませんでした")?;
    let mut seen: HashSet<(&str, &str)> = existing.iter().map(key).collect();
    let mut plan = Plan {
        words: Vec::new(),
        already: 0,
        skipped: result.skipped + result.conjugated,
        pos_defaulted: result.pos_defaulted,
    };
    for word in &result.words {
        if !seen.insert((&word.reading, &word.surface)) {
            plan.already += 1;
            continue;
        }
        plan.words.push(UserWordInfo {
            reading: word.reading.clone(),
            surface: word.surface.clone(),
            pos: word.pos.name(),
            memo: word.memo.clone(),
            day: word.day,
        });
    }
    if plan.words.is_empty() && plan.already == 0 {
        return Err("取り込める語がありませんでした");
    }
    Ok(plan)
}

/// 取り込んで、入った数を返す。途中で失敗したら、そこまでに入った数と理由を返す。
pub fn import<T: Read + Write>(
    client: &mut ControlClient<T>,
    words: &[UserWordInfo],
) -> Result<usize, (usize, &'static str)> {
    let mut added = 0;
    for chunk in words.chunks(CHUNK) {
        let result = client
            .add_user_words(chunk.to_vec())
            .map_err(|e| (added, explain(&e)))?;
        added += result.added + result.updated;
    }
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(reading: &str, surface: &str) -> UserWordInfo {
        UserWordInfo {
            reading: reading.into(),
            surface: surface.into(),
            pos: "名詞".into(),
            memo: String::new(),
            day: 1,
        }
    }

    #[test]
    fn a_renamed_surface_is_checked() {
        let words = [word("きなこ", "黄粉"), word("きなこ", "黄な粉")];
        assert!(check_rename(&words, &words[0], "  ").is_err());
        assert!(check_rename(&words, &words[0], "黄な粉").is_err());
        assert_eq!(check_rename(&words, &words[0], " 黄粉 "), Ok(None));
        let new = check_rename(&words, &words[0], "きな粉").unwrap().unwrap();
        assert_eq!((new.surface.as_str(), new.day), ("きな粉", 1));
    }

    #[test]
    fn microsoft_ime_and_mozc_files_are_planned() {
        // Microsoft IME は UTF-16(BOM つき)
        let text = "!Microsoft IME Dictionary Tool\r\nきなこ\t黄粉\t名詞\r\nきなこ\t黄な粉\t動詞\r\nだめ\r\n";
        let bytes: Vec<u8> = std::iter::once(0xfeff_u16)
            .chain(text.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        let plan = plan_import(&bytes, &[word("きなこ", "黄粉")]).unwrap();
        assert_eq!(
            (
                plan.words.len(),
                plan.already,
                plan.skipped,
                plan.pos_defaulted
            ),
            (1, 1, 1, 1)
        );
        assert_eq!(plan.words[0].surface, "黄な粉");

        let mozc = "キナコ\t黄粉\t人名\tメモ\nきなこ\t黄粉\t人名\n";
        let plan = plan_import(mozc.as_bytes(), &[]).unwrap();
        assert_eq!((plan.words.len(), plan.already), (1, 1));
        assert_eq!(
            (plan.words[0].reading.as_str(), plan.words[0].pos.as_str()),
            ("きなこ", "人名")
        );

        assert!(plan_import(b"hello", &[]).is_err());
    }

    /// 本物のサーバーの処理に、名前付きパイプでつないで確かめる(辞書は、メモリの中だけ)。
    #[cfg(windows)]
    #[test]
    fn words_are_imported_listed_renamed_and_removed() {
        use std::sync::Arc;
        use std::time::Duration;

        use kinamoci_server::state::ServerState;

        let pipe = format!(
            r"\\.\pipe\kinamoci-test-{}-user-words-control",
            std::process::id()
        );
        let state = Arc::new(ServerState::new("test", None));
        let server = {
            let (pipe, state) = (pipe.clone(), Arc::clone(&state));
            std::thread::spawn(move || kinamoci_server::pipe::run(&pipe, state))
        };
        let mut client = (0..100)
            .find_map(|_| {
                std::thread::sleep(Duration::from_millis(20));
                ControlClient::connect_to(&pipe).ok()
            })
            .expect("サーバーにつなげません");
        client.hello("user-words-test", "0").unwrap();

        // 1 回の要求に入らない数も、分けて送る
        let words: Vec<_> = (0..CHUNK + 3)
            .map(|i| word("きなこ", &format!("黄粉{i}")))
            .collect();
        assert_eq!(import(&mut client, &words), Ok(CHUNK + 3));
        let listed = list(&mut client).unwrap();
        assert_eq!(listed.len(), CHUNK + 3);
        // 新しいものが先
        assert_eq!(listed[0].surface, format!("黄粉{}", CHUNK + 2));

        let new = check_rename(&listed, &listed[0], "きな粉")
            .unwrap()
            .unwrap();
        rename(&mut client, &listed[0], new).unwrap();
        let listed = list(&mut client).unwrap();
        assert_eq!(listed[0].surface, "きな粉");

        let keys = listed
            .iter()
            .map(|w| UserWordKey {
                reading: w.reading.clone(),
                surface: w.surface.clone(),
            })
            .collect();
        assert_eq!(remove(&mut client, keys), Ok(CHUNK + 3));
        assert!(list(&mut client).unwrap().is_empty());

        client.shutdown().unwrap();
        server.join().unwrap().unwrap();
    }
}
