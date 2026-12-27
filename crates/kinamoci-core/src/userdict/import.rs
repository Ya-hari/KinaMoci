//! ほかの IME のユーザー辞書(テキストの書き出し)の取り込み。コードは自分で書いたもので、ほかの IME のコードは写していない。
//!
//! - Microsoft IME: 辞書ツールの「テキストファイルで出力」。UTF-16、`!` で始まる行は飛ばす。「読み・表記・品詞」のタブ区切り
//! - Google 日本語入力(Mozc): 辞書ツールの「エクスポート」。「読み・表記・品詞・メモ」のタブ区切り
//! - ATOK: 先頭の行が `!!ATOK_TANGO_TEXT_HEADER_1` の「読み・単語・品詞」のタブ区切りと、古い版(`!ATOK12` など)のカンマ区切り
//! - KinaMoci: [`UserDictionary::to_text`] の形

use kinamoci_dict::kana::katakana_to_hiragana;

use super::{Pos, UnknownFormat, UserDictionary, UserWord, valid_reading};

/// 取り込みの結果。反映する前に、数を利用者に見せる。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportResult {
    /// 取り込める語(読みはひらがなに直してある)
    pub words: Vec<UserWord>,
    /// 読めなかった行・読みをひらがなにできなかった行の数
    pub skipped: usize,
    /// 活用する語(ATOK の動詞と形容詞)なので、取り込まなかった数。語幹だけを名詞にすると、おかしな表記になるため
    pub conjugated: usize,
    /// 品詞が KinaMoci にないので、名詞にした数
    pub pos_defaulted: usize,
}

/// バイト列を文字列にする。BOM つきの UTF-16(LE/BE)と、UTF-8(BOM はあってもなくても)を読む。
/// BOM がなくて UTF-8 でもなければ、0 のバイトがあれば UTF-16 LE、なければ Shift_JIS とみなす。読めなければ `None`。
pub fn decode_text(bytes: &[u8]) -> Option<String> {
    let utf16 = |bytes: &[u8], le: bool| -> Option<String> {
        if !bytes.len().is_multiple_of(2) {
            return None;
        }
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&p| {
                if le {
                    u16::from_le_bytes(p)
                } else {
                    u16::from_be_bytes(p)
                }
            })
            .collect();
        String::from_utf16(&units).ok()
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => utf16(rest, true),
        [0xfe, 0xff, rest @ ..] => utf16(rest, false),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8(rest.to_vec()).ok(),
        _ => match String::from_utf8(bytes.to_vec()) {
            Ok(text) => Some(text),
            Err(_) if bytes.contains(&0) => utf16(bytes, true),
            Err(_) => encoding_rs::SHIFT_JIS
                .decode_without_bom_handling_and_without_replacement(bytes)
                .map(|text| text.into_owned()),
        },
    }
}

/// 他の IME の品詞の名前を、KinaMoci の品詞にする。`true` は、当てはまるものがなくて名詞にしたとき。
fn map_pos(name: &str) -> (Pos, bool) {
    let pos = match name.trim() {
        "名詞" | "固有名詞" | "普通名詞" | "一般名詞" | "固有一般" | "固有商品" => {
            Pos::Noun
        }
        "人名" | "姓" | "名" | "姓名" | "固有人名" | "固有人姓" | "固有人他" => {
            Pos::Person
        }
        "地名" | "地域" | "固有地名" => Pos::Place,
        "組織" | "固有組織" => Pos::Org,
        "短縮よみ" | "短縮読み" => Pos::Short,
        "顔文字" => Pos::Emoticon,
        "そのほか" | "その他" => Pos::Other,
        _ => return (Pos::Noun, true),
    };
    (pos, false)
}

