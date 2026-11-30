//! パイプの名前。ユーザーの SID を入れて、別のユーザーのサーバーと混ざらないようにする。

/// 管理用パイプの名前(`\\.\pipe\kinamoci-<SID>-control`)。
pub fn control_pipe_path_for(sid: &str) -> String {
    format!(r"\\.\pipe\kinamoci-{sid}-control")
}

/// IME 用パイプの名前(`\\.\pipe\kinamoci-<SID>-ime`)。中身は、あとの PR で決める。
pub fn ime_pipe_path_for(sid: &str) -> String {
    format!(r"\\.\pipe\kinamoci-{sid}-ime")
}

/// ログインしているユーザーの SID(`S-1-5-21-…` の形)。
#[cfg(windows)]
pub fn current_user_sid() -> std::io::Result<String> {
    use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::core::PWSTR;

    let to_io = |e: windows::core::Error| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF);
    let mut token = HANDLE::default();
    // SAFETY: 自分のプロセスのハンドル(疑似ハンドル)と、有効な書き込み先を渡す
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.map_err(to_io)?;

    // まず、必要な長さを求める(失敗するのが正常)
    let mut needed = 0u32;
    // SAFETY: `token` は開いたトークン。長さだけを求める呼び出し(バッファは渡さない)
    let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut needed) };
    let mut buffer = vec![0u8; needed as usize];
    // SAFETY: `buffer` は `needed` バイトの有効な書き込み先
    let result = unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            needed,
            &mut needed,
        )
    };
    // SAFETY: `token` は、上で開いたハンドル
    let _ = unsafe { windows::Win32::Foundation::CloseHandle(token) };
    result.map_err(to_io)?;

    // SAFETY: `GetTokenInformation` が、`TOKEN_USER` を `buffer` の先頭に書いた
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    let mut text = PWSTR::null();
    // SAFETY: `user.User.Sid` は、`buffer` の中の有効な SID。`text` は有効な書き込み先
    unsafe { ConvertSidToStringSidW(user.User.Sid, &mut text) }.map_err(to_io)?;
    // SAFETY: `ConvertSidToStringSidW` が、0 で終わる文字列を `text` に確保した
    let sid = unsafe { text.to_string() }
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e));
    // SAFETY: `text` は、`ConvertSidToStringSidW` が `LocalAlloc` で確保したもの
    let _ = unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
    sid
}

/// このユーザーの、管理用パイプの名前。
#[cfg(windows)]
pub fn control_pipe_path() -> std::io::Result<String> {
    current_user_sid().map(|sid| control_pipe_path_for(&sid))
}

/// このユーザーの、IME 用パイプの名前。
#[cfg(windows)]
pub fn ime_pipe_path() -> std::io::Result<String> {
    current_user_sid().map(|sid| ime_pipe_path_for(&sid))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_names_include_the_sid() {
        assert_eq!(
            control_pipe_path_for("S-1-5-21-1-2-3-1001"),
            r"\\.\pipe\kinamoci-S-1-5-21-1-2-3-1001-control"
        );
        assert_eq!(
            ime_pipe_path_for("S-1-5-21-1-2-3-1001"),
            r"\\.\pipe\kinamoci-S-1-5-21-1-2-3-1001-ime"
        );
    }

    #[cfg(windows)]
    #[test]
    fn current_user_sid_looks_like_a_sid() {
        let sid = current_user_sid().unwrap();
        assert!(sid.starts_with("S-1-"), "{sid}");
        assert!(control_pipe_path().unwrap().contains(&sid));
    }
}
