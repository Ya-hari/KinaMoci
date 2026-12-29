//! 「辞書パック」のページの、「取り込んだ辞書」の欄。ファイルを選んで取り込む、オン・オフ、削除。
//!
//! 辞書を持つのはサーバーで、ここは管理用パイプで頼むだけ(`docs/dev/imported-dictionaries.md`)。
//! 一覧は、サーバーの状態(`GetStatus` の `imported`)と一緒に届く。

use std::path::{Path, PathBuf};

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use kinamoci_core::userdict;
use kinamoci_ipc::client::ClientError;
use kinamoci_ipc::protocol::{ErrorCode, ImportedDictionaryInfo, ImportedState};

use crate::controls::{self, Click};
use crate::theme;
use crate::user_words;
use crate::user_words_page::Client;
use crate::window::{connect, group, note, row};

/// 取り込むファイルの大きさの上限(サーバーと同じ)。
const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;

/// 取り込む前に見せる内容。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Preview {
    path: PathBuf,
    name: String,
    words: usize,
    skipped: usize,
    conjugated: usize,
}

impl Preview {
    fn new(path: &Path, bytes: &[u8]) -> Result<Preview, &'static str> {
        let read = userdict::read_export(bytes, 0).ok_or("このファイルは読めませんでした")?;
        if read.words.is_empty() {
            return Err("取り込める語がありませんでした");
        }
        Ok(Preview {
            path: path.to_path_buf(),
            name: path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            words: read.words.len(),
            skipped: read.skipped,
            conjugated: read.conjugated,
        })
    }

    fn text(&self) -> String {
        let mut text = format!("{} 語を取り込みます", with_commas(self.words as u64));
        for (n, what) in [
            (self.skipped, "読めない行"),
            (self.conjugated, "動詞と形容詞(取り込みません)"),
        ] {
            if n > 0 {
                text.push_str(&format!("・{what} {}", with_commas(n as u64)));
            }
        }
        text
    }
}

/// 3 桁ごとに区切る。
fn with_commas(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 一覧の 1 行の説明。
fn detail(d: &ImportedDictionaryInfo) -> String {
    match d.state {
        ImportedState::Building => "取り込んでいます…".into(),
        ImportedState::Failed => format!("使えません: {}", d.message),
        ImportedState::Ready | ImportedState::Unknown => format!("{} 語", with_commas(d.words)),
    }
}

/// サーバーが断った理由。
fn explain(error: &ClientError) -> String {
    match error {
        ClientError::Server(e) if e.code == ErrorCode::InvalidRequest => e.message.clone(),
        _ => user_words::explain(error).into(),
    }
}

fn read_preview(path: &Path) -> Result<Preview, &'static str> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| "このファイルは開けませんでした")?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err("ファイルが大きすぎます");
    }
    Preview::new(path, &bytes)
}

type Listed = Option<Vec<ImportedDictionaryInfo>>;

pub struct ImportedSection {
    /// サーバーから届いた一覧(止まっている・古いサーバーなら `None`)
    list: Listed,
    /// ファイルを読んでいるか、サーバーに頼んでいるところ
    busy: bool,
    preview: Option<Preview>,
    /// 削除してよいか確かめている辞書の ID
    confirm_remove: Option<String>,
    error: Option<String>,
}

impl ImportedSection {
    pub fn new() -> Self {
        Self {
            list: None,
            busy: false,
            preview: None,
            confirm_remove: None,
            error: None,
        }
    }

    /// ほかのページに移った。
    pub fn leave(&mut self) {
        self.preview = None;
        self.confirm_remove = None;
        self.error = None;
    }

    /// サーバーの状態が届いた。
    pub fn set_list(&mut self, list: Listed, cx: &mut Context<Self>) {
        // 頼んでいる間に届いたものは、頼む前の状態かもしれない
        if !self.busy && self.list != list {
            self.list = list;
            cx.notify();
        }
    }

