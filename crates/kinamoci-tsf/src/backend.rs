//! キーの処理の担当(バックエンド)。サーバーにつないでいる間は、サーバーに任せる。つなげないときは、DLL の中の簡単な動きに切り替える。
//!
//! - **Remote**: IME 用パイプでサーバーにつなぎ、キーを送って、結果(確定した文字・入力中の文字)を受け取る。変換はサーバーがする
//! - **Local**: `kinamoci_core::Session` を、変換器なし(`None`)で使う。ローマ字をひらがなにして、Space と Enter で、ひらがなのまま確定する
//!
//! 逃げ道(`docs/dev/ime.md`、`docs/plans/ime-3b-plan.md`):
//! - 読みを打っている途中に、文字や編集のキーが時間切れになったら、**確定せずに**、打ったキーを Local に打ち直して、そのまま打ち続ける(打ちかけのローマ字を確定しないため)
//! - それ以外の時間切れ(変換中など)・切断・読めない応答のとき、**画面に出ているとおりに確定**して(変換中なら、選んでいる候補のまま)、Local に切り替える
//! - サーバーが**エラーを返した**とき(`ClientError::Server`。サーバーは、要求の中で panic しても、その要求にだけエラーを返して、接続を続ける)は、
//!   接続を捨てない。その要求だけあきらめる: 画面に出ている文字を確定し、`Reset` でサーバーの入力の状態を空にそろえて、キーをもう一度だけ送る
//!   (「知らない Session」なら、同じ接続で `CreateSession` からやり直す)。エラーが [`MAX_SERVER_ERRORS`] 回続いたら、上と同じに Local に切り替える
//! - つなぎ直しは、入力中でないときだけ。失敗が続くと、間を 5 秒 → 30 秒 → 60 秒と空け、そのあとは、`activate` まで Local のまま
//! - パイプがなくてつなげないときは、`Connector::start_server` でサーバーを起動する(待たない。Local で続けて、1 秒後につなぎ直す)。
//!   起動は、1 回の `Activate` で 3 回まで、30 秒以上の間隔で。起動してよいかの条件は、`launcher.rs`
//!
//! Windows に依存しないので、偽の通信路で、どの OS でもテストできる。

use std::io::{self, Read, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

use kinamoci_core::app_modes;
use kinamoci_core::romaji::RomajiTable;
use kinamoci_core::session::{
    Key, KeyEvent, Mode, Modifiers, Notice, Output, Preedit, PreeditState, Session,
};
use kinamoci_ipc::client::ClientError;
use kinamoci_ipc::ime::{self, ImeClient};
use kinamoci_ipc::protocol::{ErrorBody, ErrorCode, PROTOCOL_VERSION};

/// サーバーへの要求 1 回の、待つ時間の上限。打鍵が、これ以上は止まらない。
pub const REQUEST_TIMEOUT: Duration = Duration::from_millis(200);

/// つなぎ直しに失敗したあと、次に試すまでの間(1 回目の失敗のあと、2 回目のあと、3 回目のあと)。4 回目の失敗で、あきらめる。
/// パイプがない(サーバーがまだ動いていない)ときは、あきらめず、同じ間のあと 60 秒ごとに試し続ける。
pub const RETRY_DELAYS: [Duration; 3] = [
    Duration::from_secs(5),
    Duration::from_secs(30),
    Duration::from_secs(60),
];

/// 時間切れのあと、次のキーですぐ試し直す回数の上限。サーバーが、起動の直後で遅いだけなら、数回で追いつく。
/// これを超えても答えないときは、ふつうの間(`RETRY_DELAYS`)をあける。
pub const QUICK_RETRIES: u32 = 3;

/// サーバーが返したエラーが、これだけ続いたら、接続を捨てて Local に切り替える(同じ失敗を、何度も繰り返さないため)。
/// あきらめた要求のあと、ふつうに答えた要求があれば、数え直す。
pub const MAX_SERVER_ERRORS: u32 = 3;

/// サーバーへのつなぎ方。本物は、名前付きパイプ。テストでは、偽の通信路。
pub trait Connector {
    type Stream: Read + Write;

    /// つなぐ。サーバーが動いていなければ、`Err`。
    fn connect(&mut self) -> io::Result<ImeClient<Self::Stream>>;

    /// いまの時刻(つなぎ直しの間の判断に使う)。
    fn now(&self) -> Instant;

    /// サーバーを起動する(待たない)。起動を始めたら `true`。条件を満たさないとき・失敗したときは `false`。
    /// 既定では、何もしない(テスト用の通信路は、起動しない)。
    fn start_server(&mut self) -> bool {
        false
    }

    /// ログに書く(何もしなくてよい)。
    fn log(&self, _message: &str) {}
}

/// 1 回の `Activate` の間に、サーバーを起動する回数の上限。
pub const MAX_LAUNCHES: u32 = 3;

/// 起動の、最小の間隔。サーバーが起動できずに落ちるとき、起動を繰り返さない。
pub const MIN_LAUNCH_INTERVAL: Duration = Duration::from_secs(30);

/// 起動したあと、つなぎ直すまでの間。サーバーは、パイプを開くのが速い(辞書は、別のスレッドで読む)。
pub const AFTER_LAUNCH_DELAY: Duration = Duration::from_secs(1);

/// つなげなかった理由。
struct ConnectFailure {
    message: String,
    /// パイプがない(サーバーが動いていない)
    not_found: bool,
    /// 時間切れ
    timed_out: bool,
}

struct Remote<S: Read + Write> {
    client: ImeClient<S>,
    session: u64,
}

/// キーの処理の担当。アプリのスレッドごとに 1 つ。
pub struct Backend<C: Connector> {
    connector: C,
    remote: Option<Remote<C::Stream>>,
    local: Session,
    table: Arc<RomajiTable>,
    app: Option<String>,
    /// 画面に出ている、入力中の文字列(Remote でも Local でも、いまの画面と同じに保つ)
    shown: Option<Preedit>,
    /// 逃げ道に落ちたとき、まだ確定していない文字(次のキー、または `commit` で確定する)
    pending: Option<String>,
    /// いまの入力で打ったキー(メモリの中だけ。ログに出さない)。Local で同じ読みを作り直せないキーが混ざったら `None`
    typed: Option<Vec<KeyEvent>>,
    /// 時間切れのあと、Local に打ち直したが、画面はまだサーバーの表示のまま
    restored: bool,
    failures: u32,
    /// 続けて、時間切れになった回数(サーバーが答えたら、0 に戻す)
    timeouts: u32,
    /// パイプがなかった回数(次に試すまでの間を決める。あきらめる回数には数えない)
    absences: u32,
    retry_at: Option<Instant>,
    gave_up: bool,
    /// サーバーを起動した回数と、最後に起動した時刻
    launches: u32,
    last_launch: Option<Instant>,
    /// いまの入力モード(`local` にも、同じ値を入れておく。入力中でないとき、サーバーに聞かずに答えるため)
    mode: Mode,
    /// 利用者が、この `Activate` の間に、モードを切り替えたか(つなぎ直したとき、サーバーを、利用者のモードに合わせるため)
    user_toggled: bool,
    /// この `Activate` の間に、サーバーから最初のモードを聞いたか。聞くまでの `mode` は、組み込みの一覧によるもの
    mode_synced: bool,
    /// 音声入力を始める Ctrl+Alt つきのキーの番号(最後にサーバーから聞いたもの)。DLL が予約する
    voice_vk: Option<u8>,
    /// 候補ウィンドウに出す内容(サーバーで変換中のときだけ)
    candidates: Option<ime::Candidates>,
    /// 利用者に出す知らせ(`take_message` で 1 度だけ受け取る)
    message: Option<&'static str>,
    /// 学習しない場所(パスワード欄など)か。キーごとに、サーバーへ送る
    no_learning: bool,
    /// モードを切り替えたときの知らせの見た目。最後の切り替えで、サーバーが付けたもの(オフなら `None`)。
    /// サーバーにつなげない間は、この値のまま(一度も聞いていなければ、オン・既定の見た目)
    popup_look: Option<ime::WindowLook>,
    /// いまのキーでモードが切り替わり、まだ知らせを出していない
    popup_due: bool,
    /// 打ち間違いを直した確定のあと、次のキーを待っている(確定した時刻)。次のキーが Backspace なら、1 回だけサーバーに知らせる
    watch_backspace: Option<Instant>,
    /// 続けて、サーバーがエラーを返した回数(ふつうに答えたら、0 に戻す)
    server_errors: u32,
    /// `TestKey` にサーバーがエラーを返し、サーバーの入力の状態が、画面と合っていないかもしれない(エラーの種類)。
    /// 次の `send_key`・`commit`・`reset` で、そろえる
    resync: Option<ErrorCode>,
    /// 最後の答えに付いていた、送る前の誤変換の知らせを聞くまでの時間(ミリ秒)。`take_review_delay` で受け取る
    review_after: Option<u32>,
    /// タイマーを掛けて、`Review` を送ってよい(そのあとキーが来ていない)
    review_armed: bool,
    /// 最後の答えに付いていた、少し遅れて出る補正を聞くまでの時間(ミリ秒)。`take_correct_delay` で受け取る
    correct_after: Option<u32>,
    /// `Correct` を送ってよい(そのあとキーが来ていない)
    correct_armed: bool,
    /// 音声入力の様子(最後の答えに付いていたもの)
    voice: Option<ime::Voice>,
}

/// `Correct` を送った結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Corrected {
    /// まだできていない。この時間(ミリ秒)のあとに、もう一度聞く
    Retry(u32),
    /// 補正で変わったあとの、画面に出す内容
    Shown(Output),
    /// 補正はない
    Nothing,
}

