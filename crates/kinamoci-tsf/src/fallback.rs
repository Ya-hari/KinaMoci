//! 登録を解除するときに、「選択中の入力メソッド」が、消える KinaMoci のままにならないようにする。
//!
//! 背景: KinaMoci を選んで使っている状態で登録を消すと、TSF は、選択中の入力メソッドを、日本語の「既定」に落とす。
//! その先が、このユーザーには無効な入力メソッド(Microsoft IME は、HKLM では無効のまま、ユーザーが追加して使う作り)だと、
//! どの入力メソッドも使えなくなった(Google 日本語入力を使っている環境で起きた)。
//! そこで、解除の前に、ユーザーが使っている別の入力メソッドに、選択を切り替えておく。
//! 解除のあとで、TSF が別のものに書き換えていたら、もう一度切り替える。
//!
//! どれも「できたら」の処理で、失敗しても解除は続ける(エラーは捨てて、ログに残す)。
//! 選択中が KinaMoci でなければ、何もしない(使っている入力メソッドを、勝手に変えない)。

use std::ffi::c_void;

use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::UI::Input::KeyboardAndMouse::HKL;
use windows::Win32::UI::TextServices::{
    CLSID_TF_InputProcessorProfiles, GUID_TFCAT_TIP_KEYBOARD, ITfInputProcessorProfileMgr,
    ITfInputProcessorProfiles, TF_INPUTPROCESSORPROFILE, TF_IPP_FLAG_ENABLED,
    TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE, TF_IPPMF_FORSESSION, TF_PROFILETYPE_INPUTPROCESSOR,
};
use windows::core::{GUID, Interface, w};

use crate::com::call;
use crate::guids::{CLSID_KINAMOCI, LANGID_JAPANESE};
use crate::log::log;

/// 切り替える先の入力メソッド(クラス ID とプロファイル ID)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub clsid: GUID,
    pub profile: GUID,
}

/// 列挙で得た、1つのプロファイルの情報。
#[derive(Debug, Clone, Copy)]
pub struct ProfileInfo {
    pub target: Target,
    /// このユーザーで有効か
    pub enabled: bool,
    /// 入力メソッド(TIP)か(キーボードレイアウトではないか)
    pub input_processor: bool,
}

/// 切り替える先を選ぶ。KinaMoci 以外の、有効な入力メソッドから選ぶ。
/// 日本語の既定(`default`)がその中にあれば、それを選ぶ。なければ、最初のもの。
pub fn choose_fallback(
    profiles: &[ProfileInfo],
    default: Option<Target>,
    ours: &GUID,
) -> Option<Target> {
    let candidates: Vec<Target> = profiles
        .iter()
        .filter(|p| p.enabled && p.input_processor && p.target.clsid != *ours)
        .map(|p| p.target)
        .collect();
    default
        .filter(|d| candidates.contains(d))
        .or_else(|| candidates.first().copied())
}

/// `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`(中かっこは、なくてもよい)の文字列を GUID にする。
pub fn parse_guid(text: &str) -> Option<GUID> {
    let inner = text.trim().trim_start_matches('{').trim_end_matches('}');
    if inner.len() != 36 {
        return None;
    }
    GUID::try_from(inner).ok()
}

/// 日本語で、いま選択中の入力メソッドのクラス ID(HKCU の `Assemblies` の `Default`)。
/// 「キーボードの入力メソッド」のカテゴリ(`{34745C63-…}`)の下にある。
fn selected_clsid() -> Option<GUID> {
    let mut buffer = [0u16; 64];
    let mut size = std::mem::size_of_val(&buffer) as u32;
    // SAFETY: `buffer` は、`size` バイトの有効な書き込み先。`RegGetValueW` は、その長さまでしか書かない
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(
                "Software\\Microsoft\\CTF\\Assemblies\\0x00000411\\{34745C63-B2F0-4784-8B67-5E12C8701A31}"
            ),
            w!("Default"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast::<c_void>()),
            Some(&mut size),
        )
    };
    if result.is_err() {
        return None;
    }
    // `size` は、終わりの 0 を含むバイト数
    let units = (size as usize / 2).saturating_sub(1).min(buffer.len());
    parse_guid(&String::from_utf16_lossy(&buffer[..units]))
}

/// TSF のプロファイルの管理オブジェクトを作る(`regsvr32` は、COM を初期化してから、解除を呼ぶ)。
fn managers() -> Option<(ITfInputProcessorProfiles, ITfInputProcessorProfileMgr)> {
    let profiles: ITfInputProcessorProfiles = call!(CoCreateInstance(
        &CLSID_TF_InputProcessorProfiles,
        None,
        CLSCTX_INPROC_SERVER
    ))
    .ok()?;
    let manager: ITfInputProcessorProfileMgr = profiles.cast().ok()?;
    Some((profiles, manager))
}

/// 日本語の、有効な入力メソッドを列挙して、切り替える先を選ぶ。
fn find_fallback(
    profiles: &ITfInputProcessorProfiles,
    manager: &ITfInputProcessorProfileMgr,
) -> Option<Target> {
    let list = call!(manager.EnumProfiles(LANGID_JAPANESE)).ok()?;
    let mut found = Vec::new();
    loop {
        let mut buffer = [TF_INPUTPROCESSORPROFILE::default(); 8];
        let mut fetched = 0u32;
        if call!(list.Next(&mut buffer, &mut fetched)).is_err() || fetched == 0 {
            break;
        }
        for p in &buffer[..(fetched as usize).min(buffer.len())] {
            found.push(ProfileInfo {
                target: Target {
                    clsid: p.clsid,
                    profile: p.guidProfile,
                },
                enabled: p.dwFlags & TF_IPP_FLAG_ENABLED != 0,
                input_processor: p.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR,
            });
        }
    }
    let mut clsid = GUID::zeroed();
    let mut profile = GUID::zeroed();
    let default = call!(profiles.GetDefaultLanguageProfile(
        LANGID_JAPANESE,
        &GUID_TFCAT_TIP_KEYBOARD,
        &mut clsid,
        &mut profile
    ))
    .ok()
    .map(|()| Target { clsid, profile });
    choose_fallback(&found, default, &CLSID_KINAMOCI)
}