    /// 別のスレッドでサーバーに頼んで、終わったら、一覧を読み直して画面に反映する。
    fn ask(
        &mut self,
        cx: &mut Context<Self>,
        job: impl FnOnce(&mut Client) -> Result<(), ClientError> + Send + 'static,
    ) {
        self.busy = true;
        self.error = None;
        self.confirm_remove = None;
        self.preview = None;
        let task = cx.background_executor().spawn(async move {
            let mut client = connect().map_err(|_| {
                "サーバーが動いていません。何か 1 文字入力してから、もう一度試してください"
                    .to_string()
            })?;
            let done = job(&mut client).map_err(|e| explain(&e));
            let list = client.get_status().ok().map(|status| status.imported);
            Ok::<_, String>((done, list))
        });
        cx.spawn(async move |section, cx| {
            let result = task.await;
            let _ = section.update(cx, |section, cx| {
                section.busy = false;
                match result {
                    Ok((done, list)) => {
                        section.error = done.err();
                        if let Some(list) = list {
                            section.list = list;
                        }
                    }
                    Err(message) => section.error = Some(message),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// ファイルを選んでもらって、取り込む内容を確かめる行を出す。
    fn choose_file(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.preview = None;
        self.confirm_remove = None;
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("取り込む".into()),
        });
        cx.spawn(async move |section, cx| {
            // 選ばずに閉じたときは、何もしない
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = section.update(cx, |section, cx| {
                section.busy = true;
                cx.notify();
            });
            let preview = cx
                .background_executor()
                .spawn(async move { read_preview(&path) })
                .await;
            let _ = section.update(cx, |section, cx| {
                section.busy = false;
                match preview {
                    Ok(preview) => section.preview = Some(preview),
                    Err(reason) => section.error = Some(reason.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn import(&mut self, cx: &mut Context<Self>) {
        let Some(preview) = self.preview.take() else {
            return;
        };
        self.ask(cx, move |client| {
            client
                .import_dictionary(&preview.path.to_string_lossy(), &preview.name)
                .map(|_| ())
        });
    }

    fn tap(
        cx: &mut Context<Self>,
        enabled: bool,
        f: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Option<Click> {
        enabled.then(|| -> Click { Box::new(cx.listener(move |section, _, _, cx| f(section, cx))) })
    }

    /// 1 つの辞書の行。右に、オン・オフと削除。
    fn dictionary(&self, d: &ImportedDictionaryInfo, cx: &mut Context<Self>) -> AnyElement {
        let ready = !self.busy && d.state != ImportedState::Building;
        let controls = h_flex().flex_none().gap(px(8.));
        let (text, controls) = if self.confirm_remove.as_ref() == Some(&d.id) {
            let id = d.id.clone();
            let controls = controls
                .child(controls::button(
                    SharedString::from(format!("keep-{}", d.id)),
                    "やめる",
                    false,
                    Self::tap(cx, true, |section, cx| {
                        section.confirm_remove = None;
                        cx.notify();
                    }),
                ))
                .child(controls::button(
                    SharedString::from(format!("remove-{}", d.id)),
                    "削除する",
                    true,
                    Self::tap(cx, ready, move |section, cx| {
                        let id = id.clone();
                        section.ask(cx, move |client| client.remove_imported_dictionary(&id));
                    }),
                ));
            let text = "この辞書を KinaMoci から削除します。取り込んだ元のファイルは消えません";
            (text.to_string(), controls)
        } else {
            let (id, on) = (d.id.clone(), !d.enabled);
            let ask_id = d.id.clone();
            let controls = controls
                .child(controls::button(
                    SharedString::from(format!("ask-{}", d.id)),
                    "削除…",
                    false,
                    Self::tap(cx, ready, move |section, cx| {
                        section.confirm_remove = Some(ask_id.clone());
                        cx.notify();
                    }),
                ))
                .child(controls::switch(
                    SharedString::from(format!("switch-{}", d.id)),
                    d.enabled,
                    // 取り込めなかったものには、使える中身がない
                    Self::tap(cx, ready && d.words > 0, move |section, cx| {
                        let id = id.clone();
                        section.ask(cx, move |client| client.set_imported_dictionary(&id, on));
                    }),
                ));
            (detail(d), controls)
        };
        row(SharedString::from(d.name.clone()), text, controls)
    }
}

impl Render for ImportedSection {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows = vec![group("取り込んだ辞書")];
        let list = self.list.clone().unwrap_or_default();
        rows.extend(list.iter().map(|d| self.dictionary(d, cx)));
        if let Some(preview) = &self.preview {
            rows.push(row(
                SharedString::from(preview.name.clone()),
                preview.text(),
                h_flex()
                    .flex_none()
                    .gap(px(8.))
                    .child(controls::button(
                        "dictionary-cancel",
                        "やめる",
                        false,
                        Self::tap(cx, true, |section, cx| {
                            section.preview = None;
                            cx.notify();
                        }),
                    ))
                    .child(controls::button(
                        "dictionary-import",
                        "取り込む",
                        true,
                        Self::tap(cx, !self.busy, |section, cx| section.import(cx)),
                    )),
            ));
        } else {
            let building = list.iter().any(|d| d.state == ImportedState::Building);
            let ready = self.list.is_some() && !self.busy && !building;
            rows.push(row(
                "ファイルから取り込む",
                "Microsoft IME・Google 日本語入力・ATOK・KinaMoci のテキストの書き出し",
                controls::button(
                    "dictionary-choose",
                    "ファイルを選ぶ…",
                    false,
                    Self::tap(cx, ready, |section, cx| section.choose_file(cx)),
                ),
            ));
        }
        if let Some(error) = &self.error {
            rows.push(line(error.clone(), theme::bad()));
        } else if self.list.is_none() && !self.busy {
            rows.push(line(
                "エンジンが止まっているか、版が古いので、いまは取り込めません。何か 1 文字入力すると、エンジンが動きます",
                theme::text_sub(),
            ));
        }
        rows.push(line(
            "ユーザー辞書とは別に、ひとまとまりで持ちます。中身はこの PC の中だけに置き、外には送りません",
            theme::text_sub(),
        ));
        v_flex().w_full().gap(px(4.)).children(rows)
    }
}

/// 行の下に出す文(長ければ折り返す)。
fn line(text: impl Into<SharedString>, color: Hsla) -> AnyElement {
    div()
        .px(px(10.))
        .child(note(text, color))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    // GPUI の `test` と名前がぶつかるので、使うものだけを読み込む
    use super::{ImportedDictionaryInfo, ImportedState, Path, Preview, detail, with_commas};

    #[test]
    fn the_preview_counts_words_and_takes_the_file_name() {
        let text = "!!ATOK_TANGO_TEXT_HEADER_1\nきなこ\t黄粉\t名詞\nはし\t走\tラ行五段\nだめ\n";
        let p = Preview::new(Path::new("用語集.txt"), text.as_bytes()).unwrap();
        assert_eq!((p.name.as_str(), p.words), ("用語集", 1));
        assert_eq!(
            p.text(),
            "1 語を取り込みます・読めない行 1・動詞と形容詞(取り込みません) 1"
        );
        assert!(Preview::new(Path::new("a"), b"hello").is_err());
    }

    #[test]
    fn numbers_and_states_are_easy_to_read() {
        assert_eq!(with_commas(12), "12");
        assert_eq!(with_commas(500_000), "500,000");
        let mut d = ImportedDictionaryInfo {
            id: "d1".into(),
            name: "a".into(),
            enabled: true,
            words: 1234,
            state: ImportedState::Ready,
            message: "だめ".into(),
        };
        assert_eq!(detail(&d), "1,234 語");
        d.state = ImportedState::Failed;
        assert_eq!(detail(&d), "使えません: だめ");
    }
}
