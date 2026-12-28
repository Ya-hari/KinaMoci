//! GitHub と pkg.kinamoci.app から読む(HTTPS の GET だけ)。Windows の WinHTTP を使い、Windows のプロキシの設定に従う。
//! こちらから送るのは、要求の行と決まった見出し(User-Agent・Accept)だけ。

use std::fmt;
use std::io::Write;

/// 読んでよい相手。添付のファイルは github.com から別の場所に転送されるが、
/// 中身はハッシュと来歴で確かめる
const ALLOWED_HOSTS: &[&str] = &["api.github.com", "github.com", "pkg.kinamoci.app"];

#[derive(Debug)]
pub enum HttpError {
    /// 決まりの外の URL
    BadUrl(String),
    /// つながらない・途中で切れた(Windows のエラー)
    Network(String),
    /// 200 以外の応答
    Status(u32),
    /// 途中からの続きを、もらえなかった(はじめから取り直す)
    NoRange,
    /// 上限より大きい
    TooLarge,
    /// 書き込めない
    Io(std::io::Error),
    /// Windows 以外
    Unsupported,
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadUrl(u) => write!(f, "読めない URL です: {u}"),
            Self::Network(e) => write!(f, "つながりません: {e}"),
            Self::Status(s) => write!(f, "相手の応答が {s} でした"),
            Self::NoRange => f.write_str("途中からの続きを、もらえませんでした"),
            Self::TooLarge => f.write_str("ファイルが大きすぎます"),
            Self::Io(e) => write!(f, "書き込めません: {e}"),
            Self::Unsupported => f.write_str("この OS では読めません"),
        }
    }
}

impl std::error::Error for HttpError {}

/// `https://host/path` を分ける。許した相手でなければ `Err`
pub fn split_url(url: &str) -> Result<(&str, &str), HttpError> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| HttpError::BadUrl(url.to_owned()))?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if !ALLOWED_HOSTS.contains(&host) {
        return Err(HttpError::BadUrl(url.to_owned()));
    }
    Ok((host, path))
}

/// GET して、本文を `out` に書く。`max_bytes` を超えたら止める。書いたバイト数を返す
pub fn get(url: &str, accept: &str, max_bytes: u64, out: &mut dyn Write) -> Result<u64, HttpError> {
    get_from(url, accept, 0, max_bytes, out)
}

