//! KinaMoci の設定ファイルと、管理用パイプ(設定画面 ↔ サーバー)。
//!
//! 設定画面(Slint の GPLv3 版。設定画面も GPL-3.0-or-later)は、このクレートに依存して、サーバーと同じ型・同じ決まりで、設定を読み書きし、サーバーと話す。
//! 約束の本体は、`docs/settings.md`(設定ファイル)と `docs/ipc.md`(管理用パイプ)。
//!
//! - [`settings`] … 設定の型・既定値・読み込みの決まり(範囲外は、その項目だけ既定値)・保存(知らないキーを残す)
//! - [`protocol`] … 要求・応答・エラーの型
//! - [`framing`] … 4 バイトの長さ + 本文、の読み書き
//! - [`ime`] … IME 用パイプ(DLL ↔ サーバー)の型とクライアント
//! - [`client`] … 管理用パイプのクライアント(`Read` + `Write` なら、どこでも動く。Windows では `connect()` でパイプにつながる)
//! - [`pipe`] … パイプの名前(Windows では、ユーザーの SID を調べる)
//! - `pipe_stream`(Windows のみ)… 時間切れ付きの、名前付きパイプのクライアント側
//!
//! 依存は小さく保つ(`serde`、`serde_json`、Windows でユーザーの SID を調べる `windows`)。

pub mod client;
pub mod framing;
pub mod ime;
pub mod pipe;
#[cfg(windows)]
pub mod pipe_stream;
pub mod protocol;
pub mod settings;
pub mod timefmt;
