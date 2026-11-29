//! KinaMoci の TSF の GUID。
//!
//! どれも KinaMoci 専用に作った値で、**変えてはいけない**(変えると、登録済みの別物として扱われる)。

use windows::core::GUID;

/// テキストサービスのクラス ID(COM のクラス)。
pub const CLSID_KINAMOCI: GUID = GUID::from_u128(0x2CAD496E_FA02_4ADF_997C_75CF3CB88486);

/// 言語プロファイル(「日本語 - KinaMoci」)。
pub const GUID_PROFILE: GUID = GUID::from_u128(0xDC28E878_3788_4A7D_83BA_D5D24CA36B83);

/// 入力中(変換前)の文字列の見た目(下線)の ID。
pub const GUID_DISPLAY_ATTRIBUTE_INPUT: GUID =
    GUID::from_u128(0xB84B34BC_7544_4DD5_BF11_0BA1D90875C0);

/// 変換後(候補を選んでいる最中)の文字列の見た目の ID。いまは使わないが、登録だけしておく。
pub const GUID_DISPLAY_ATTRIBUTE_CONVERTED: GUID =
    GUID::from_u128(0xB3D5EB27_8050_4757_AB87_ADB64BC65149);

/// 日本語の言語 ID(LANGID)。
pub const LANGID_JAPANESE: u16 = 0x0411;

/// 言語バーなどに出す名前。
pub const PROFILE_DESCRIPTION: &str = "KinaMoci";

/// COM に登録するときの説明。
pub const CLSID_DESCRIPTION: &str = "KinaMoci Text Service";