/// セッション全体で、選択を `target` に切り替える。
fn activate(manager: &ITfInputProcessorProfileMgr, target: Target) -> bool {
    call!(manager.ActivateProfile(
        TF_PROFILETYPE_INPUTPROCESSOR,
        LANGID_JAPANESE,
        &target.clsid,
        &target.profile,
        HKL::default(),
        TF_IPPMF_FORSESSION | TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE,
    ))
    .is_ok()
}

/// 選択中が KinaMoci なら、別の入力メソッドに切り替える。切り替えたら、その先を返す。
pub fn switch_away_from_ours() -> Option<Target> {
    if selected_clsid()? != CLSID_KINAMOCI {
        return None;
    }
    let Some((profiles, manager)) = managers() else {
        log!("unregister: KinaMoci is selected, but the TSF profile manager is not available");
        return None;
    };
    let Some(target) = find_fallback(&profiles, &manager) else {
        log!("unregister: KinaMoci is selected, but no other enabled input method was found");
        return None;
    };
    if activate(&manager, target) {
        log!(
            "unregister: KinaMoci was selected; switched to {:?}",
            target.clsid
        );
        Some(target)
    } else {
        log!(
            "unregister: KinaMoci was selected; switching to {:?} failed",
            target.clsid
        );
        None
    }
}

/// 解除のあとで、選択が `target` でなくなっていたら(TSF が、別のものに書き換えたら)、もう一度切り替える。
pub fn restore_after_unregister(target: Target) {
    if selected_clsid() == Some(target.clsid) {
        return;
    }
    let Some((_, manager)) = managers() else {
        return;
    };
    let ok = activate(&manager, target);
    log!(
        "unregister: the selection changed after unregistering; switched back to {:?} (ok={ok})",
        target.clsid
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(n: u128) -> Target {
        Target {
            clsid: GUID::from_u128(n),
            profile: GUID::from_u128(n + 1000),
        }
    }

    fn info(n: u128, enabled: bool, input_processor: bool) -> ProfileInfo {
        ProfileInfo {
            target: target(n),
            enabled,
            input_processor,
        }
    }

    #[test]
    fn chooses_the_default_when_it_is_a_candidate() {
        let ours = CLSID_KINAMOCI;
        let list = [info(1, true, true), info(2, true, true)];
        assert_eq!(
            choose_fallback(&list, Some(target(2)), &ours),
            Some(target(2))
        );
    }

    #[test]
    fn falls_back_to_the_first_candidate() {
        let ours = CLSID_KINAMOCI;
        let list = [info(1, true, true), info(2, true, true)];
        assert_eq!(choose_fallback(&list, None, &ours), Some(target(1)));
        // 既定が、候補にないもの(無効)のときも、最初の候補
        let list = [info(1, true, true), info(3, false, true)];
        assert_eq!(
            choose_fallback(&list, Some(target(3)), &ours),
            Some(target(1))
        );
    }

    #[test]
    fn never_chooses_ours_or_disabled_or_keyboard_layouts() {
        let ours_target = Target {
            clsid: CLSID_KINAMOCI,
            profile: GUID::from_u128(5),
        };
        let list = [
            ProfileInfo {
                target: ours_target,
                enabled: true,
                input_processor: true,
            },
            info(1, false, true),
            info(2, true, false),
        ];
        // 既定が KinaMoci でも、選ばない
        assert_eq!(
            choose_fallback(&list, Some(ours_target), &CLSID_KINAMOCI),
            None
        );
    }

    #[test]
    fn parses_guids_with_and_without_braces() {
        let want = GUID::from_u128(0x2CAD496E_FA02_4ADF_997C_75CF3CB88486);
        assert_eq!(
            parse_guid("{2CAD496E-FA02-4ADF-997C-75CF3CB88486}"),
            Some(want)
        );
        assert_eq!(
            parse_guid("2cad496e-fa02-4adf-997c-75cf3cb88486"),
            Some(want)
        );
        assert_eq!(
            parse_guid(" {2CAD496E-FA02-4ADF-997C-75CF3CB88486} "),
            Some(want)
        );
        assert_eq!(parse_guid(""), None);
        assert_eq!(parse_guid("{not-a-guid}"), None);
    }

    /// この PC で、何が選ばれるかを、見るだけ(何も切り替えない)。手で動かす:
    /// `cargo test -p kinamoci-tsf dry_run -- --ignored --nocapture`
    #[test]
    #[ignore = "この PC の入力メソッドを調べるだけ。手で動かす"]
    fn dry_run_on_this_machine() {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        // SAFETY: テストのスレッドで、COM を初期化するだけ
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        println!("選択中のクラス ID: {:?}", selected_clsid());
        println!(
            "選択中は KinaMoci か: {}",
            selected_clsid() == Some(CLSID_KINAMOCI)
        );
        let (profiles, manager) = managers().expect("TSF の管理オブジェクトを作れない");
        println!(
            "切り替える先(選んだだけ。切り替えない): {:?}",
            find_fallback(&profiles, &manager)
        );
    }
}
