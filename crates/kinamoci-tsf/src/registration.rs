//! 登録と解除(`regsvr32 kinamoci_tsf.dll` / `regsvr32 /u kinamoci_tsf.dll`)。
//!
//! 登録するもの:
//! 1. COM のクラス: `HKLM\SOFTWARE\Classes\CLSID\{クラス ID}\InprocServer32`(DLL のパスと、`ThreadingModel = Apartment`)
//! 2. TSF のプロファイル: 日本語(0x0411)の「KinaMoci」
//! 3. TSF のカテゴリ: キーボードの入力メソッドであること、入力中の文字列の見た目(下線)を提供すること
//!
//! HKLM に書くので、管理者権限が必要(`scripts/windows/install.ps1` が、昇格して実行する)。
//! 登録するカテゴリは、最小限にしてある(Store アプリ用の「イマーシブ対応」などは、DLL のアクセス権の設定が要るので、あとの PR で足す)。

use windows::Win32::Foundation::WIN32_ERROR;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::HKL;
use windows::Win32::UI::TextServices::{
    CLSID_TF_CategoryMgr, CLSID_TF_InputProcessorProfiles, GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER,
    GUID_TFCAT_TIP_KEYBOARD, ITfCategoryMgr, ITfInputProcessorProfileMgr,
    ITfInputProcessorProfiles,
};
use windows::core::{GUID, Interface, PCWSTR, Result};

use crate::com::{call, module};
use crate::fallback;
use crate::guids::{
    CLSID_DESCRIPTION, CLSID_KINAMOCI, GUID_PROFILE, LANGID_JAPANESE, PROFILE_DESCRIPTION,
};
use crate::log::log;

/// GUID を `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` の形の文字列にする。
fn guid_string(g: &GUID) -> String {
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7]
    )
}

/// 末尾に 0 を付けた UTF-16 の文字列。
fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn clsid_key() -> String {
    format!("SOFTWARE\\Classes\\CLSID\\{}", guid_string(&CLSID_KINAMOCI))
}

fn win32(error: WIN32_ERROR) -> Result<()> {
    error.ok()
}

/// この DLL のファイルのパス。
pub(crate) fn dll_path() -> Result<String> {
    let mut buffer = vec![0u16; 1024];
    // SAFETY: `buffer` は有効な書き込み先。`GetModuleFileNameW` は、バッファの長さまでしか書かない
    let len = unsafe { GetModuleFileNameW(Some(module()), &mut buffer) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err(windows::core::Error::from_thread());
    }
    Ok(String::from_utf16_lossy(&buffer[..len]))
}

/// レジストリのキーに、文字列の値を書く(`name` が空なら、既定の値)。
fn set_string(key: HKEY, name: &str, value: &str) -> Result<()> {
    let name = wide_z(name);
    let data: Vec<u8> = wide_z(value)
        .iter()
        .flat_map(|unit| unit.to_le_bytes())
        .collect();
    let name_ptr = if name.len() == 1 {
        PCWSTR::null()
    } else {
        PCWSTR(name.as_ptr())
    };
    // SAFETY: `key` は開いているキー。`name` は 0 で終わる文字列(null なら既定の値)。`data` は有効なバイト列
    win32(unsafe { RegSetValueExW(key, name_ptr, None, REG_SZ, Some(&data)) })
}

/// キーを作って(あれば開いて)、`f` を呼ぶ。終わったら閉じる。
fn with_key(subkey: &str, f: impl FnOnce(HKEY) -> Result<()>) -> Result<()> {
    let subkey = wide_z(subkey);
    let mut key = HKEY::default();
    // SAFETY: `subkey` は 0 で終わる文字列。`key` は有効な書き込み先
    win32(unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
    })?;
    let result = f(key);
    // SAFETY: `key` は、上で開いたキー
    let _ = unsafe { RegCloseKey(key) };
    result
}

