//! KinaMoci のサーバー(別プロセス)。
//!
//! いまは、管理用パイプ(`docs/dev/ipc.md`)で、設定画面とやり取りする部分だけ。エンジンと IME 用パイプは、あとの PR で載せる。
//!
//! - [`state`] … サーバーの状態(設定の読み込み・読み直し・更新時刻の見張り、終了の合図)。どの OS でもテストできる
//! - [`serve`] … 1 つの接続の処理(挨拶・要求の振り分け・エラー)。`Read` + `Write` なら動く
//! - [`log`] … ファイルのログ(`init` を呼ぶまでは、何も書かない)
//! - `pipe`(Windows のみ)… 名前付きパイプの待ち受け
//! - `single`(Windows のみ)… 1 つだけにする(名前付きミューテックス)。起動したら、辞書もパイプも触る前に取る
//! - `ctl`(Windows のみ)… `kinamoci-ctl`(状態を見る・止める)の中身

pub mod dictation;
pub mod engine;
pub mod ime_serve;
pub mod imported_store;
pub mod learning_store;
pub mod log;
pub mod register_window;
pub mod resident;
pub mod serve;
pub mod state;
pub mod typo_store;
pub mod userdict_store;
pub mod voice;
pub mod zenz;

#[cfg(any(windows, unix))]
pub mod ctl;
#[cfg(any(windows, unix))]
pub mod pipe;
#[cfg(any(windows, unix))]
pub mod single;