/// 「読み・表記・品詞・メモ」のタブ区切り。`comment` で始まる行と、空行は飛ばす(数えない)。
fn tab_separated(text: &str, comment: Option<char>, day: u32) -> ImportResult {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut result = ImportResult::default();
    for line in text.lines() {
        if line.trim().is_empty() || comment.is_some_and(|c| line.starts_with(c)) {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 2 {
            result.skipped += 1;
            continue;
        }
        let reading = to_hiragana(f[0].trim());
        let surface = f[1].trim();
        if !valid_reading(&reading) || surface.is_empty() || surface.chars().any(char::is_control) {
            result.skipped += 1;
            continue;
        }
        let (pos, defaulted) = f.get(2).map_or((Pos::Noun, false), |p| map_pos(p));
        result.pos_defaulted += usize::from(defaulted);
        result.words.push(UserWord {
            reading,
            surface: surface.to_string(),
            pos,
            memo: f.get(3).map(|m| m.trim().to_string()).unwrap_or_default(),
            day,
        });
    }
    result
}

/// Microsoft IME のテキスト書き出し(文字にしたもの。バイト列は [`decode_text`] で)。
pub fn from_microsoft_ime(text: &str, day: u32) -> ImportResult {
    tab_separated(text, Some('!'), day)
}

/// Google 日本語入力(Mozc)のエクスポート。
pub fn from_mozc(text: &str, day: u32) -> ImportResult {
    tab_separated(text, Some('#'), day)
}

/// 半角カタカナ(濁点・半濁点は次の字)とカタカナを、ひらがなにする。
fn to_hiragana(text: &str) -> String {
    const FULL: &str = "ヲァィゥェォャュョッーアイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワン";
    if !text.chars().any(|c| ('\u{ff66}'..='\u{ff9f}').contains(&c)) {
        return katakana_to_hiragana(text);
    }
    let mut out = String::new();
    for c in text.chars() {
        // 濁音と半濁音は、清音のすぐ後ろの文字番号にある(ハ・バ・パ)
        let mark = match c {
            'ﾞ' => 1,
            'ﾟ' => 2,
            _ => 0,
        };
        let voiced = out.chars().last().and_then(|last| match (last, mark) {
            ('ウ', 1) => Some('ヴ'),
            ('カ'..='ト', 1) | ('ハ'..='ホ', 1 | 2) => char::from_u32(last as u32 + mark),
            _ => None,
        });
        if let Some(voiced) = voiced {
            out.pop();
            out.push(voiced);
            continue;
        }
        let full = (c as u32)
            .checked_sub(0xff66)
            .and_then(|i| FULL.chars().nth(i as usize));
        out.push(full.unwrap_or(c));
    }
    katakana_to_hiragana(&out)
}

/// ATOK の書き出しか(先頭の行が `!!ATOK_TANGO_TEXT_HEADER_1` か、古い版の `!ATOK12` など)。
fn is_atok(text: &str) -> bool {
    let first = text.trim_start_matches('\u{feff}').lines().next();
    first.is_some_and(|line| {
        let name = line.trim_start_matches(['!', '！']);
        name.len() < line.len()
            && name
                .get(..4)
                .is_some_and(|head| head.eq_ignore_ascii_case("ATOK"))
    })
}

/// 古い ATOK の、カンマ(か読点)区切りの 1 行を分ける。引用符で囲んだところの区切りは、文字として読む。
fn split_commas(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut quote = None;
    for c in line.chars() {
        let field = fields.last_mut().expect("1 つ以上ある");
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (None, '"' | '\'') if field.is_empty() => quote = Some(c),
            (None, ',' | '，' | '、') => fields.push(String::new()),
            _ => field.push(c),
        }
    }
    fields
}