/// `from` バイト目から先を GET する。返すのは、今回書いたバイト数(`max_bytes` も、今回の分の上限)。
/// 相手が続きに応じないときは、何も書かずに [`HttpError::NoRange`]
pub fn get_from(
    url: &str,
    accept: &str,
    from: u64,
    max_bytes: u64,
    out: &mut dyn Write,
) -> Result<u64, HttpError> {
    let (host, path) = split_url(url)?;
    imp::get(host, path, accept, from, max_bytes, out)
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::io::Write;

    use windows::Win32::Networking::WinHttp::*;
    use windows::core::{HSTRING, PCWSTR};

    use super::HttpError;

    /// 待つ時間(ミリ秒)。名前の解決・接続・送信・受信のそれぞれ
    const TIMEOUT_MS: i32 = 30_000;

    /// WinHTTP の取っ手。落ちるときに閉じる
    struct Handle(*mut c_void);

    impl Handle {
        fn new(h: *mut c_void, what: &str) -> Result<Self, HttpError> {
            if h.is_null() {
                Err(HttpError::Network(format!(
                    "{what}: {}",
                    windows::core::Error::from_thread()
                )))
            } else {
                Ok(Self(h))
            }
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: self.0 は WinHttpOpen・Connect・OpenRequest が返した、まだ閉じていない取っ手
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }

    fn net(what: &str) -> impl Fn(windows::core::Error) -> HttpError + '_ {
        move |e| HttpError::Network(format!("{what}: {e}"))
    }

    pub fn get(
        host: &str,
        path: &str,
        accept: &str,
        from: u64,
        max_bytes: u64,
        out: &mut dyn Write,
    ) -> Result<u64, HttpError> {
        let agent = HSTRING::from(concat!("KinaMoci-update/", env!("CARGO_PKG_VERSION")));
        // SAFETY: 渡す文字列は、この関数の中で生きている HSTRING。返る取っ手は Handle が閉じる
        let session = Handle::new(
            unsafe {
                WinHttpOpen(
                    &agent,
                    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    0,
                )
            },
            "WinHttpOpen",
        )?;
        // SAFETY: session は開いている取っ手
        unsafe { WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS) }
            .map_err(net("WinHttpSetTimeouts"))?;
        // TLS 1.2 と 1.3 だけ
        let protocols = (WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3)
            .to_le_bytes();
        // SAFETY: session は開いている取っ手。値は 4 バイト
        let _ = unsafe {
            WinHttpSetOption(
                Some(session.0),
                WINHTTP_OPTION_SECURE_PROTOCOLS,
                Some(&protocols),
            )
        };

        let host_w = HSTRING::from(host);
        // SAFETY: session は開いている取っ手。host_w はこの関数の中で生きている
        let connect = Handle::new(
            unsafe { WinHttpConnect(session.0, &host_w, INTERNET_DEFAULT_HTTPS_PORT, 0) },
            "WinHttpConnect",
        )?;
        let verb = HSTRING::from("GET");
        let path_w = HSTRING::from(path);
        // SAFETY: connect は開いている取っ手。文字列はこの関数の中で生きている。受け付ける種類の一覧は渡さない(null)
        let request = Handle::new(
            unsafe {
                WinHttpOpenRequest(
                    connect.0,
                    &verb,
                    &path_w,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    std::ptr::null(),
                    WINHTTP_FLAG_SECURE,
                )
            },
            "WinHttpOpenRequest",
        )?;
        // https から http への転送はしない(既定と同じ。念のため)
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP.to_le_bytes();
        // SAFETY: request は開いている取っ手。値は 4 バイト
        let _ = unsafe {
            WinHttpSetOption(
                Some(request.0),
                WINHTTP_OPTION_REDIRECT_POLICY,
                Some(&policy),
            )
        };

        let mut headers = format!("Accept: {accept}\r\n");
        if host == "api.github.com" {
            headers.push_str("X-GitHub-Api-Version: 2022-11-28\r\n");
        }
        if from > 0 {
            headers.push_str(&format!("Range: bytes={from}-\r\n"));
        }
        let headers: Vec<u16> = headers.encode_utf16().collect();
        // SAFETY: request は開いている取っ手。headers はこの関数の中で生きている。本文は送らない
        unsafe { WinHttpSendRequest(request.0, Some(&headers), None, 0, 0, 0) }
            .map_err(net("WinHttpSendRequest"))?;
        // SAFETY: request は送ったあとの取っ手
        unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) }
            .map_err(net("WinHttpReceiveResponse"))?;

        let mut status: u32 = 0;
        let mut len = std::mem::size_of::<u32>() as u32;
        // SAFETY: request は応答を受けた取っ手。status は 4 バイトで、len がその大きさ
        unsafe {
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut u32 as *mut c_void),
                &mut len,
                std::ptr::null_mut(),
            )
        }
        .map_err(net("WinHttpQueryHeaders"))?;
        match (status, from) {
            (200, 0) | (206, 1..) => {}
            // 200 は、続きではなく、はじめからの中身
            (200 | 416, 1..) => return Err(HttpError::NoRange),
            _ => return Err(HttpError::Status(status)),
        }

        let mut total: u64 = 0;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut read: u32 = 0;
            // SAFETY: buf は buf.len() バイトの書ける場所。read に読んだ大きさが入る
            unsafe {
                WinHttpReadData(
                    request.0,
                    buf.as_mut_ptr() as *mut c_void,
                    buf.len() as u32,
                    &mut read,
                )
            }
            .map_err(net("WinHttpReadData"))?;
            if read == 0 {
                break;
            }
            total += u64::from(read);
            if total > max_bytes {
                return Err(HttpError::TooLarge);
            }
            out.write_all(&buf[..read as usize])
                .map_err(HttpError::Io)?;
        }
        Ok(total)
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io::Write;

    use super::HttpError;

    pub fn get(
        _host: &str,
        _path: &str,
        _accept: &str,
        _from: u64,
        _max_bytes: u64,
        _out: &mut dyn Write,
    ) -> Result<u64, HttpError> {
        Err(HttpError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 許した相手だけ() {
        assert_eq!(
            split_url("https://api.github.com/repos/x").unwrap(),
            ("api.github.com", "/repos/x")
        );
        assert_eq!(
            split_url("https://github.com").unwrap(),
            ("github.com", "/")
        );
        for u in [
            "http://api.github.com/x",
            "https://example.com/x",
            "https://api.github.com.example.com/x",
            "https://github.com:8443/x",
            "http://pkg.kinamoci.app/x",
            "https://pkg.kinamoci.app.example.com/x",
            "ftp://github.com/",
        ] {
            assert!(split_url(u).is_err(), "{u}");
        }
    }
}
