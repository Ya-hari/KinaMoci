//! 管理用パイプの待ち受け(Windows)。
//!
//! - **そのユーザーだけ**がつなげる(アクセス権は `D:P(A;;GA;;;<ユーザーの SID>)`)。リモートからの接続は、拒否する
//! - **サーバーは、ユーザーごとに 1 つだけ**: 最初のパイプを `FILE_FLAG_FIRST_PIPE_INSTANCE` で作る。すでに同じ名前のパイプがあれば、
//!   作れない(`AlreadyRunning`)
//! - 接続ごとに、スレッドで処理する(ブロッキングの読み書き)。管理用パイプが遅くても、IME 用パイプは止まらない(別のパイプ)

use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::windows::io::{FromRawHandle, RawHandle};
use std::sync::Arc;

use windows::Win32::Foundation::{
    ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::core::PCWSTR;

use crate::log;
use crate::serve::serve_connection;
use crate::state::ServerState;

/// 待ち受けを続けられなかった理由。
#[derive(Debug)]
pub enum PipeError {
    /// 同じ名前のパイプがすでにある(サーバーが、すでに動いている)
    AlreadyRunning,
    Io(io::Error),
}

impl std::fmt::Display for PipeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PipeError::AlreadyRunning => write!(f, "サーバーは、すでに動いています"),
            PipeError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for PipeError {}

fn wide_z(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// パイプの 1 つのインスタンスを作る。`first` なら、最初の 1 つ(同じ名前が、すでにあれば失敗する)。
fn create_instance(path_wide: &[u16], sddl_wide: &[u16], first: bool) -> Result<HANDLE, PipeError> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `sddl_wide` は 0 で終わる文字列。`descriptor` は有効な書き込み先
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl_wide.as_ptr()),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
    }
    .map_err(|e| PipeError::Io(io::Error::other(e)))?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    let open_mode = if first {
        PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE
    } else {
        PIPE_ACCESS_DUPLEX
    };
    // SAFETY: `path_wide` は 0 で終わる文字列。`attributes` は、この呼び出しの間、有効(記述子は、直後まで解放しない)
    let handle = unsafe {
        CreateNamedPipeW(
            PCWSTR(path_wide.as_ptr()),
            open_mode,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            64 * 1024,
            64 * 1024,
            0,
            Some(&attributes),
        )
    };
    let error = io::Error::last_os_error();
    // SAFETY: `descriptor` は、`ConvertStringSecurityDescriptorToSecurityDescriptorW` が `LocalAlloc` で確保したもの
    let _ = unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    if handle == INVALID_HANDLE_VALUE {
        // ERROR_ACCESS_DENIED(5): 最初のインスタンスを、すでにだれかが作っている
        return Err(if first && error.raw_os_error() == Some(5) {
            PipeError::AlreadyRunning
        } else {
            PipeError::Io(error)
        });
    }
    Ok(handle)
}

/// 管理用パイプを待ち受ける。終了の合図(`Shutdown`)が来るまで、戻らない。
///
/// `pipe_path` は、`\\.\pipe\…` の全体の名前。
pub fn run(pipe_path: &str, state: Arc<ServerState>) -> Result<(), PipeError> {
    let sid = kinamoci_ipc::pipe::current_user_sid().map_err(PipeError::Io)?;
    // そのユーザーだけに、すべての権限を与える。継承はしない(`P`)
    let sddl_wide = wide_z(&format!("D:P(A;;GA;;;{sid})"));
    let path_wide = wide_z(pipe_path);

    let mut first = true;
    loop {
        if state.shutdown_requested() {
            return Ok(());
        }
        let handle = create_instance(&path_wide, &sddl_wide, first)?;
        first = false;

        // クライアントが来るまで待つ。先に来ていたとき(ERROR_PIPE_CONNECTED)も、つながっている
        // SAFETY: `handle` は、いま作った有効なパイプのハンドル。同期の待ち(OVERLAPPED なし)
        let connected = match unsafe { ConnectNamedPipe(handle, None) } {
            Ok(()) => true,
            Err(e) => e.code() == windows::core::HRESULT::from_win32(ERROR_PIPE_CONNECTED.0),
        };
        if state.shutdown_requested() {
            // 終了の合図のあとに来た接続(待ち受けを起こすための接続)。処理せずに閉じる
            // SAFETY: `handle` は、このスレッドが持っている有効なハンドル(File に包んで、閉じる)
            drop(unsafe { File::from_raw_handle(handle.0 as RawHandle) });
            return Ok(());
        }
        if !connected {
            // SAFETY: 同上
            drop(unsafe { File::from_raw_handle(handle.0 as RawHandle) });
            continue;
        }

        let raw = handle.0 as usize;
        let state = Arc::clone(&state);
        let wake_path = pipe_path.to_string();
        std::thread::spawn(move || {
            let handle = HANDLE(raw as *mut c_void);
            // SAFETY: `raw` は、`ConnectNamedPipe` でつながった有効なパイプのハンドル。このスレッドが、持ち主になる
            let mut file = unsafe { File::from_raw_handle(raw as RawHandle) };
            if let Err(e) = serve_connection(&mut file, &state) {
                log!("connection ended with an error: {e}");
            }
            // 相手が、応答を読み終わるまで待ってから、切る(待たずに切ると、応答が失われる)
            let _ = file.sync_all();
            // SAFETY: `handle` は、まだ開いている有効なパイプのハンドル(`file` が、あとで閉じる)
            let _ = unsafe { DisconnectNamedPipe(handle) };
            drop(file);
            if state.shutdown_requested() {
                // 待ち受けの側は、次の接続を待って止まっている。接続して起こす
                let _ = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&wake_path);
            }
        });
    }
}
