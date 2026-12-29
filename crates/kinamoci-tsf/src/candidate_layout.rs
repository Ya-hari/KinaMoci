//! 候補ウィンドウの、並べる行・ページ・位置の計算。OS の API を呼ばない(窓そのものは `candidate_window.rs`)。

use std::ops::Range;

use kinamoci_ipc::ime::{Candidates, CandidatesKind};

/// 一度に出す候補の数の上限(数字キー 1〜9)。実際の数は、設定(5 か 9)。
pub use kinamoci_core::session::PAGE_SIZE;

/// 画面の上の四角(物理的な座標。`right`・`bottom` は、含まない端)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// `selected` を含むページ(1 ページ `page_size` 件)の、候補の範囲。
/// `selected` が範囲の外なら、最後の候補を選んでいると見なす。
pub fn page(count: usize, selected: usize, page_size: usize) -> Range<usize> {
    if count == 0 {
        return 0..0;
    }
    let page_size = page_size.clamp(1, PAGE_SIZE);
    let start = selected.min(count - 1) / page_size * page_size;
    start..(start + page_size).min(count)
}

/// 窓の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// 変換中。数字キーで選ぶ番号を付けて、ページに分ける
    Conversion,
    /// 入力中。前に変換候補、`prediction_start` から後ろに予測を並べる(`docs/dev/prediction.md`)。
    /// 番号は付けない(入力中の数字キーは、文字として打つため)
    Input { prediction_start: usize },
    /// 短い知らせ(1 行。番号もキーも付けない)
    Notice,
    /// 入力モードを切り替えたときの、1 文字の知らせ(「あ」「A」)。窓は文字に合わせて小さくし、少しすると消える
    Mode,
}

/// サーバーの指定から、強調する行と、窓の種類を決める。
pub fn selection_and_style(candidates: &Candidates) -> (Option<usize>, Style) {
    let selected = (!candidates.unselected).then_some(candidates.selected);
    let style = match candidates.kind {
        CandidatesKind::Conversion => Style::Conversion,
        CandidatesKind::Input => Style::Input {
            prediction_start: candidates.prediction_start,
        },
    };
    (selected, style)
}

/// 候補の横に、読みを出すか。設定画面のプレビューと同じで、漢字などを含む候補には出し、
/// ひらがな・カタカナだけの候補には出さない(読まなくても分かる)。英字の候補(Vf、V f、ＶＦ など)と、
/// 読みと同じ表記にも出さない。
pub fn shows_reading(text: &str, reading: &str) -> bool {
    // ひらがな・カタカナ(長音や中点、半角カタカナも含む)
    let is_kana = |c: char| matches!(c, '\u{3041}'..='\u{30FF}' | '\u{31F0}'..='\u{31FF}' | '\u{FF65}'..='\u{FF9F}');
    // 英字の候補: 英字を含み、ほかは、かな・ASCII の文字と空白・全角の英数記号だけ(漢字が混ざれば、読みを出す)
    let is_letter = |c: char| matches!(c, 'a'..='z' | 'A'..='Z' | 'ａ'..='ｚ' | 'Ａ'..='Ｚ');
    let is_plain =
        |c: char| is_kana(c) || matches!(c, ' '..='~' | '\u{3000}' | '\u{FF01}'..='\u{FF5E}');
    let latin = text.chars().any(is_letter) && text.chars().all(is_plain);
    !reading.is_empty() && text != reading && !latin && !text.chars().all(is_kana)
}

/// 知らせの 1 行の、文字の数の上限(窓の幅の上限に、大きい文字でも収まる数)。
const NOTICE_WIDTH: usize = 26;

/// 知らせを、窓に収まる行に分ける。文の終わりで分け、それでも長ければ、読点・かっこの後ろか、上限の所で分ける。
pub fn notice_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for sentence in text.split_inclusive('。') {
        let mut rest: Vec<char> = sentence.chars().collect();
        while rest.len() > NOTICE_WIDTH {
            let at = rest[..NOTICE_WIDTH]
                .iter()
                .rposition(|c| matches!(c, '、' | '」' | '→'))
                .map_or(NOTICE_WIDTH, |i| i + 1);
            let tail = rest.split_off(at);
            lines.push(rest.iter().collect());
            rest = tail;
        }
        lines.push(rest.iter().collect());
    }
    lines
}

/// 学習を消すキーの説明。
pub const FORGET_NOTE: &str = "Ctrl+Delete で学習を消す";