/// `Review` の答えのうち、いまの画面に使えるもの。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewMarks {
    /// 印を付けたときの、入力中の文字列(いまの画面と同じ)
    pub text: String,
    /// 変換中か(印の下の線を、変換後の線に合わせる)
    pub converting: bool,
    /// 印を付ける所(文字の数。Unicode のコードポイント単位)
    pub marks: Vec<ime::ReviewMark>,
}

/// 確定のあとの Backspace を、サーバーに知らせる、確定からの時間の限り(場所を変えたあとの Backspace を、拾わない)。
const WATCH_BACKSPACE_FOR: Duration = Duration::from_secs(10);

impl<C: Connector> Backend<C> {
    /// `app` は、アプリの名前(`exe:code` のような「種類:値」)。
    pub fn new(connector: C, table: Arc<RomajiTable>, app: Option<String>) -> Backend<C> {
        let mut backend = Backend {
            connector,
            remote: None,
            local: Session::new(Arc::clone(&table)),
            table,
            app,
            shown: None,
            pending: None,
            typed: None,
            restored: false,
            failures: 0,
            timeouts: 0,
            absences: 0,
            retry_at: None,
            gave_up: false,
            launches: 0,
            last_launch: None,
            mode: Mode::default(),
            user_toggled: false,
            mode_synced: false,
            voice_vk: None,
            candidates: None,
            message: None,
            no_learning: false,
            popup_look: Some(ime::WindowLook::default()),
            popup_due: false,
            watch_backspace: None,
            server_errors: 0,
            resync: None,
            review_after: None,
            review_armed: false,
            correct_after: None,
            correct_armed: false,
            voice: None,
        };
        backend.mode = backend.builtin_initial_mode();
        backend.local = backend.fresh_local();
        backend
    }

    /// 組み込みの一覧による、このアプリの最初のモード(サーバーに聞けないときと、聞くまで)。
    /// 利用者の一覧(設定ファイル)は、サーバーだけが読む。
    fn builtin_initial_mode(&self) -> Mode {
        self.app.as_deref().map_or(Mode::default(), |app| {
            app_modes::initial_mode_for(app, &app_modes::builtin_rules(), Mode::default())
        })
    }

    /// 何もない状態の `Session`(いまの入力モードつき)。
    fn fresh_local(&self) -> Session {
        let mut session = Session::new(Arc::clone(&self.table));
        session.set_mode(self.mode);
        session
    }

    /// 使い始め(`Activate`)。つなぎ直しの記録を、すべて消す。つなぐのは、最初の入力のとき。
    pub fn activate(&mut self) {
        self.drop_remote();
        self.mode = self.builtin_initial_mode();
        self.user_toggled = false;
        self.mode_synced = false;
        self.candidates = None;
        self.voice = None;
        self.local = self.fresh_local();
        self.shown = None;
        self.pending = None;
        self.typed = None;
        self.restored = false;
        self.watch_backspace = None;
        self.failures = 0;
        self.timeouts = 0;
        self.absences = 0;
        self.retry_at = None;
        self.gave_up = false;
        self.launches = 0;
        self.last_launch = None;
    }

