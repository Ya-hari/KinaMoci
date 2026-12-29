//! 打ち間違いの記録の保存(`%LOCALAPPDATA%\KinaMoci\typo-log\typo-log.tsv`)。形は `docs/dev/typo-record.md`。
//!
//! - この PC の中にだけ残す。外には送らない(通信のコードは、ここにも、呼び出し側にもない)
//! - 追記する。大きさが [`MAX_BYTES`] を超えそうなら、古い行から捨てる
//! - 中身は、ログ(`server.log`)に出さない。件数だけ
//! - 消すのは、ファイルを消すだけ(`clear`)

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use kinamoci_core::typo_event::TypoEvent;

/// ファイルの大きさの上限(バイト)。
pub const MAX_BYTES: u64 = 2 * 1024 * 1024;

/// 1 行目(形式の印)。
pub const HEADER: &str = "# kinamoci typo-log v1\tdate\tkind\ttyped\treading\tsurface";

/// 標準の場所(Windows: `%LOCALAPPDATA%\KinaMoci\typo-log\typo-log.tsv`、Unix: `$XDG_DATA_HOME/kinamoci/typo-log/typo-log.tsv`)。
pub fn default_path() -> Option<PathBuf> {
    kinamoci_ipc::settings::data_dir().map(|dir| dir.join("typo-log").join("typo-log.tsv"))
}

/// 1 件を 1 行にする(`date` は `2026-12-13`)。タブと改行は、入らない(記録の前に弾いてあるが、念のため空白にする)。
pub fn line(date: &str, event: &TypoEvent) -> String {
    let clean = |s: &str| s.replace(['\t', '\r', '\n'], " ");
    format!(
        "{date}\t{}\t{}\t{}\t{}\n",
        event.kind.name(),
        clean(&event.typed),
        clean(&event.reading),
        clean(&event.surface),
    )
}

/// `events` を追記する。ファイルがなければ、1 行目から作る。上限を超えるなら、古い行を捨ててから書く。
pub fn append(path: &Path, date: &str, events: &[TypoEvent]) -> io::Result<()> {
    if events.is_empty() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let added: String = events.iter().map(|e| line(date, e)).collect();
    let current = std::fs::read_to_string(path).unwrap_or_default();
    let mut text = if current.starts_with("# kinamoci typo-log v1") {
        current
    } else {
        // なければ作る。知らない形のものは、上書きしない(別の名前に回す)
        if !current.is_empty() {
            let mut aside = path.as_os_str().to_owned();
            aside.push(".broken");
            let _ = std::fs::rename(path, PathBuf::from(aside));
        }
        format!("{HEADER}\n")
    };
    text.push_str(&added);
    let text = trim_to(text, MAX_BYTES as usize);
    // 一時ファイルに書いてから入れ替える(途中で止まっても、前のファイルが残る)
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all().ok();
    drop(file);
    std::fs::rename(&tmp, path)
}

/// `limit` バイトに収まるまで、古い行(1 行目の印のあと)から捨てる。
fn trim_to(text: String, limit: usize) -> String {
    if text.len() <= limit {
        return text;
    }
    let (header, rest) = text.split_once('\n').unwrap_or((&text, ""));
    // 捨てる量: 超えた分と、あとで何度も書き直さないための余裕(1/4)
    let drop = text.len() - limit + limit / 4;
    let cut = drop.saturating_sub(header.len() + 1);
    let mut start = cut.min(rest.len());
    while !rest.is_char_boundary(start) {
        start += 1;
    }
    // 行の途中から始まらないように、次の行の頭まで進める
    let start = rest[start..]
        .find('\n')
        .map_or(rest.len(), |i| start + i + 1);
    format!("{header}\n{}", &rest[start..])
}

/// 記録した件数(1 行目を除く行数)。ファイルがなければ 0。
pub fn count(path: &Path) -> usize {
    std::fs::read_to_string(path)
        .map(|t| t.lines().filter(|l| !l.starts_with('#')).count())
        .unwrap_or(0)
}

/// 全部消す(フォルダごと)。もともとなければ、何もしない。
pub fn clear(path: &Path) -> io::Result<()> {
    let target = path.parent().unwrap_or(path);
    match std::fs::remove_dir_all(target) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kinamoci_core::typo_event::TypoEventKind;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kinamoci-typolog-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn event(n: usize) -> TypoEvent {
        TypoEvent {
            kind: TypoEventKind::Fixed,
            typed: format!("gskuwei{n}"),
            reading: "がくせい".into(),
            surface: "学生".into(),
        }
    }

    #[test]
    fn appends_lines_under_a_header() {
        let dir = temp_dir("append");
        let path = dir.join("typo-log").join("typo-log.tsv");
        append(&path, "2026-12-13", &[event(1)]).unwrap();
        append(&path, "2026-12-14", &[event(2), event(3)]).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some(HEADER));
        assert_eq!(
            lines.next(),
            Some("2026-12-13\tfixed\tgskuwei1\tがくせい\t学生")
        );
        assert_eq!(count(&path), 3);
        assert!(!path.with_extension("tsv.tmp").exists());
    }

    #[test]
    fn old_lines_are_dropped_when_the_file_gets_too_big() {
        let text = format!(
            "{HEADER}\n{}",
            (0..100)
                .map(|n| format!("2026-12-13\tfixed\tline{n:03}\tあ\t亜\n"))
                .collect::<String>()
        );
        let out = trim_to(text.clone(), 1000);
        assert!(out.len() <= 1000, "{}", out.len());
        assert!(out.starts_with(HEADER));
        // 新しいほうが残る
        assert!(out.contains("line099"));
        assert!(!out.contains("line000"));
        // 行の途中では切れない
        assert!(out.lines().skip(1).all(|l| l.starts_with("2026-12-13")));
        // 収まっているなら、何もしない
        assert_eq!(trim_to(text.clone(), text.len()), text);
    }

    #[test]
    fn an_unknown_file_is_set_aside_not_overwritten() {
        let dir = temp_dir("unknown");
        let path = dir.join("typo-log.tsv");
        std::fs::write(&path, "something else\n").unwrap();
        append(&path, "2026-12-13", &[event(1)]).unwrap();
        assert!(dir.join("typo-log.tsv.broken").exists());
        assert_eq!(count(&path), 1);
    }

    #[test]
    fn clear_removes_the_folder_and_a_missing_one_is_fine() {
        let dir = temp_dir("clear");
        let path = dir.join("typo-log").join("typo-log.tsv");
        append(&path, "2026-12-13", &[event(1)]).unwrap();
        clear(&path).unwrap();
        assert!(!path.exists());
        assert!(!path.parent().unwrap().exists());
        clear(&path).unwrap();
        assert_eq!(count(&path), 0);
    }
}
