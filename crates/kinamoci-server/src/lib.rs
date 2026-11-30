//! KinaMoci のサーバー(別プロセス)。
//!
//! いまは、管理用パイプ(`docs/ipc.md`)で、設定画面とやり取りする部分だけ。エンジンと IME 用パイプは、あとの PR で載せる。
//!
//! - [`state`] … サーバーの状態(設定の読み込み・読み直し・更新時刻の見張り、終了の合図)。どの OS でもテストできる
//! - [`serve`] … 1 つの接続の処理(挨拶・要求の振り分け・エラー)。`Read` + `Write` なら動く
//! - [`log`] … ファイルのログ(`init` を呼ぶまでは、何も書かない)
//! - `pipe`(Windows のみ)… 名前付きパイプの待ち受け

pub mod engine;
pub mod ime_serve;
pub mod log;
pub mod serve;
pub mod state;

#[cfg(windows)]
pub mod pipe;