    /// 利用者に出す知らせ(「登録しました」など)。受け取ると、なくなる。
    pub fn take_message(&mut self) -> Option<&'static str> {
        self.message.take()
    }

    /// 候補ウィンドウに出す内容。`None` なら、窓を閉じる。
    pub fn candidates(&self) -> Option<&ime::Candidates> {
        self.candidates.as_ref()
    }

    /// 直前の [`send_key`](Self::send_key) でモードが切り替わり、知らせを出すなら、新しいモードと見た目。1 回だけ返す。
    pub fn take_mode_popup(&mut self) -> Option<(Mode, ime::WindowLook)> {
        if !std::mem::take(&mut self.popup_due) {
            return None;
        }
        self.popup_look.clone().map(|look| (self.mode, look))
    }

    /// サーバーの答えを、画面に反映する内容にする。候補の一覧は、ここで覚える。
    fn apply_remote(&mut self, mut out: ime::Output) -> Output {
        // サーバーが答えた
        self.timeouts = 0;
        let candidates = out.candidates.take();
        let voice = out.voice.take();
        self.message = match out.notice {
            Some(ime::Notice::Registered) => Some("登録しました"),
            Some(ime::Notice::CannotRegister) => Some("登録できませんでした"),
            Some(ime::Notice::CannotRegisterReading) => Some("登録できません(読みはひらがなだけ)"),
            Some(ime::Notice::EngineNotReady | ime::Notice::Unknown) | None => None,
        };
        let out = self.apply(from_ipc_output(out));
        self.candidates = candidates;
        self.voice = voice;
        out
    }

    /// 入力中か(画面に、下線つきの文字が出ているか、音声入力をしているか)。
    pub fn is_composing(&self) -> bool {
        self.shown.is_some() || self.pending.is_some() || self.is_dictating()
    }

    /// 音声入力をしているか(文が確定していない間も含む)。
    pub fn is_dictating(&self) -> bool {
        self.voice.as_ref().is_some_and(|v| v.active)
    }

    /// 音声入力の様子(終わったあとの知らせも含む)。
    pub fn voice(&self) -> Option<&ime::Voice> {
        self.voice.as_ref()
    }

    /// サーバーにつながっているか。
    pub fn is_remote(&self) -> bool {
        self.remote.is_some()
    }

    /// いまの入力モード(タスクバーの表示に使う)。
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// あとから届いた、サーバーの最初のモード([`ask_initial_mode`])を使う。
    ///
    /// それより先に、利用者が切り替えた・打ち始めた・キーでサーバーにつないだときは、何もしない(そちらが新しい)。
    pub fn adopt_initial_mode(&mut self, mode: Mode) {
        if self.mode_synced || self.user_toggled || self.is_composing() {
            return;
        }
        self.mode = mode;
        self.local.set_mode(mode);
        self.mode_synced = true;
    }

    /// 音声入力を始める Ctrl+Alt つきのキーの番号。なければ `None`。
    pub fn voice_vk(&self) -> Option<u8> {
        self.voice_vk
    }

    pub fn set_voice_vk(&mut self, vk: Option<u8>) {
        self.voice_vk = vk;
    }

    /// このキーを、IME が受け取るか。状態は変えない(つなぎ直しは、することがある)。
    ///
    /// 入力中でなく、入力を始めるキーでもないときは、サーバーに聞かない(打鍵のたびの通信を、避ける)。
    pub fn test_key(&mut self, event: &KeyEvent) -> bool {
        if self.watch_backspace.is_some() && !self.is_composing() && self.tell_backspace(event) {
            // Backspace は、アプリに渡す(IME は、受け取らない)
            return false;
        }
        if self.pending.is_some() {
            // 逃げ道に落ちたあとの、確定していない文字を、次のキーで確定する
            return true;
        }
        if !self.is_composing() {
            // 直接入力で始めるアプリでも、最初だけは、サーバーに聞く(利用者の一覧で、ひらがなにしていることがある。
            // 聞かないと、直接入力は通信しないので、いつまでも分からない)
            if !self.mode_synced && self.mode == Mode::Direct {
                self.ensure_connected();
            }
            // 入力中でなければ、`local` は、何もない状態。サーバーも同じ決まりなので、ここで答えられる。
            // 割り当てを変えられるキー(変換・無変換・Ctrl+Space)と、音声入力を呼び出すことがあるキーだけは、設定がサーバーにあるので、いつも聞く
            let ask = event.is_assignable() || may_call_voice(event);
            if !ask && !self.local.test_key(event) {
                return false;
            }
            self.ensure_connected();
            // つないだら、サーバーの最初のモードに変わっていることがある(直接入力なら、聞かずに「受け取らない」)
            if !ask && !self.local.test_key(event) {
                return false;
            }
        }
        let Some(remote) = self.remote.as_mut() else {
            // 音声入力は、サーバーがないと使えない(アプリに渡す)
            let voice_only = matches!(event.key, Key::Henkan | Key::Muhenkan);
            return !(voice_only && may_call_voice(event)) && self.local.test_key(event);
        };
        if self.resync.is_some() {
            // 次の `send_key` で、画面の文字を確定して、そろえる
            return self.is_composing() || self.local.test_key(event);
        }
        let result =
            remote
                .client
                .test_key(remote.session, to_ipc_key(event.key), to_ipc_mods(event));
        match result {
            Ok(eaten) => {
                self.server_errors = 0;
                eaten
            }
            Err(ClientError::Server(body)) if self.keep_after_server_error(&body) => {
                // この問い合わせだけ、あきらめる。サーバーは、入力の状態を空に戻したかもしれないので、次のキーでそろえる
                self.resync = Some(body.code);
                self.is_composing() || self.local.test_key(event)
            }
            Err(e) => {
                self.fail_over(&e, is_retypable(event));
                // 入力中だったなら、次のキー(`send_key`)で、画面のとおりに確定する
                self.pending.is_some() || self.local.test_key(event)
            }
        }
    }

    /// 打ち間違いを直した確定の直後なら、次のキーを見る。修飾キーなしの Backspace なら、サーバーに 1 回だけ知らせて、
    /// `true`(知らせた)を返す。どのキーでも、見張りはここで終わる(複数回呼ばれても、知らせるのは 1 回)。
    fn tell_backspace(&mut self, event: &KeyEvent) -> bool {
        let Some(committed_at) = self.watch_backspace.take() else {
            return false;
        };
        let m = event.modifiers;
        let plain = event.key == Key::Backspace && !(m.ctrl || m.alt || m.shift);
        if !plain
            || self.connector.now().saturating_duration_since(committed_at) > WATCH_BACKSPACE_FOR
        {
            return false;
        }
        let Some(remote) = self.remote.as_mut() else {
            return false;
        };
        // 答え(受け取らない)は使わない。記録するのは、サーバー
        match remote.client.send_key_in(
            remote.session,
            to_ipc_key(event.key),
            to_ipc_mods(event),
            self.no_learning,
        ) {
            Ok(_) => {}
            // 知らせるだけなので、サーバーのエラーは、ログに書いて終わり(入力中ではないので、そろえるものもない)
            Err(ClientError::Server(body)) => self.log_server_error(&body),
            Err(e) => self.fail_over(&e, false),
        }
        true
    }

    /// 次のキーから、学習しない場所(パスワード欄など)にいるかを決める。
    /// 学習しない間に確定したものは、サーバーが覚えない(覚えた並びは、使う)。
    pub fn set_no_learning(&mut self, no_learning: bool) {
        self.no_learning = no_learning;
    }

    /// キーを処理して、画面に反映する内容を返す。
    pub fn send_key(&mut self, event: &KeyEvent) -> Output {
        self.forget_review();
        self.popup_due = false;
        let before = self.mode;
        let out = self.send_key_inner(event);
        let switched =
            event.key == Key::ToggleMode || (event.is_assignable() && self.mode != before);
        if switched && out.consumed {
            self.user_toggled = true;
            self.popup_due = true;
        }
        out
    }

    /// 決まったモードにするキー(ひらがな・英数など)。いまのモードが `target` なら、何もせずに `None`
    /// (キーは受け取る。入力中の文字も、そのまま)。違えば、切り替えのキー([`Key::ToggleMode`])と同じに処理する。
    ///
    /// つなぐ前のモードは、組み込みの一覧によるもので、つないだとたんに、サーバーのモードに変わることがある。
    /// 比べる前に、つないでおく(逆のモードに切り替えないため)。
    pub fn send_mode_key(&mut self, target: Mode) -> Option<Output> {
        if !self.is_composing() {
            self.ensure_connected();
        }
        if self.mode == target {
            self.popup_due = false;
            return None;
        }
        Some(self.send_key(&KeyEvent::new(Key::ToggleMode)))
    }

    fn send_key_inner(&mut self, event: &KeyEvent) -> Output {
        if let Some(text) = self.pending.take() {
            return self.flush_pending(text, event);
        }
        if !self.is_composing() {
            self.ensure_connected();
        }
        let Some(remote) = self.remote.as_mut() else {
            let out = self.local.send_key(event, None);
            return self.apply(out);
        };
        if let Some(code) = self.resync.take() {
            return self.resend_after_error(event, code);
        }
        let result = remote.client.send_key_in(
            remote.session,
            to_ipc_key(event.key),
            to_ipc_mods(event),
            self.no_learning,
        );
        match result {
            Ok(out) => {
                self.server_errors = 0;
                // 音声入力だけをしていて、文字がまだないときは、新しい入力の始まりとして覚える
                let composing = self.shown.is_some();
                self.take_key_output(event, out, composing)
            }
            Err(ClientError::Server(body)) if self.keep_after_server_error(&body) => {
                self.watch_backspace = None;
                self.resend_after_error(event, body.code)
            }
            Err(e) => {
                self.watch_backspace = None;
                self.fail_over(&e, is_retypable(event));
                match self.pending.take() {
                    Some(text) => self.flush_pending(text, event),
                    None => {
                        let out = self.local.send_key(event, None);
                        self.apply(out)
                    }
                }
            }
        }
    }

    /// 入力中の文字を、いま画面に出ているとおりに確定する(フォーカスが移るときなど)。
    pub fn commit(&mut self) -> Output {
        self.forget_review();
        self.watch_backspace = None;
        if let Some(text) = self.pending.take() {
            self.shown = None;
            self.candidates = None;
            return committed(text);
        }
        if self.restored
            && let Some(shown) = self.shown.take()
        {
            // 打ち直したあと、キーが来ていない。確定するのは、画面に出ているとおり
            self.restored = false;
            self.local = self.fresh_local();
            return committed(shown.text);
        }
        let Some(remote) = self.remote.as_mut() else {
            let out = self.local.commit();
            return self.apply(out);
        };
        if let Some(code) = self.resync.take() {
            return self.commit_after_error(code);
        }
        match remote.client.commit(remote.session) {
            Ok(out) => {
                self.server_errors = 0;
                self.apply_remote(out)
            }
            Err(ClientError::Server(body)) if self.keep_after_server_error(&body) => {
                self.commit_after_error(body.code)
            }
            Err(e) => {
                self.fail_over(&e, false);
                self.pending
                    .take()
                    .map(committed)
                    .unwrap_or_else(|| self.apply(Output::default()))
            }
        }
    }

    /// 入力中の状態を、確定せずに捨てる(アプリが、入力中の文字を、すでに終わらせたとき)。
    pub fn reset(&mut self) {
        self.forget_review();
        self.watch_backspace = None;
        self.shown = None;
        self.voice = None;
        self.candidates = None;
        self.pending = None;
        self.typed = None;
        self.restored = false;
        self.local.reset();
        if self.remote.is_none() {
            self.resync = None;
            return;
        }
        // `TestKey` のエラーのあとなら、ここでそろう(「知らない Session」なら、作り直す)
        let code = self.resync.take().unwrap_or(ErrorCode::Internal);
        match self.realign(code) {
            Ok(()) => {}
            // 取り消しのエラーは、無視する(接続は使える。次の入力は、サーバーが空の状態から始める)
            Err(ClientError::Server(body)) => self.log_server_error(&body),
            Err(e) => {
                self.fail_over(&e, false);
                self.pending = None;
            }
        }
    }

    /// 送る前の誤変換の知らせを聞くまでの時間(ミリ秒)。最後のキーの答えに付いていたときだけ(古いサーバー、設定がオフなら
    /// `None`)。受け取ると、`review` で聞けるようになる(次のキーまで)。
    pub fn take_review_delay(&mut self) -> Option<u32> {
        let delay = self.review_after.take();
        self.review_armed = delay.is_some();
        delay
    }

    /// サーバーに、入力中の文字列の、間違っていそうな文節を聞く。`take_review_delay` のあと、キーが来ていないときだけ聞き、
    /// 答えが、いまの画面の文字列についてのものなら返す(1 回だけ)。サーバーのエラーは、印を出さないだけ。
    /// 時間切れなどで接続が使えなくなったら、キーのときと同じく、逃げ道に移る(画面の文字は、そのまま)。
    pub fn review(&mut self) -> Option<ReviewMarks> {
        if !std::mem::take(&mut self.review_armed) {
            return None;
        }
        if self.pending.is_some() || self.restored || self.resync.is_some() {
            return None;
        }
        let shown = self.shown.clone()?;
        let remote = self.remote.as_mut()?;
        match remote.client.review(remote.session) {
            Ok(result) => {
                self.timeouts = 0;
                (result.text == shown.text).then(|| ReviewMarks {
                    text: shown.text,
                    converting: shown.state == PreeditState::Converting,
                    marks: result.marks,
                })
            }
            Err(ClientError::Server(body)) => {
                self.log_server_error(&body);
                None
            }
            Err(e) => {
                self.fail_over(&e, true);
                None
            }
        }
    }

    /// 少し遅れて出る補正を聞くまでの時間(ミリ秒)。最後のキーの答えに付いていたときだけ。受け取ると、`correct` で
    /// 聞けるようになる(次のキーまで)。
    pub fn take_correct_delay(&mut self) -> Option<u32> {
        let delay = self.correct_after.take();
        self.correct_armed = delay.is_some();
        delay
    }

    /// サーバーに、少し遅れて出る補正を聞く。`take_correct_delay` のあと、キーが来ていないときだけ。サーバーは待たずに答える。
    /// 失敗しても、補正が出ないだけ。接続が使えなくなったら、キーのときと同じく、逃げ道に移る(画面の文字は、そのまま)。
    pub fn correct(&mut self) -> Corrected {
        if !std::mem::take(&mut self.correct_armed)
            || self.pending.is_some()
            || self.restored
            || self.resync.is_some()
            || self.shown.is_none()
        {
            return Corrected::Nothing;
        }
        let Some(remote) = self.remote.as_mut() else {
            return Corrected::Nothing;
        };
        match remote.client.correct(remote.session) {
            Ok(result) => {
                self.timeouts = 0;
                if let Some(out) = result.output.filter(|o| o.preedit.is_some()) {
                    let out = self.apply_remote(out);
                    // 変換中なら、打ち直せる読みの入力ではない。ライブ変換の途中なら、打ったキーの控えを残す
                    if out
                        .preedit
                        .as_ref()
                        .is_some_and(|p| p.state == PreeditState::Converting)
                    {
                        self.typed = None;
                    }
                    return Corrected::Shown(out);
                }
                match result.retry_after_ms {
                    Some(delay) => {
                        self.correct_armed = true;
                        Corrected::Retry(delay)
                    }
                    None => Corrected::Nothing,
                }
            }
            Err(ClientError::Server(body)) => {
                self.log_server_error(&body);
                Corrected::Nothing
            }
            Err(e) => {
                self.fail_over(&e, true);
                Corrected::Nothing
            }
        }
    }

    /// 「もしかして」を選ぶ(出ている間の、Tab の 1 回目)。サーバーが、その所を変換中にして、選んだ候補を出した答えを返す。
    /// 選べなければ(つながっていない、打ち直したあと、サーバーのエラー、時間切れ)`None`。呼んだ側は、ふつうのキーとして送る。
    /// 時間切れなどで接続が使えなくなったら、キーのときと同じく、逃げ道に移る(画面の文字は、そのまま)。
    pub fn accept_suggestion(&mut self, suggestion: &ime::ReviewSuggestion) -> Option<Output> {
        self.forget_review();
        self.popup_due = false;
        if self.pending.is_some() || self.restored || self.resync.is_some() || self.shown.is_none()
        {
            return None;
        }
        let remote = self.remote.as_mut()?;
        match remote
            .client
            .accept_suggestion(remote.session, suggestion.start, &suggestion.text)
        {
            Ok(out) => {
                self.server_errors = 0;
                self.watch_backspace = None;
                let out = self.apply_remote(out);
                // 変換中になった(打ち直せる読みの入力ではない)
                self.typed = None;
                Some(out)
            }
            Err(ClientError::Server(body)) => {
                self.log_server_error(&body);
                None
            }
            Err(e) => {
                self.fail_over(&e, true);
                None
            }
        }
    }

    /// 設定で、音声入力がオンか(メニューに項目を出すか)。つながらなければ `false`。
    pub fn voice_enabled(&mut self) -> bool {
        self.ask_voice(ime::VoiceAction::Query, false)
            .is_some_and(|r| r.enabled)
    }

    /// 音声入力を始める。続いていれば、話し終わりにする(メニューから)。
    pub fn toggle_voice(&mut self, no_learning: bool) -> Option<Output> {
        self.forget_review();
        let out = self
            .ask_voice(ime::VoiceAction::Toggle, no_learning)?
            .output?;
        self.typed = None;
        Some(self.apply_remote(out))
    }

    /// 音声入力の、ここまでの文と様子を聞く。前と変わっていなければ `None`。
    /// 接続が使えなくなったら、キーのときと同じく、逃げ道に移る(画面の文字は、次のキーで確定する)。
    pub fn poll_voice(&mut self) -> Option<Output> {
        if !self.is_dictating() {
            return None;
        }
        let before = (self.shown.clone(), self.voice.clone());
        let Some(out) = self
            .ask_voice(ime::VoiceAction::Poll, false)
            .and_then(|r| r.output)
        else {
            self.voice = None;
            return None;
        };
        let out = self.apply_remote(out);
        let changed = out.committed.is_some() || before != (self.shown.clone(), self.voice.clone());
        changed.then_some(out)
    }

    fn ask_voice(
        &mut self,
        action: ime::VoiceAction,
        no_learning: bool,
    ) -> Option<ime::VoiceResult> {
        if self.pending.is_some() || self.restored || self.resync.is_some() {
            return None;
        }
        if !self.is_composing() {
            self.ensure_connected();
        }
        let remote = self.remote.as_mut()?;
        match remote.client.voice(remote.session, action, no_learning) {
            Ok(result) => {
                self.timeouts = 0;
                Some(result)
            }
            // 古いサーバー(知らない method)でも、接続は使える
            Err(ClientError::Server(body)) => {
                self.log_server_error(&body);
                None
            }
            Err(e) => {
                self.fail_over(&e, true);
                None
            }
        }
    }

    // ---- 内部 ----------------------------------------------------------------

    fn forget_review(&mut self) {
        self.review_after = None;
        self.review_armed = false;
        self.correct_after = None;
        self.correct_armed = false;
    }

    fn apply(&mut self, out: Output) -> Output {
        self.shown = out.preedit.clone();
        self.candidates = None;
        self.voice = None;
        self.restored = false;
        if self.shown.is_none() {
            self.typed = None;
        }
        if let Some(mode) = out.mode {
            self.mode = mode;
            self.local.set_mode(mode);
        }
        out
    }

    fn drop_remote(&mut self) {
        // 接続を閉じれば、サーバーは、その接続の Session を片付ける(音声入力も止める)
        self.remote = None;
        self.voice = None;
        self.server_errors = 0;
        self.resync = None;
    }

    /// サーバーが受け取ったキーの答えを、画面に反映する。`composing` は、キーの前に入力中だったか。
    fn take_key_output(&mut self, event: &KeyEvent, out: ime::Output, composing: bool) -> Output {
        let switched = match event.key {
            Key::ToggleMode => out.consumed,
            _ => event.is_assignable() && from_ipc_mode(out.mode).is_some_and(|m| m != self.mode),
        };
        if switched {
            // 設定がオフなら、付いてこない
            self.popup_look = out.mode_popup.clone();
        }
        let restarted = out.committed.is_some();
        let watch = out.watch_backspace && restarted && out.preedit.is_none();
        let review = out.review_after_ms.filter(|_| out.preedit.is_some());
        let correct = out.correct_after_ms.filter(|_| out.preedit.is_some());
        let out = self.apply_remote(out);
        self.review_after = review;
        self.correct_after = correct;
        self.record(event, composing, restarted);
        self.watch_backspace = watch.then(|| self.connector.now());
        out
    }

    /// サーバーがエラーを返した。接続を続けるなら `true`(ログに書く)。続けて [`MAX_SERVER_ERRORS`] 回目なら `false`
    /// (呼んだ側が、ほかの失敗と同じに、`fail_over` する)。
    fn keep_after_server_error(&mut self, body: &ErrorBody) -> bool {
        self.server_errors += 1;
        if self.server_errors >= MAX_SERVER_ERRORS {
            return false;
        }
        self.log_server_error(body);
        true
    }

    /// ログには、エラーの種類だけを書く(サーバーの文には、要求の中身が混ざることがあるので、書かない)。
    fn log_server_error(&self, body: &ErrorBody) {
        self.connector.log(&format!(
            "error reply from the server; keeping the connection (code: {:?})",
            body.code
        ));
    }

    /// サーバーの入力の状態を、空にそろえる。「知らない Session」なら、同じ接続の上で、Session を作り直す。
    fn realign(&mut self, code: ErrorCode) -> Result<(), ClientError> {
        if code == ErrorCode::UnknownSession {
            return self.renew_session();
        }
        let remote = self.remote.as_mut().expect("つながっているときだけ呼ぶ");
        remote.client.reset(remote.session)
    }

    /// 同じ接続の上で、Session を作り直す。サーバーのモードが、いまのモードと違えば、合わせさせる。
    fn renew_session(&mut self) -> Result<(), ClientError> {
        let remote = self.remote.as_mut().expect("つながっているときだけ呼ぶ");
        let info = remote.client.create_session_info()?;
        self.voice_vk = info.voice_ctrl_alt_vk;
        let server_mode = match info.mode {
            Some(ime::Mode::Direct) => Some(Mode::Direct),
            Some(ime::Mode::Hiragana) => Some(Mode::Hiragana),
            Some(ime::Mode::Unknown) | None => None,
        };
        if server_mode.is_some_and(|m| m != self.mode) {
            remote.client.send_key(
                info.session,
                ime::Key::ToggleMode,
                ime::Modifiers::default(),
            )?;
        }
        remote.session = info.session;
        self.connector
            .log("created the session again on the same connection");
        Ok(())
    }

    /// サーバーがエラーを返したキーを、やり直す。画面に出ている文字を、そのまま確定し、サーバーをそろえて、
    /// キーをもう一度だけ送る。そこで失敗したら、`fail_over`。
    ///
    /// 確定した文字があるときに送り直すのは、新しい入力を始めるキー(文字と、モードの切り替え)だけ。Space・Enter・Backspace などは、
    /// 入力中の文字に向けたキーなので、空のサーバーに送ると、別の意味になる(空白が入る、文字が消える)。確定で、受け取ったことにする。
    fn resend_after_error(&mut self, event: &KeyEvent, code: ErrorCode) -> Output {
        let text = self.shown.take().map(|p| p.text);
        self.candidates = None;
        self.typed = None;
        self.restored = false;
        let resend = text.is_none() || starts_input(event);
        let result = self.realign(code).and_then(|()| {
            if !resend {
                return Ok(None);
            }
            let remote = self.remote.as_mut().expect("つながっている");
            remote
                .client
                .send_key_in(
                    remote.session,
                    to_ipc_key(event.key),
                    to_ipc_mods(event),
                    self.no_learning,
                )
                .map(Some)
        });
        match result {
            Ok(Some(mut out)) => {
                if let Some(text) = text {
                    // 確定したので、キーは受け取ったことにする。受け取られなかった文字(数字など)は、確定に足す
                    let mut all = text;
                    if let Some(more) = out.committed.take() {
                        all.push_str(&more);
                    }
                    if !out.consumed
                        && let Key::Char(c) = event.key
                    {
                        all.push(c);
                    }
                    out.committed = Some(all);
                    out.consumed = true;
                }
                self.take_key_output(event, out, false)
            }
            Ok(None) => {
                let out = text.map(committed).unwrap_or_default();
                self.apply(out)
            }
            Err(e) => {
                self.fail_over(&e, false);
                match text {
                    Some(text) => self.flush_pending(text, event),
                    None => {
                        let out = self.local.send_key(event, None);
                        self.apply(out)
                    }
                }
            }
        }
    }

    /// サーバーがエラーを返した確定を、やり直す。画面に出ている文字を確定して、サーバーをそろえる。
    fn commit_after_error(&mut self, code: ErrorCode) -> Output {
        let text = self.shown.take().map(|p| p.text);
        self.candidates = None;
        self.typed = None;
        self.restored = false;
        if let Err(e) = self.realign(code) {
            self.fail_over(&e, false);
        }
        let out = text.map(committed).unwrap_or_default();
        self.apply(out)
    }

    /// つながらなくなった。画面に出ている文字を、確定待ちにして、Local に切り替える。
    /// `retype` は、時間切れになったキーが、打ち直したあとに続けられるキーか([`is_retypable`])。
    fn fail_over(&mut self, error: &ClientError, retype: bool) {
        let reason = match error {
            // サーバーの文には、要求の中身が混ざることがあるので、種類だけ
            ClientError::Server(body) => {
                format!("error reply from the server (code: {:?})", body.code)
            }
            other => other.to_string(),
        };
        self.connector.log(&format!(
            "server connection lost; using the local mode: {reason}"
        ));
        self.drop_remote();
        self.local = self.fresh_local();
        // 打ち直すかは、窓の内容(予測を選んでいるか)を見るので、先に決める
        if retype && error.is_timeout() && self.replay() {
            self.restored = true;
        } else {
            self.pending = self.shown.take().map(|p| p.text);
        }
        self.typed = None;
        self.candidates = None;
        if error.is_timeout() && self.timeouts < QUICK_RETRIES {
            // 1 回の時間切れでは、長く止めない。次のキーで、つなぎ直す(待つ上限の 200 ms は、そのまま)。
            // つなぎ直した接続は、別の Session になる(遅れて来た返事が、混ざらない)
            self.timeouts += 1;
            self.retry_at = None;
        } else {
            self.note_failure();
        }
    }

    /// サーバーが受け取ったキーを覚える。`composing` はキーの前に入力中だったか、`restarted` は確定を伴ったか。
    fn record(&mut self, event: &KeyEvent, composing: bool, restarted: bool) {
        if self.shown.is_none() {
            return;
        }
        if !composing || restarted {
            // 新しい入力の始まり
            self.typed = matches!(event.key, Key::Char(_)).then(|| vec![*event]);
        } else if !is_retypable(event) {
            self.typed = None;
        } else if let Some(typed) = self.typed.as_mut() {
            typed.push(*event);
        }
    }

    /// 読みを打っている途中なら、打ったキーを `local` に打ち直す。できたら `true`。
    fn replay(&mut self) -> bool {
        // 変換中と、予測を選んでいるときは、画面の文字が読みと違うので、そのまま確定する
        let input = self
            .shown
            .as_ref()
            .is_some_and(|p| p.state == PreeditState::Input);
        let picked = self.candidates.as_ref().is_some_and(|c| !c.unselected);
        let Some(typed) = self.typed.as_ref().filter(|_| input && !picked) else {
            return false;
        };
        let mut composing = false;
        for event in typed {
            composing = self.local.send_key(event, None).preedit.is_some();
        }
        if !composing {
            self.local = self.fresh_local();
        }
        composing
    }

    fn note_failure(&mut self) {
        self.failures += 1;
        match RETRY_DELAYS.get(self.failures as usize - 1) {
            Some(delay) => self.retry_at = Some(self.connector.now() + *delay),
            None => {
                self.gave_up = true;
                self.retry_at = None;
                self.connector
                    .log("giving up reconnecting until the next activation");
            }
        }
    }

    /// パイプがない。ログオンの直後や、起動できないアプリ(AppContainer)では、サーバーはあとから現れるので、あきらめない。
    fn note_absent(&mut self) {
        let last = RETRY_DELAYS.len() - 1;
        let delay = RETRY_DELAYS[(self.absences as usize).min(last)];
        self.absences = self.absences.saturating_add(1);
        self.retry_at = Some(self.connector.now() + delay);
    }

    /// 確定待ちの文字を、確定する。いま来たキーが、文字なら、その文字は、新しい入力として始める
    /// (確定のあとに文字を打つ、ふつうの流れを止めないため)。文字以外のキーは、捨てる(入力中のキーの、ふつうの意味を、再現できないため)。
    fn flush_pending(&mut self, text: String, event: &KeyEvent) -> Output {
        let mut out = committed(text);
        if event.key == Key::ToggleMode {
            // 切り替えのキーは、確定のあと、モードを切り替える(サーバーがなくても、モードは、こちらで持つ)
            self.mode = match self.mode {
                Mode::Direct => Mode::Hiragana,
                Mode::Hiragana => Mode::Direct,
            };
            self.local.set_mode(self.mode);
            out.mode = Some(self.mode);
        }
        if let Key::Char(c) = event.key
            && !event.modifiers.ctrl
            && !event.modifiers.alt
        {
            let local = self.local.send_key(event, None);
            if local.consumed {
                if let Some(more) = local.committed {
                    out.committed
                        .get_or_insert_with(String::new)
                        .push_str(&more);
                }
                out.preedit = local.preedit;
            } else {
                // 入力を始めない文字(数字など)は、そのまま文字として足す
                out.committed.get_or_insert_with(String::new).push(c);
            }
        }
        self.apply(out)
    }

    /// 入力中でなければ、つなぐ(間の決まりに従う)。
    fn ensure_connected(&mut self) {
        if self.remote.is_some() || self.gave_up {
            return;
        }
        if let Some(at) = self.retry_at
            && self.connector.now() < at
        {
            return;
        }
        match self.try_connect() {
            Ok(remote) => {
                self.remote = Some(remote);
                self.mode_synced = true;
                self.server_errors = 0;
                self.failures = 0;
                self.absences = 0;
                self.retry_at = None;
            }
            Err(failure) => {
                self.connector
                    .log(&format!("cannot use the server: {}", failure.message));
                if failure.not_found && self.try_launch() {
                    // 起動を始めた。待たずに、Local で続ける。少しあとに、つなぎ直す(失敗の回数には、数えない)
                    self.retry_at = Some(self.connector.now() + AFTER_LAUNCH_DELAY);
                } else if failure.not_found {
                    self.note_absent();
                } else if failure.timed_out && self.timeouts < QUICK_RETRIES {
                    // 1 回の時間切れでは、長く止めない。次のキーで、また試す
                    self.timeouts += 1;
                    self.retry_at = None;
                } else {
                    self.note_failure();
                }
            }
        }
    }

    /// サーバーを起動する。回数と間隔の決まりの中でだけ。起動を始めたら `true`。
    fn try_launch(&mut self) -> bool {
        let now = self.connector.now();
        if self.launches >= MAX_LAUNCHES
            || self
                .last_launch
                .is_some_and(|at| now < at + MIN_LAUNCH_INTERVAL)
        {
            return false;
        }
        if !self.connector.start_server() {
            return false;
        }
        self.launches += 1;
        self.last_launch = Some(now);
        true
    }

    fn try_connect(&mut self) -> Result<Remote<C::Stream>, ConnectFailure> {
        let other = |message: String| ConnectFailure {
            message,
            not_found: false,
            timed_out: false,
        };
        let failed = |e: ClientError| ConnectFailure {
            message: e.to_string(),
            not_found: false,
            timed_out: e.is_timeout(),
        };
        let mut client = self.connector.connect().map_err(|e| ConnectFailure {
            message: e.to_string(),
            not_found: e.kind() == io::ErrorKind::NotFound,
            timed_out: e.kind() == io::ErrorKind::TimedOut,
        })?;
        let hello = client
            .hello(
                "kinamoci-tsf",
                env!("CARGO_PKG_VERSION"),
                self.app.as_deref(),
            )
            .map_err(failed)?;
        if hello.protocol != PROTOCOL_VERSION {
            return Err(other(format!(
                "protocol mismatch (server {}, dll {PROTOCOL_VERSION})",
                hello.protocol
            )));
        }
        let info = client.create_session_info().map_err(failed)?;
        let session = info.session;
        self.voice_vk = info.voice_ctrl_alt_vk;
        let server_mode = match info.mode {
            Some(ime::Mode::Direct) => Some(Mode::Direct),
            Some(ime::Mode::Hiragana) => Some(Mode::Hiragana),
            Some(ime::Mode::Unknown) | None => None,
        };
        if let Some(server_mode) = server_mode {
            if self.user_toggled && server_mode != self.mode {
                // 利用者が切り替えたモードを、サーバーに合わせさせる(サーバーが、別のモードで始まったとき)
                client
                    .send_key(session, ime::Key::ToggleMode, ime::Modifiers::default())
                    .map_err(failed)?;
            } else {
                self.mode = server_mode;
                self.local.set_mode(server_mode);
            }
        }
        Ok(Remote { client, session })
    }
}

