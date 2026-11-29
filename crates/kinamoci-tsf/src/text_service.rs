//! テキストサービス本体(TSF の `ITfTextInputProcessorEx`)。
//!
//! 流れ:
//! 1. ユーザーが「KinaMoci」を選ぶと、アプリごとに、このオブジェクトが作られて `Activate` が呼ばれる。
//!    ここで、キー入力を受け取る口(`ITfKeyEventSink`)をシステムに登録する
//! 2. キーが押されるたびに、`OnTestKeyDown`(受け取るか)と `OnKeyDown`(実際の処理)が呼ばれる
//! 3. 入力中の文字列は、アプリの文字入力欄に「コンポジション」(下線付きの仮の文字)として出す。
//!    アプリの文字を書き換えるときは、必ず「編集セッション」の中で行う(TSF の決まり)
//!
//! いまは、エンジンにつなぐ前の段階。ローマ字をひらがなにして出し、Enter か Space でひらがなのまま確定する。

use std::cell::RefCell;
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};

use kinamoci_core::romaji::RomajiTable;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::TextServices::{
    CLSID_TF_CategoryMgr, GUID_PROP_ATTRIBUTE, IEnumTfDisplayAttributeInfo, ITfCategoryMgr,
    ITfComposition, ITfCompositionSink, ITfCompositionSink_Impl, ITfContext, ITfContextComposition,
    ITfDisplayAttributeInfo, ITfDisplayAttributeProvider, ITfDisplayAttributeProvider_Impl,
    ITfEditSession, ITfEditSession_Impl, ITfInsertAtSelection, ITfKeyEventSink,
    ITfKeyEventSink_Impl, ITfKeystrokeMgr, ITfRange, ITfTextInputProcessor_Impl,
    ITfTextInputProcessorEx, ITfTextInputProcessorEx_Impl, ITfThreadMgr, TF_AE_NONE, TF_ANCHOR_END,
    TF_ES_READWRITE, TF_ES_SYNC, TF_IAS_QUERYONLY, TF_SELECTION, TF_SELECTIONSTYLE,
};
use windows::core::{BOOL, GUID, IUnknownImpl, Interface, Ref, Result, implement};

use crate::com::{OBJECT_COUNT, call, guarded};
use crate::display_attribute;
use crate::guids::GUID_DISPLAY_ATTRIBUTE_INPUT;
use crate::input::{Decision, Preedit, decide};
use crate::keys;
use crate::log::{self, log};

/// ローマ字の表は、どのアプリでも同じなので、1度だけ作る(`Arc` で共有する)。
fn romaji_table() -> Arc<RomajiTable> {
    static TABLE: OnceLock<Arc<RomajiTable>> = OnceLock::new();
    Arc::clone(TABLE.get_or_init(|| Arc::new(RomajiTable::builtin())))
}

/// UTF-16 の文字列(末尾の 0 なし)。
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// ログに書く、どのアプリで・どの DLL で動いているかの説明。
fn process_summary() -> String {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "?".to_string());
    let dll = crate::registration::dll_path().unwrap_or_else(|_| "?".to_string());
    format!("app={exe} dll={dll} version={}", env!("CARGO_PKG_VERSION"))
}

// ---- 編集セッション ----------------------------------------------------------

type Task = Box<dyn FnOnce(u32) -> Result<()>>;

/// アプリの文字を読み書きするための「編集セッション」。渡された処理を、1度だけ実行する。
#[implement(ITfEditSession)]
struct EditSession {
    task: RefCell<Option<Task>>,
}

impl ITfEditSession_Impl for EditSession_Impl {
    fn DoEditSession(&self, ec: u32) -> Result<()> {
        guarded("DoEditSession", || {
            let task = self.task.borrow_mut().take();
            match task {
                Some(task) => task(ec),
                None => Ok(()),
            }
        })
    }
}

/// `task` を、編集セッションの中で実行する(同期。終わってから戻る)。
fn run_edit_session(
    context: &ITfContext,
    client_id: u32,
    task: impl FnOnce(u32) -> Result<()> + 'static,
) -> Result<()> {
    let session: ITfEditSession = EditSession {
        task: RefCell::new(Some(Box::new(task))),
    }
    .into();
    let hr = call!(context.RequestEditSession(client_id, &session, TF_ES_SYNC | TF_ES_READWRITE))?;
    hr.ok()
}