/// ATOK の品詞(古い版は番号でも書ける)。活用する語(動詞と形容詞)は `None`。
fn atok_pos(name: &str) -> Option<(Pos, bool)> {
    // 自動登録などの印が、後ろに付くことがある
    let name = name.trim().trim_end_matches(['*', '$']);
    Some(match name {
        "4" => (Pos::Person, false),
        "5" => (Pos::Place, false),
        "6" => (Pos::Org, false),
        "1" | "8" => (Pos::Noun, false),
        // 23〜37 は、動詞と形容詞
        _ if name.parse().is_ok_and(|n: u32| (23..=37).contains(&n)) => return None,
        // 「形容動詞」「形動」は、語幹(「静か」)がそのまま使える
        "形容動詞" => (Pos::Noun, true),
        _ if ["五段", "一段", "変動詞", "動詞", "形容詞"]
            .iter()
            .any(|kind| name.contains(kind)) =>
        {
            return None;
        }
        _ => map_pos(name),
    })
}

/// ATOK のテキストの書き出し(`!` で始まる行は飛ばす)。
pub fn from_atok(text: &str, day: u32) -> ImportResult {
    let mut result = ImportResult::default();
    for line in text.trim_start_matches('\u{feff}').lines() {
        if line.trim().is_empty() || line.starts_with(['!', '！']) {
            continue;
        }
        let fields: Vec<String> = if line.contains('\t') {
            line.split('\t').map(str::to_string).collect()
        } else {
            split_commas(line)
        };
        let reading = to_hiragana(fields[0].trim());
        let surface = fields.get(1).map_or("", |s| s.trim());
        if !valid_reading(&reading) || !super::valid_surface(surface) {
            result.skipped += 1;
            continue;
        }
        let Some((pos, defaulted)) = fields
            .get(2)
            .map_or(Some((Pos::Noun, false)), |p| atok_pos(p))
        else {
            result.conjugated += 1;
            continue;
        };
        result.pos_defaulted += usize::from(defaulted);
        result.words.push(UserWord {
            reading,
            surface: surface.to_string(),
            pos,
            memo: String::new(),
            day,
        });
    }
    result
}

/// 書き出しのファイル(KinaMoci・ATOK・Microsoft IME・Mozc)を読む。形式は、中身で見分ける。文字として読めなければ `None`。
pub fn read_export(bytes: &[u8], day: u32) -> Option<ImportResult> {
    let text = decode_text(bytes)?;
    if let Ok(result) = from_kinamoci(&text) {
        return Some(result);
    }
    Some(if is_atok(&text) {
        from_atok(&text, day)
    } else if text.trim_start_matches('\u{feff}').starts_with('!') {
        // Microsoft IME の書き出しは、`!` で始まる説明の行がある
        from_microsoft_ime(&text, day)
    } else {
        from_mozc(&text, day)
    })
}

/// KinaMoci の形。
pub fn from_kinamoci(text: &str) -> Result<ImportResult, UnknownFormat> {
    let (dictionary, skipped) = UserDictionary::from_text(text)?;
    Ok(ImportResult {
        words: dictionary.words().to_vec(),
        skipped,
        ..ImportResult::default()
    })
}