/// COM のクラスと、TSF のプロファイル・カテゴリを登録する。
pub fn register_server() -> Result<()> {
    let path = dll_path()?;

    // 1. COM のクラス
    let key = clsid_key();
    with_key(&key, |k| set_string(k, "", CLSID_DESCRIPTION))?;
    with_key(&format!("{key}\\InprocServer32"), |k| {
        set_string(k, "", &path)?;
        set_string(k, "ThreadingModel", "Apartment")
    })?;

    // 2. TSF のプロファイル
    let profiles: ITfInputProcessorProfiles = call!(CoCreateInstance(
        &CLSID_TF_InputProcessorProfiles,
        None,
        CLSCTX_INPROC_SERVER
    ))?;
    call!(profiles.Register(&CLSID_KINAMOCI))?;
    let manager: ITfInputProcessorProfileMgr = profiles.cast()?;
    let description: Vec<u16> = PROFILE_DESCRIPTION.encode_utf16().collect();
    call!(manager.RegisterProfile(
        &CLSID_KINAMOCI,
        LANGID_JAPANESE,
        &GUID_PROFILE,
        &description,
        &[],
        0,
        HKL::default(),
        0,
        true,
        0,
    ))?;

    // 3. TSF のカテゴリ
    let categories: ITfCategoryMgr = call!(CoCreateInstance(
        &CLSID_TF_CategoryMgr,
        None,
        CLSCTX_INPROC_SERVER
    ))?;
    for category in [GUID_TFCAT_TIP_KEYBOARD, GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER] {
        call!(categories.RegisterCategory(&CLSID_KINAMOCI, &category, &CLSID_KINAMOCI))?;
    }
    log!("registered: dll={path}");
    Ok(())
}

/// 登録を消す。途中まで登録された状態でも、消せるものは全部消す(失敗は無視して、最後まで進む)。
pub fn unregister_server() -> Result<()> {
    // 選択中が KinaMoci なら、先に別の入力メソッドへ切り替える(消えたあとに、無効な入力メソッドに落ちないように)
    let switched_to = fallback::switch_away_from_ours();
    if let Ok(categories) = call!(CoCreateInstance::<_, ITfCategoryMgr>(
        &CLSID_TF_CategoryMgr,
        None,
        CLSCTX_INPROC_SERVER
    )) {
        for category in [GUID_TFCAT_TIP_KEYBOARD, GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER] {
            let _ =
                call!(categories.UnregisterCategory(&CLSID_KINAMOCI, &category, &CLSID_KINAMOCI));
        }
    }
    if let Ok(profiles) = call!(CoCreateInstance::<_, ITfInputProcessorProfiles>(
        &CLSID_TF_InputProcessorProfiles,
        None,
        CLSCTX_INPROC_SERVER
    )) {
        if let Ok(manager) = profiles.cast::<ITfInputProcessorProfileMgr>() {
            let _ = call!(manager.UnregisterProfile(
                &CLSID_KINAMOCI,
                LANGID_JAPANESE,
                &GUID_PROFILE,
                0
            ));
        }
        let _ = call!(profiles.Unregister(&CLSID_KINAMOCI));
    }
    let key = wide_z(&clsid_key());
    // キーがなくても(すでに消えていても)、失敗にはしない
    // SAFETY: `key` は 0 で終わる文字列
    let _ = unsafe { RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr())) };
    // TSF が、選択を別のものに書き換えていたら、もう一度切り替える
    if let Some(target) = switched_to {
        fallback::restore_after_unregister(target);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_is_formatted_like_a_registry_key() {
        assert_eq!(
            guid_string(&CLSID_KINAMOCI),
            "{2CAD496E-FA02-4ADF-997C-75CF3CB88486}"
        );
    }

    #[test]
    fn wide_strings_end_with_zero() {
        assert_eq!(wide_z("ab"), vec![0x61, 0x62, 0]);
        assert_eq!(wide_z(""), vec![0]);
    }
}