/// 入力中の文字列の範囲に、下線の見た目を付ける。
fn set_display_attribute(context: &ITfContext, ec: u32, range: &ITfRange, atom: u32) -> Result<()> {
    let property = call!(context.GetProperty(&GUID_PROP_ATTRIBUTE))?;
    let value = VARIANT::from(atom as i32);
    call!(property.SetValue(ec, range, &value))
}

/// 見た目を消す(確定した文字に、下線が残らないように)。
fn clear_display_attribute(context: &ITfContext, ec: u32, range: &ITfRange) -> Result<()> {
    let property = call!(context.GetProperty(&GUID_PROP_ATTRIBUTE))?;
    call!(property.Clear(ec, range))
}

/// カーソルを、範囲の終わりに置く。
fn move_caret_to_end(context: &ITfContext, ec: u32, range: &ITfRange) -> Result<()> {
    let end = call!(range.Clone())?;
    call!(end.Collapse(ec, TF_ANCHOR_END))?;
    let selection = TF_SELECTION {
        range: ManuallyDrop::new(Some(end)),
        style: TF_SELECTIONSTYLE {
            ase: TF_AE_NONE,
            fInterimChar: false.into(),
        },
    };
    let result = call!(context.SetSelection(ec, std::slice::from_ref(&selection)));
    // `TF_SELECTION` の `range` は、自動では解放されない(`ManuallyDrop`)ので、ここで手放す
    drop(ManuallyDrop::into_inner(selection.range));
    result
}

/// 入力中の文字列(`text`)を、コンポジションとして画面に出す。コンポジションがなければ、始める。
fn show_preedit(
    context: ITfContext,
    client_id: u32,
    sink: ITfCompositionSink,
    composition: Rc<RefCell<Option<ITfComposition>>>,
    text: String,
    atom: u32,
) -> Result<()> {
    let session_context = context.clone();
    run_edit_session(&context, client_id, move |ec| {
        let context = session_context;
        let existing = composition.borrow().clone();
        let range = match existing {
            Some(composition) => call!(composition.GetRange())?,
            None => {
                // いまのカーソルの位置(何も書き込まない)から、コンポジションを始める
                let insert: ITfInsertAtSelection = context.cast()?;
                let at = call!(insert.InsertTextAtSelection(ec, TF_IAS_QUERYONLY, &[]))?;
                let starter: ITfContextComposition = context.cast()?;
                let started = call!(starter.StartComposition(ec, &at, &sink))?;
                let range = call!(started.GetRange())?;
                *composition.borrow_mut() = Some(started);
                range
            }
        };
        call!(range.SetText(ec, 0, &wide(&text)))?;
        set_display_attribute(&context, ec, &range, atom)?;
        move_caret_to_end(&context, ec, &range)
    })
}

/// コンポジションを終える。`Some(text)` なら、その文字で確定する。`None` なら、入力中の文字を消す(取り消し)。
fn finish_composition(
    context: ITfContext,
    client_id: u32,
    composition: Rc<RefCell<Option<ITfComposition>>>,
    committed: Option<String>,
) -> Result<()> {
    let session_context = context.clone();
    run_edit_session(&context, client_id, move |ec| {
        let context = session_context;
        let existing = composition.borrow_mut().take();
        let Some(composition) = existing else {
            return Ok(());
        };
        let range = call!(composition.GetRange())?;
        call!(range.SetText(ec, 0, &wide(committed.as_deref().unwrap_or(""))))?;
        if committed.is_some() {
            // 確定した文字に下線が残らないようにして、カーソルを文字の後ろに置く
            let _ = clear_display_attribute(&context, ec, &range);
            move_caret_to_end(&context, ec, &range)?;
        }
        call!(composition.EndComposition(ec))
    })
}

// ---- テキストサービス --------------------------------------------------------

struct State {
    /// `Activate` で受け取ったスレッドマネージャー。`None` なら、動いていない(まだ、または、止めた)
    thread_mgr: Option<ITfThreadMgr>,
    client_id: u32,
    /// 「入力中」の見た目の ID(TSF の「GUID アトム」)
    input_atom: u32,
    preedit: Preedit,
}

#[implement(
    ITfTextInputProcessorEx,
    ITfKeyEventSink,
    ITfCompositionSink,
    ITfDisplayAttributeProvider
)]
pub struct TextService {
    state: RefCell<State>,
    /// 画面に出ている、入力中の文字列(コンポジション)。編集セッションの中の処理と共有する
    composition: Rc<RefCell<Option<ITfComposition>>>,
}