impl UserDictionary {
    /// 取り込む。すでにある同じ読みと表記は、取り込まず(古いまま)、飛ばした数を返す。取り込んだ数は `.0`。
    pub fn import(&mut self, words: &[UserWord]) -> (usize, usize) {
        let (mut added, mut already) = (0, 0);
        for w in words {
            if self.lookup(&w.reading).any(|e| e.surface == w.surface) {
                already += 1;
            } else if self.add(w.clone()) {
                added += 1;
            }
        }
        (added, already)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16le(text: &str) -> Vec<u8> {
        let mut bytes = vec![0xff, 0xfe];
        for unit in text.encode_utf16() {
            bytes.extend(unit.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn decodes_utf16_and_utf8() {
        assert_eq!(decode_text(&utf16le("あ\t亜\n")).unwrap(), "あ\t亜\n");
        assert_eq!(decode_text("あ".as_bytes()).unwrap(), "あ");
        let mut bom = vec![0xef, 0xbb, 0xbf];
        bom.extend("あ".as_bytes());
        assert_eq!(decode_text(&bom).unwrap(), "あ");
        assert!(decode_text(&[0xff, 0xfe, 0x00]).is_none());
    }

    #[test]
    fn microsoft_ime_export() {
        let text = "!Microsoft IME Dictionary Tool\n!Version: 98.10\n\
                    きなもち\tKinaMoci\t名詞\n\
                    たなか\t田中\t人名\n\
                    ニチニチ\t日々\t副詞\n\
                    abc\tx\t名詞\n\
                    ばらばら\n";
        let r = from_microsoft_ime(text, 100);
        assert_eq!(r.words.len(), 3);
        assert_eq!((r.skipped, r.pos_defaulted), (2, 1));
        assert_eq!(r.words[1].pos, Pos::Person);
        // カタカナの読みは、ひらがなに直す
        assert_eq!(r.words[2].reading, "にちにち");
        assert_eq!(r.words[2].pos, Pos::Noun);
        assert_eq!(r.words[0].day, 100);
    }

    #[test]
    fn mozc_export_keeps_the_memo() {
        let r = from_mozc("きなもち\tKinaMoci\t固有名詞\tアプリ名\n#comment\n", 1);
        assert_eq!(r.words.len(), 1);
        assert_eq!((r.words[0].memo.as_str(), r.skipped), ("アプリ名", 0));
    }

    #[test]
    fn atok_export_is_read_and_conjugated_words_are_left_out() {
        let text = "!!ATOK_TANGO_TEXT_HEADER_1\r\n\
                    きなもち\tKinaMoci\t固有一般*\r\n\
                    やまだ\t山田\t固有人姓\r\n\
                    ｶﾞｯｺｳﾊﾟﾝ\t学校パン\t名詞\r\n\
                    はし\t走\tラ行五段\r\n\
                    うつくし\t美し\t形容詞\r\n\
                    しずか\t静か\t形容動詞\r\n\
                    だめ\r\n";
        let r = read_export(&utf16le(text), 7).unwrap();
        let found: Vec<_> = r
            .words
            .iter()
            .map(|w| (w.reading.as_str(), w.surface.as_str(), w.pos))
            .collect();
        assert_eq!(
            found,
            [
                ("きなもち", "KinaMoci", Pos::Noun),
                ("やまだ", "山田", Pos::Person),
                ("がっこうぱん", "学校パン", Pos::Noun),
                ("しずか", "静か", Pos::Noun),
            ]
        );
        assert_eq!((r.skipped, r.conjugated, r.pos_defaulted), (1, 2, 1));
    }

    #[test]
    fn old_atok_files_use_commas_quotes_and_numbers() {
        let text = "!ATOK12\n!説明\nとうきょう,東京,5\nあいさつ,\"はい、どうも\",1\nかく,書,23\n";
        let (sjis, _, _) = encoding_rs::SHIFT_JIS.encode(text);
        let r = read_export(&sjis, 0).unwrap();
        assert_eq!(r.words[0].pos, Pos::Place);
        assert_eq!(r.words[1].surface, "はい、どうも");
        assert_eq!((r.words.len(), r.conjugated), (2, 1));
    }

    #[test]
    fn importing_skips_words_already_there() {
        let mut d = UserDictionary::new();
        let r = from_mozc("あ\t亜\t名詞\nあ\t阿\t名詞\n", 1);
        assert_eq!(d.import(&r.words), (2, 0));
        assert_eq!(d.import(&r.words), (0, 2));
        assert_eq!(d.len(), 2);
    }

    #[test]
    fn kinamoci_format_is_read_back() {
        let mut d = UserDictionary::new();
        d.import(&from_mozc("あ\t亜\t名詞\n", 1).words);
        let r = from_kinamoci(&d.to_text()).unwrap();
        assert_eq!(r.words.len(), 1);
        assert!(from_kinamoci("x").is_err());
    }
}