/// サーバーに聞いた、使い始めの設定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asked {
    pub mode: Mode,
    /// 音声入力を始める Ctrl+Alt つきのキーの番号
    pub voice_vk: Option<u8>,
}

/// サーバーに、このアプリの最初のモードと、予約するキーを聞くだけ(別のスレッドで使う。接続は、残さない)。
///
/// つなげなければ `None`。失敗に数えず、サーバーも起動しない(最初のキーのときに、いつもの決まりで、つなぐ)。
pub fn ask_initial_mode<C: Connector>(
    connector: C,
    table: Arc<RomajiTable>,
    app: Option<String>,
) -> Option<Asked> {
    let mut backend = Backend::new(connector, table, app);
    match backend.try_connect() {
        Ok(_remote) => Some(Asked {
            mode: backend.mode,
            voice_vk: backend.voice_vk,
        }),
        Err(failure) => {
            backend.connector.log(&format!(
                "cannot ask the server for the mode: {}",
                failure.message
            ));
            None
        }
    }
}

/// 打ち直すと、サーバーと同じ読みになるキー(文字と、読みの中の編集)。Space・Tab・Enter などは、変換や予測に関わるので、違う。
fn is_retypable(event: &KeyEvent) -> bool {
    matches!(
        event.key,
        Key::Char(_) | Key::Backspace | Key::Delete | Key::Left | Key::Right | Key::Home | Key::End
    ) && !event.modifiers.ctrl
        && !event.modifiers.alt
}