/// 窓の下の左に出すもの。知らせ(「登録しました」など)が先。なければ、選んでいる候補が学習で上に来ているときだけ、
/// 学習を消すキーの説明(消せるのは、変換中だけ)。
pub fn footer_note(candidates: &Candidates, message: Option<&'static str>) -> Option<&'static str> {
    let forgettable = candidates.kind == CandidatesKind::Conversion && candidates.learned;
    message.or(forgettable.then_some(FORGET_NOTE))
}

/// 窓の 1 行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// 数字キーで選ぶときの番号(1〜9)。入力中の窓には付けない
    pub number: Option<usize>,
    pub text: String,
    /// 右に薄く出す、選ぶためのキー
    pub hint: Option<&'static str>,
}

/// 窓に並べる内容。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lines {
    pub rows: Vec<Row>,
    /// 強調する行。`None` なら、どれも選んでいない
    pub selected: Option<usize>,
    /// この行の上に、区切りの線を引く(何本でも)
    pub separators: Vec<usize>,
    /// 下に出す「何番目/全部」
    pub footer: Option<String>,
}

/// `items` のうち、窓に出す行を決める。`selected` は `items` の添字(`None` は、選んでいない)。
/// `page_size` は、変換中の窓で、一度に出す数(設定)。
pub fn lines(items: &[String], selected: Option<usize>, style: Style, page_size: usize) -> Lines {
    if items.is_empty() {
        return Lines::default();
    }
    let selected = selected.map(|s| s.min(items.len() - 1));
    match style {
        Style::Conversion => {
            let selected = selected.unwrap_or(0);
            let page = page(items.len(), selected, page_size);
            Lines {
                rows: items[page.clone()]
                    .iter()
                    .zip(1..)
                    // 数字キーで選ぶときの番号を付ける
                    .map(|(item, number)| Row {
                        number: Some(number),
                        text: item.clone(),
                        hint: None,
                    })
                    .collect(),
                selected: Some(selected - page.start),
                separators: Vec::new(),
                // ページの番号と間違えないように、「候補」を付ける
                footer: (items.len() > page.len())
                    .then(|| format!("候補 {}/{}", selected + 1, items.len())),
            }
        }
        Style::Notice | Style::Mode => Lines {
            rows: items
                .iter()
                .map(|item| Row {
                    number: None,
                    text: item.clone(),
                    hint: None,
                })
                .collect(),
            ..Lines::default()
        },
        Style::Input { prediction_start } => {
            let start = prediction_start.min(items.len());
            Lines {
                rows: items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| Row {
                        number: None,
                        text: item.clone(),
                        // それぞれの区分の、最初の行にだけ、キーを出す
                        hint: if i == start {
                            Some("Tab")
                        } else if i == 0 {
                            Some("Space")
                        } else {
                            None
                        },
                    })
                    .collect(),
                selected,
                separators: (start > 0 && start < items.len())
                    .then_some(start)
                    .into_iter()
                    .collect(),
                footer: None,
            }
        }
    }
}

/// 「もしかして」の行の、頭に付ける言葉(送る前の誤変換の知らせ。`docs/plans/misconversion-notice-plan.md`)。
pub const SUGGESTION_LABEL: &str = "もしかして";

/// `lines` の一番上に、「もしかして」の行を足す。Tab の 1 回目で、これを選ぶ(右に「Tab」を出す)ので、ほかの行の
/// 「Tab」は外す(2 回目からの Tab は、今までどおり予測に動く)。強調する行と区切りは、1 行ずつ下にずらし、
/// この行の下にも区切りを引く(ほかの行がないときは、引かない)。
pub fn with_suggestion(lines: Lines, text: &str) -> Lines {
    let Lines {
        rows,
        selected,
        separators,
        footer,
    } = lines;
    let below = !rows.is_empty();
    let mut all = vec![Row {
        number: None,
        text: format!("{SUGGESTION_LABEL}\u{3000}{text}"),
        hint: Some("Tab"),
    }];
    all.extend(rows.into_iter().map(|row| Row {
        hint: row.hint.filter(|h| *h != "Tab"),
        ..row
    }));
    Lines {
        rows: all,
        selected: selected.map(|s| s + 1),
        separators: below
            .then_some(1)
            .into_iter()
            .chain(separators.into_iter().map(|s| s + 1))
            .collect(),
        footer,
    }
}