impl TextService {
    pub fn new() -> TextService {
        OBJECT_COUNT.fetch_add(1, Ordering::SeqCst);
        TextService {
            state: RefCell::new(State {
                thread_mgr: None,
                client_id: 0,
                input_atom: 0,
                preedit: Preedit::new(romaji_table()),
            }),
            composition: Rc::new(RefCell::new(None)),
        }
    }

    /// 状態を借りて `f` を呼ぶ。すでに借りられていたら(同じスレッドで入れ子に呼ばれたとき)何もせず `None`。
    fn with_state<R>(&self, f: impl FnOnce(&mut State) -> R) -> Option<R> {
        self.state.try_borrow_mut().ok().map(|mut s| f(&mut s))
    }

    /// 動いている(`Activate` 済み)か。
    fn is_active(&self) -> bool {
        self.state
            .try_borrow()
            .is_ok_and(|s| s.thread_mgr.is_some())
    }

    /// このキーに対する IME の動き。
    fn decision(&self, wparam: WPARAM, lparam: LPARAM) -> Decision {
        if !self.is_active() {
            return Decision::Pass;
        }
        let composing = self.state.try_borrow().is_ok_and(|s| !s.preedit.is_empty());
        // lparam のビット 16〜23 が、スキャンコード
        let scancode = ((lparam.0 >> 16) & 0xFF) as u32;
        let key = keys::to_key(wparam.0 as u32, scancode);
        decide(composing, key, keys::ctrl_or_alt_down())
    }

    /// 入力が止まった状態に戻す(失敗したときなど)。
    fn reset(&self) {
        if let Ok(mut composition) = self.composition.try_borrow_mut() {
            *composition = None;
        }
        self.with_state(|s| s.preedit.clear());
    }
}

impl Default for TextService {
    fn default() -> TextService {
        TextService::new()
    }
}

impl Drop for TextService {
    fn drop(&mut self) {
        OBJECT_COUNT.fetch_sub(1, Ordering::SeqCst);
    }
}

impl ITfTextInputProcessor_Impl for TextService_Impl {
    fn Activate(&self, ptim: Ref<ITfThreadMgr>, tid: u32) -> Result<()> {
        self.ActivateEx(ptim, tid, 0)
    }

    fn Deactivate(&self) -> Result<()> {
        guarded("Deactivate", || {
            let taken = self.with_state(|s| {
                let taken = (s.thread_mgr.take(), s.client_id);
                s.client_id = 0;
                s.preedit.clear();
                taken
            });
            // 起動していなかった(Activate が呼ばれていない)ときは、何もログに書かない
            let was_active = matches!(taken, Some((Some(_), _)));
            if let Some((Some(thread_mgr), client_id)) = taken {
                if let Ok(keystroke) = thread_mgr.cast::<ITfKeystrokeMgr>() {
                    let _ = call!(keystroke.UnadviseKeyEventSink(client_id));
                }
            }
            if let Ok(mut composition) = self.composition.try_borrow_mut() {
                *composition = None;
            }
            if was_active {
                log!("deactivated");
            }
            Ok(())
        })
    }
}

impl ITfTextInputProcessorEx_Impl for TextService_Impl {
    fn ActivateEx(&self, ptim: Ref<ITfThreadMgr>, tid: u32, _flags: u32) -> Result<()> {
        guarded("Activate", || {
            let thread_mgr = ptim.ok()?.clone();
            // 困ったときの止め方: このファイルがあれば、キーを何も受け取らない(アンインストールしなくてよい)
            if log::is_disabled() {
                log!("disabled by the disable file; not taking keys");
                return Ok(());
            }
            let categories: ITfCategoryMgr = call!(CoCreateInstance(
                &CLSID_TF_CategoryMgr,
                None,
                CLSCTX_INPROC_SERVER
            ))?;
            let atom = call!(categories.RegisterGUID(&GUID_DISPLAY_ATTRIBUTE_INPUT))?;

            let sink: ITfKeyEventSink = self.to_interface();
            let keystroke: ITfKeystrokeMgr = thread_mgr.cast()?;
            call!(keystroke.AdviseKeyEventSink(tid, &sink, true))?;

            self.with_state(|s| {
                s.thread_mgr = Some(thread_mgr);
                s.client_id = tid;
                s.input_atom = atom;
                s.preedit.clear();
            });
            log!("activated: {}", process_summary());
            Ok(())
        })
    }
}

