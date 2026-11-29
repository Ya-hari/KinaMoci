//! 時間切れ付きの、名前付きパイプのクライアント側(Windows)。
//!
//! `std::fs::File` で開いたパイプの読み取りは、相手が何も返さないと、いつまでも戻らない。設定画面が、うっかり画面のスレッドで
//! 呼んでも固まらないように、非同期 I/O(OVERLAPPED)で読み書きして、時間が来たら取り消す(`CancelIoEx`)。
//! 時間切れは、読み書き 1 回ごとに数える(既定 3 秒)。時間切れになった接続は、途中まで読んだかもしれないので、つなぎ直すこと
//! ([`crate::client::ControlClient`] は、そのあとの呼び出しを `Disconnected` にする)。

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, ERROR_PIPE_BUSY, GENERIC_READ, GENERIC_WRITE, HANDLE,
    WAIT_TIMEOUT,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, OPEN_EXISTING, ReadFile, WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows::core::{HRESULT, PCWSTR};

/// 読み書き 1 回の、時間切れの既定値。
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(3);

/// パイプにつながるまで(ほかの接続で、パイプが埋まっているとき)待つ、最大の時間。
const BUSY_WAIT: Duration = Duration::from_millis(500);

fn to_io(e: windows::core::Error) -> io::Error {
    // HRESULT の下位 16 ビットが、Win32 のエラーコード
    io::Error::from_raw_os_error(e.code().0 & 0xFFFF)
}

/// 時間切れ付きのパイプ。`Read` + `Write`。
pub struct PipeStream {
    handle: HANDLE,
    /// 非同期 I/O の終わりを知らせる、イベント(手動リセット)
    event: HANDLE,
    timeout: Duration,
}

// SAFETY: HANDLE は、カーネルのオブジェクトを指す値で、スレッドをまたいで使ってよい。
// このハンドルは、`&mut self` を通してしか使わないので、同時に 2 つの I/O を走らせることはない
unsafe impl Send for PipeStream {}

impl PipeStream {
    /// パイプに、時間切れ付きでつなぐ。サーバーがなければ `NotFound`。ほかの接続で埋まっているときは、500 ミリ秒まで待つ。
    pub fn connect_to(path: &str, timeout: Duration) -> io::Result<PipeStream> {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let started = Instant::now();
        let handle = loop {
            // SAFETY: `wide` は 0 で終わる文字列。そのほかは、値の引数だけ
            let result = unsafe {
                CreateFileW(
                    PCWSTR(wide.as_ptr()),
                    GENERIC_READ.0 | GENERIC_WRITE.0,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED,
                    None,
                )
            };
            match result {
                Ok(handle) => break handle,
                Err(e) => {
                    let error = to_io(e);
                    if error.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32)
                        && started.elapsed() < BUSY_WAIT
                    {
                        std::thread::sleep(Duration::from_millis(10));
                    } else {
                        return Err(error);
                    }
                }
            }
        };
        // SAFETY: 名前も属性もない、手動リセットのイベントを作るだけ
        let event = match unsafe { CreateEventW(None, true, false, PCWSTR::null()) } {
            Ok(event) => event,
            Err(e) => {
                // SAFETY: `handle` は、上で開いたハンドル
                let _ = unsafe { CloseHandle(handle) };
                return Err(to_io(e));
            }
        };
        Ok(PipeStream {
            handle,
            event,
            timeout,
        })
    }

    /// 読み書き 1 回ごとの、時間切れ。
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    fn new_overlapped(&self) -> io::Result<OVERLAPPED> {
        // SAFETY: `self.event` は、有効なイベントのハンドル
        unsafe { ResetEvent(self.event) }.map_err(to_io)?;
        Ok(OVERLAPPED {
            hEvent: self.event,
            ..OVERLAPPED::default()
        })
    }

    /// 始めた非同期 I/O(`started` は、その呼び出しの結果)が終わるまで、時間切れまで待つ。転送したバイト数を返す。
    /// 時間切れなら、取り消して、終わるのを待ってから(バッファを、もう使わないと確かめてから)`TimedOut` を返す。
    fn finish(
        &self,
        overlapped: &mut OVERLAPPED,
        started: windows::core::Result<()>,
    ) -> io::Result<usize> {
        match started {
            Ok(()) => {}
            Err(e) if e.code() == HRESULT::from_win32(ERROR_IO_PENDING.0) => {}
            Err(e) => return Err(to_io(e)),
        }
        let millis = self.timeout.as_millis().min(u128::from(u32::MAX - 1)) as u32;
        // SAFETY: `self.event` は、有効なイベントのハンドル
        let wait = unsafe { WaitForSingleObject(self.event, millis) };
        let mut transferred = 0u32;
        if wait == WAIT_TIMEOUT {
            // SAFETY: `overlapped` は、いま走っている I/O のもの。`handle` は、その I/O を始めたハンドル
            let _ = unsafe { CancelIoEx(self.handle, Some(overlapped)) };
            // 取り消しが終わるまで待つ。その間に、終わっていたときは、成功として返す
            // SAFETY: 同上。`transferred` は有効な書き込み先
            return match unsafe {
                GetOverlappedResult(self.handle, overlapped, &mut transferred, true)
            } {
                Ok(()) => Ok(transferred as usize),
                Err(_) => Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "管理用パイプの応答が、時間内に返りませんでした",
                )),
            };
        }
        // SAFETY: `overlapped` は、終わった I/O のもの。`transferred` は有効な書き込み先
        unsafe { GetOverlappedResult(self.handle, overlapped, &mut transferred, false) }
            .map_err(to_io)?;
        Ok(transferred as usize)
    }
}

impl Read for PipeStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut overlapped = self.new_overlapped()?;
        // SAFETY: `buf` と `overlapped` は、`finish` が I/O の終わり(または、取り消しの完了)を待つまで、生きている
        let started = unsafe { ReadFile(self.handle, Some(buf), None, Some(&mut overlapped)) };
        self.finish(&mut overlapped, started)
    }
}

impl Write for PipeStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut overlapped = self.new_overlapped()?;
        // SAFETY: `buf` と `overlapped` は、`finish` が I/O の終わり(または、取り消しの完了)を待つまで、生きている
        let started = unsafe { WriteFile(self.handle, Some(buf), None, Some(&mut overlapped)) };
        self.finish(&mut overlapped, started)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for PipeStream {
    fn drop(&mut self) {
        // SAFETY: 2 つとも、`connect_to` で作った、まだ閉じていないハンドル
        unsafe {
            let _ = CloseHandle(self.handle);
            let _ = CloseHandle(self.event);
        }
    }
}