/// 何もない状態から、新しい入力を始めうるキー(文字と、モードの切り替え)。
fn starts_input(event: &KeyEvent) -> bool {
    match event.key {
        Key::Char(_) => !event.modifiers.ctrl && !event.modifiers.alt,
        Key::ToggleMode => true,
        _ => false,
    }
}

/// 音声入力を呼び出すことがあるキー(Ctrl+変換・Ctrl+無変換と、Ctrl+Shift・Ctrl+Alt つきの文字・数字・F1〜F12)。本当に呼び出すかは、設定を持つサーバーが決める。
/// Ctrl+Space も選べるが、割り当てを変えられるキーなので、もともと聞いている。
fn may_call_voice(event: &KeyEvent) -> bool {
    let m = event.modifiers;
    m.vk.is_some()
        || (matches!(event.key, Key::Henkan | Key::Muhenkan) && m.ctrl && !m.alt && !m.shift)
}

fn committed(text: String) -> Output {
    Output {
        consumed: true,
        committed: Some(text),
        preedit: None,
        notice: None,
        mode: None,
    }
}

// ---- 型の変換(core ↔ ipc)-------------------------------------------------------

fn to_ipc_key(key: Key) -> ime::Key {
    match key {
        Key::Char(ch) => ime::Key::Char { ch },
        Key::Space => ime::Key::Space,
        Key::Enter => ime::Key::Enter,
        Key::Backspace => ime::Key::Backspace,
        Key::Delete => ime::Key::Delete,
        Key::Escape => ime::Key::Escape,
        Key::Tab => ime::Key::Tab,
        Key::Left => ime::Key::Left,
        Key::Right => ime::Key::Right,
        Key::Up => ime::Key::Up,
        Key::Down => ime::Key::Down,
        Key::Home => ime::Key::Home,
        Key::End => ime::Key::End,
        Key::PageUp => ime::Key::PageUp,
        Key::PageDown => ime::Key::PageDown,
        Key::ToggleMode => ime::Key::ToggleMode,
        Key::Henkan => ime::Key::Henkan,
        Key::Muhenkan => ime::Key::Muhenkan,
        Key::F7 => ime::Key::F7,
        Key::Other => ime::Key::Other,
    }
}