/// 窓の左上の位置。入力中の文字(`anchor`)のすぐ下に出す。下に入らなければ、すぐ上。
/// 画面の作業領域(`work`)から、はみ出さないようにする。
pub fn place(anchor: Rect, width: i32, height: i32, work: Rect) -> (i32, i32) {
    let below = anchor.bottom;
    let above = anchor.top - height;
    let y = if below + height <= work.bottom || above < work.top {
        below.min(work.bottom - height).max(work.top)
    } else {
        above.min(work.bottom - height)
    };
    let x = anchor.left.min(work.right - width).max(work.left);
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = Rect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };

    fn at(left: i32, top: i32) -> Rect {
        Rect {
            left,
            top,
            right: left + 50,
            bottom: top + 20,
        }
    }

    #[test]
    fn the_page_follows_the_selection() {
        assert_eq!(page(0, 0, 9), 0..0);
        assert_eq!(page(3, 0, 9), 0..3);
        assert_eq!(page(12, 8, 9), 0..9);
        assert_eq!(page(12, 9, 9), 9..12);
        assert_eq!(page(12, 99, 9), 9..12);
        // 1 ページ 5 件
        assert_eq!(page(12, 4, 5), 0..5);
        assert_eq!(page(12, 5, 5), 5..10);
        assert_eq!(page(12, 11, 5), 10..12);
        // 範囲の外の値は、収める
        assert_eq!(page(12, 0, 0), 0..1);
        assert_eq!(page(30, 0, 99), 0..9);
    }

    fn items(count: usize) -> Vec<String> {
        (1..=count).map(|i| format!("語{i}")).collect()
    }

    fn texts(lines: &Lines) -> Vec<(&str, Option<&str>)> {
        lines
            .rows
            .iter()
            .map(|r| (r.text.as_str(), r.hint))
            .collect()
    }

    fn numbers(lines: &Lines) -> Vec<Option<usize>> {
        lines.rows.iter().map(|r| r.number).collect()
    }

    #[test]
    fn the_servers_keys_choose_the_window() {
        let mut candidates = Candidates {
            items: items(3),
            selected: 1,
            ..Candidates::default()
        };
        // 古いサーバーは、足したキーを送らない(変換中の窓になる)
        assert_eq!(
            selection_and_style(&candidates),
            (Some(1), Style::Conversion)
        );
        candidates.kind = CandidatesKind::Input;
        candidates.prediction_start = 1;
        candidates.unselected = true;
        assert_eq!(
            selection_and_style(&candidates),
            (
                None,
                Style::Input {
                    prediction_start: 1
                }
            )
        );
    }

    #[test]
    fn the_conversion_window_numbers_the_page() {
        let shown = lines(&items(11), Some(9), Style::Conversion, 9);
        assert_eq!(texts(&shown), [("語10", None), ("語11", None)]);
        assert_eq!(numbers(&shown), [Some(1), Some(2)]);
        assert_eq!(shown.selected, Some(0));
        assert_eq!(shown.footer.as_deref(), Some("候補 10/11"));
        assert_eq!(lines(&items(3), Some(0), Style::Conversion, 9).footer, None);
        // 1 ページ 5 件なら、5 件を超えると「候補 n/N」が出る
        let five = lines(&items(7), Some(6), Style::Conversion, 5);
        assert_eq!(texts(&five), [("語6", None), ("語7", None)]);
        assert_eq!(five.footer.as_deref(), Some("候補 7/7"));
        assert_eq!(lines(&items(5), Some(0), Style::Conversion, 5).footer, None);
    }

    #[test]
    fn the_input_window_separates_candidates_from_predictions() {
        let style = Style::Input {
            prediction_start: 2,
        };
        let shown = lines(&items(5), None, style, 9);
        assert_eq!(numbers(&shown), [None; 5]);
        assert_eq!(
            texts(&shown),
            [
                ("語1", Some("Space")),
                ("語2", None),
                ("語3", Some("Tab")),
                ("語4", None),
                ("語5", None),
            ]
        );
        assert_eq!(shown.selected, None);
        assert_eq!(shown.separators, vec![2]);
        assert_eq!(shown.footer, None);
        assert_eq!(lines(&items(5), Some(3), style, 9).selected, Some(3));
    }

    #[test]
    fn with_only_predictions_or_only_candidates_there_is_no_separator() {
        let only_predictions = lines(
            &items(3),
            None,
            Style::Input {
                prediction_start: 0,
            },
            9,
        );
        assert!(only_predictions.separators.is_empty());
        assert_eq!(only_predictions.rows[0].hint, Some("Tab"));
        let only_candidates = lines(
            &items(2),
            None,
            Style::Input {
                prediction_start: 2,
            },
            9,
        );
        assert!(only_candidates.separators.is_empty());
        assert_eq!(only_candidates.rows[0].hint, Some("Space"));
        assert_eq!(lines(&[], None, Style::Conversion, 9), Lines::default());
    }

    #[test]
    fn it_opens_below_the_text() {
        assert_eq!(place(at(100, 200), 300, 400, WORK), (100, 220));
    }

    #[test]
    fn it_opens_above_when_there_is_no_room_below() {
        assert_eq!(place(at(100, 900), 300, 400, WORK), (100, 500));
    }

    #[test]
    fn it_stays_on_the_screen() {
        // 右端
        assert_eq!(place(at(1900, 200), 300, 400, WORK).0, 1620);
        // 左に別の画面がある並び(負の座標)
        let left_monitor = Rect {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        };
        assert_eq!(place(at(-2000, 100), 300, 400, left_monitor).0, -1920);
        // 上にも下にも入らない高さでは、画面の上端
        assert_eq!(place(at(100, 500), 300, 2000, WORK).1, 0);
        // 文字が画面の下にはみ出していても、窓は画面の中
        assert_eq!(place(at(100, 1100), 300, 400, WORK).1, 640);
    }

    #[test]
    fn a_suggestion_goes_on_top_and_takes_the_first_tab() {
        let items: Vec<String> = ["感想を", "感想を果たせずに", "感想を果たせずにいる"]
            .map(String::from)
            .to_vec();
        let shown = with_suggestion(
            lines(
                &items,
                None,
                Style::Input {
                    prediction_start: 1,
                },
                9,
            ),
            "乾燥を",
        );
        assert_eq!(
            texts(&shown),
            [
                ("もしかして\u{3000}乾燥を", Some("Tab")),
                ("感想を", Some("Space")),
                ("感想を果たせずに", None),
                ("感想を果たせずにいる", None),
            ]
        );
        assert_eq!(shown.selected, None);
        assert_eq!(shown.separators, vec![1, 2]);

        // 変換中: 番号と、選んでいる行は、そのまま 1 行下に
        let shown = with_suggestion(lines(&items[..1], Some(0), Style::Conversion, 9), "乾燥を");
        assert_eq!(numbers(&shown), [None, Some(1)]);
        assert_eq!(shown.selected, Some(1));
        assert_eq!(shown.separators, vec![1]);

        // ほかの行がなければ、この行だけ(区切りなし)
        let shown = with_suggestion(Lines::default(), "乾燥を");
        assert_eq!(texts(&shown), [("もしかして\u{3000}乾燥を", Some("Tab"))]);
        assert!(shown.separators.is_empty());
    }

    #[test]
    fn a_notice_has_plain_rows() {
        let shown = lines(&notice_lines("準備中です"), None, Style::Notice, 9);
        assert_eq!(shown.rows.len(), 1);
        assert_eq!(shown.rows[0].text, "準備中です");
        assert!(shown.rows[0].number.is_none() && shown.rows[0].hint.is_none());
        assert!(shown.selected.is_none() && shown.footer.is_none());
    }

    #[test]
    fn a_long_notice_is_split_without_losing_anything() {
        let text = "Windows の設定で、マイクが許可されていません。Windows の「設定」→「プライバシーとセキュリティ」→「マイク」で、「デスクトップ アプリにマイクへのアクセスを許可する」をオンにしてください";
        let shown = notice_lines(text);
        assert_eq!(shown.concat(), text);
        assert!(
            shown
                .iter()
                .all(|l| (1..=NOTICE_WIDTH).contains(&l.chars().count()))
        );
        assert_eq!(shown[0], "Windows の設定で、");
        assert_eq!(shown[1], "マイクが許可されていません。");
    }

    #[test]
    fn the_reading_is_shown_only_for_candidates_that_are_not_just_kana() {
        // 設定画面のプレビューの見本と同じ
        for text in ["きな粉餅", "黄な粉餅", "黄粉", "キナ粉餅", "きなこ餅"] {
            assert!(shows_reading(text, "きなこもち"), "{text}");
        }
        for text in ["きなこもち", "キナコモチ", "ｷﾅｺﾓﾁ", "コーヒー", "ゝヽ・"]
        {
            assert!(!shows_reading(text, "きなこもち"), "{text}");
        }
        // 読みがない・表記が読みと同じ
        assert!(!shows_reading("黄粉", ""));
        assert!(!shows_reading("abc", "abc"));
        // 英字の候補には出さない
        for text in ["Vf", "V f", "VF", "ｖｆ", "Ｖ　Ｆ", "V-f", "v2", "KINAKO"] {
            assert!(!shows_reading(text, "Vf"), "{text}");
        }
        // 漢字が混ざれば出す
        assert!(shows_reading("A型", "えーがた"));
    }

    #[test]
    fn forgetting_is_explained_only_for_a_learned_candidate() {
        let mut candidates = Candidates {
            kind: CandidatesKind::Conversion,
            ..Candidates::default()
        };
        assert_eq!(footer_note(&candidates, None), None);
        candidates.learned = true;
        assert_eq!(footer_note(&candidates, None), Some(FORGET_NOTE));
        // 知らせが先
        assert_eq!(
            footer_note(&candidates, Some("登録しました")),
            Some("登録しました")
        );
        // 入力中は、消せないので出さない
        candidates.kind = CandidatesKind::Input;
        assert_eq!(footer_note(&candidates, None), None);
    }
}
