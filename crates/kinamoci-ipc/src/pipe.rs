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
    // `TOKEN_USER` はポインターを含むので、8 バイトの境目に置く(`Vec<u8>` では、置かれる保証がない)
    let mut buffer = vec![0u64; (needed as usize).div_ceil(size_of::<u64>())];
    // SAFETY: `buffer` は、`needed` バイト以上の有効な書き込み先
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

    const { assert!(align_of::<TOKEN_USER>() <= align_of::<u64>()) };
    // SAFETY: `GetTokenInformation` が、`TOKEN_USER` を `buffer` の先頭に書いた。境目も合っている(上で確かめた)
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

#[cfg(unix)]
pub fn current_euid() -> u32 {
    // SAFETY: geteuid は実効 UID を返すだけで副作用はない
    unsafe { libc::geteuid() }
}

#[cfg(unix)]
fn runtime_dir_from(
    xdg_runtime_dir: Option<&std::ffi::OsStr>,
    tmpdir: Option<&std::ffi::OsStr>,
    uid: u32,
) -> std::path::PathBuf {
    if let Some(dir) = xdg_runtime_dir
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        return dir.join("kinamoci");
    }
    #[cfg(target_os = "macos")]
    let base = {
        let _ = tmpdir;
        std::path::PathBuf::from("/tmp")
    };
    #[cfg(not(target_os = "macos"))]
    let base = tmpdir
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/tmp"));
    base.join(format!("kinamoci-{uid}"))
}

#[cfg(unix)]
pub fn runtime_dir() -> std::path::PathBuf {
    runtime_dir_from(
        std::env::var_os("XDG_RUNTIME_DIR").as_deref(),
        std::env::var_os("TMPDIR").as_deref(),
        current_euid(),
    )
}

#[cfg(unix)]
pub fn validate_private_dir(dir: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let meta = std::fs::symlink_metadata(dir)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!("実行時ディレクトリが不正です: {}", dir.display()),
        ));
    }
    if meta.uid() != current_euid() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!(
                "実行時ディレクトリの所有者が一致しません: {}",
                dir.display()
            ),
        ));
    }
    let mode = meta.permissions().mode() & 0o7777;
    if mode != 0o700 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!(
                "実行時ディレクトリの権限が 0700 ではありません ({mode:04o}): {}",
                dir.display()
            ),
        ));
    }
    Ok(())
}

#[cfg(unix)]
pub fn ensure_private_dir(dir: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;

    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Some(parent) = dir.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)?;
            }
            match std::fs::DirBuilder::new().mode(0o700).create(dir) {
                Ok(()) => {}
                Err(e2) if e2.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e2) => return Err(e2),
            }
        }
        Err(e) => return Err(e),
    }
    validate_private_dir(dir)
}

#[cfg(unix)]
fn validated_runtime_dir() -> std::io::Result<std::path::PathBuf> {
    let dir = runtime_dir();
    match validate_private_dir(&dir) {
        Ok(()) => Ok(dir),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(dir),
        Err(e) => Err(e),
    }
}

#[cfg(unix)]
pub fn control_pipe_path() -> std::io::Result<String> {
    Ok(validated_runtime_dir()?
        .join("control.sock")
        .to_string_lossy()
        .into_owned())
}

#[cfg(unix)]
pub fn ime_pipe_path() -> std::io::Result<String> {
    Ok(validated_runtime_dir()?
        .join("ime.sock")
        .to_string_lossy()
        .into_owned())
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

    #[cfg(unix)]
    #[test]
    fn unix_socket_paths_end_with_expected_filenames() {
        let control = control_pipe_path().unwrap();
        let ime = ime_pipe_path().unwrap();
        assert!(control.ends_with("/control.sock"), "{control}");
        assert!(ime.ends_with("/ime.sock"), "{ime}");
        assert_ne!(control, ime);
    }

    #[cfg(unix)]
    #[test]
    fn runtime_dir_prefers_xdg_then_tmpdir_then_tmp() {
        use std::ffi::OsStr;
        use std::path::PathBuf;

        assert_eq!(
            runtime_dir_from(
                Some(OsStr::new("/run/user/1000")),
                Some(OsStr::new("/var/tmp")),
                1000
            ),
            PathBuf::from("/run/user/1000/kinamoci")
        );
        #[cfg(target_os = "macos")]
        let expected_fallback = PathBuf::from("/tmp/kinamoci-1000");
        #[cfg(not(target_os = "macos"))]
        let expected_fallback = PathBuf::from("/var/tmp/kinamoci-1000");

        assert_eq!(
            runtime_dir_from(None, Some(OsStr::new("/var/tmp")), 1000),
            expected_fallback
        );
        assert_eq!(
            runtime_dir_from(
                Some(OsStr::new("relative/dir")),
                Some(OsStr::new("/var/tmp")),
                1000
            ),
            expected_fallback
        );
        assert_eq!(
            runtime_dir_from(Some(OsStr::new("")), Some(OsStr::new("")), 1000),
            PathBuf::from("/tmp/kinamoci-1000")
        );
    }

    #[cfg(unix)]
    #[test]
    fn ensure_private_dir_rejects_loose_permissions_and_symlinks() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let root = std::env::temp_dir().join(format!("kinamoci-pipe-perm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let ok_dir = root.join("ok");
        ensure_private_dir(&ok_dir).unwrap();
        assert_eq!(
            std::fs::metadata(&ok_dir).unwrap().permissions().mode() & 0o7777,
            0o700
        );

        let loose = root.join("loose");
        std::fs::create_dir(&loose).unwrap();
        std::fs::set_permissions(&loose, std::fs::Permissions::from_mode(0o755)).unwrap();
        let err = ensure_private_dir(&loose).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);

        let sticky = root.join("sticky");
        std::fs::create_dir(&sticky).unwrap();
        std::fs::set_permissions(&sticky, std::fs::Permissions::from_mode(0o1700)).unwrap();
        let err = ensure_private_dir(&sticky).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);

        let link = root.join("link");
        symlink(&ok_dir, &link).unwrap();
        let err = ensure_private_dir(&link).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);

        let _ = std::fs::remove_dir_all(&root);
    }
}