fn to_ipc_mods(event: &KeyEvent) -> ime::Modifiers {
    let Modifiers {
        ctrl,
        alt,
        shift,
        keypad,
        vk,
    } = event.modifiers;
    ime::Modifiers {
        ctrl,
        alt,
        shift,
        keypad,
        vk,
    }
}

fn from_ipc_output(out: ime::Output) -> Output {
    Output {
        consumed: out.consumed,
        committed: out.committed,
        preedit: out.preedit.map(|p| Preedit {
            text: p.text,
            cursor: p.cursor,
            state: match p.state {
                ime::PreeditState::Input => PreeditState::Input,
                ime::PreeditState::Converting => PreeditState::Converting,
            },
        }),
        notice: match out.notice {
            Some(ime::Notice::EngineNotReady) => Some(Notice::EngineNotReady),
            // 「登録しました」などは、`take_message` で出す
            Some(
                ime::Notice::Registered
                | ime::Notice::CannotRegister
                | ime::Notice::CannotRegisterReading
                | ime::Notice::Unknown,
            )
            | None => None,
        },
        mode: from_ipc_mode(out.mode),
    }
}

fn from_ipc_mode(mode: Option<ime::Mode>) -> Option<Mode> {
    match mode {
        Some(ime::Mode::Direct) => Some(Mode::Direct),
        Some(ime::Mode::Hiragana) => Some(Mode::Hiragana),
        Some(ime::Mode::Unknown) | None => None,
    }
}

#[cfg(test)]
mod tests;