impl ITfKeyEventSink_Impl for TextService_Impl {
    fn OnSetFocus(&self, _fforeground: BOOL) -> Result<()> {
        Ok(())
    }

    fn OnTestKeyDown(&self, _pic: Ref<ITfContext>, wparam: WPARAM, lparam: LPARAM) -> Result<BOOL> {
        guarded("OnTestKeyDown", || {
            Ok(BOOL::from(self.decision(wparam, lparam).is_eaten()))
        })
    }

    fn OnTestKeyUp(&self, _pic: Ref<ITfContext>, _wparam: WPARAM, _lparam: LPARAM) -> Result<BOOL> {
        Ok(BOOL::from(false))
    }

    fn OnKeyDown(&self, pic: Ref<ITfContext>, wparam: WPARAM, lparam: LPARAM) -> Result<BOOL> {
        guarded("OnKeyDown", || {
            let decision = self.decision(wparam, lparam);
            if !decision.is_eaten() {
                return Ok(BOOL::from(false));
            }
            let context = pic.ok()?.clone();
            let composition = Rc::clone(&self.composition);
            let Some((client_id, atom)) = self.with_state(|s| (s.client_id, s.input_atom)) else {
                return Ok(BOOL::from(false));
            };

            let result = match decision {
                Decision::Append(c) => {
                    self.with_state(|s| s.preedit.push(c));
                    self.show(context, client_id, atom)
                }
                Decision::Backspace => {
                    self.with_state(|s| s.preedit.backspace());
                    let empty = self.with_state(|s| s.preedit.is_empty()).unwrap_or(true);
                    if empty {
                        // 最後の1文字を消したら、入力中の状態をやめる
                        finish_composition(context, client_id, composition, None)
                    } else {
                        self.show(context, client_id, atom)
                    }
                }
                Decision::Commit => {
                    let text = self
                        .with_state(|s| s.preedit.commit_text())
                        .unwrap_or_default();
                    let result = finish_composition(context, client_id, composition, Some(text));
                    self.with_state(|s| s.preedit.clear());
                    result
                }
                Decision::Cancel => {
                    let result = finish_composition(context, client_id, composition, None);
                    self.with_state(|s| s.preedit.clear());
                    result
                }
                Decision::Pass => Ok(()),
            };
            if let Err(e) = result {
                // 失敗したときは、入力中の状態を捨てて、次のキーからやり直せるようにする
                log!("OnKeyDown failed ({decision:?}): {e}");
                self.reset();
            }
            Ok(BOOL::from(true))
        })
    }

    fn OnKeyUp(&self, _pic: Ref<ITfContext>, _wparam: WPARAM, _lparam: LPARAM) -> Result<BOOL> {
        Ok(BOOL::from(false))
    }

    fn OnPreservedKey(&self, _pic: Ref<ITfContext>, _rguid: *const GUID) -> Result<BOOL> {
        Ok(BOOL::from(false))
    }
}

impl TextService_Impl {
    /// 入力中の文字列を、画面に出す。
    fn show(&self, context: ITfContext, client_id: u32, atom: u32) -> Result<()> {
        let sink: ITfCompositionSink = self.to_interface();
        let text = self.with_state(|s| s.preedit.text()).unwrap_or_default();
        show_preedit(
            context,
            client_id,
            sink,
            Rc::clone(&self.composition),
            text,
            atom,
        )
    }
}

impl ITfCompositionSink_Impl for TextService_Impl {
    /// アプリの側が、コンポジションを終わらせたとき(クリックで別の場所に移ったときなど)。
    /// 文字は、そのまま画面に残るので、こちらの状態だけを空にする。
    fn OnCompositionTerminated(
        &self,
        _ecwrite: u32,
        _pcomposition: Ref<ITfComposition>,
    ) -> Result<()> {
        guarded("OnCompositionTerminated", || {
            self.reset();
            Ok(())
        })
    }
}

impl ITfDisplayAttributeProvider_Impl for TextService_Impl {
    fn EnumDisplayAttributeInfo(&self) -> Result<IEnumTfDisplayAttributeInfo> {
        Ok(display_attribute::new_enum())
    }

    fn GetDisplayAttributeInfo(&self, guid: *const GUID) -> Result<ITfDisplayAttributeInfo> {
        display_attribute::find(guid)
    }
}
