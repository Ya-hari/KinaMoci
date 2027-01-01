//! アプリごとの、最初の入力モード。サーバーも DLL も、この同じ一覧と判定を使う。
//!
//! アプリは、**「種類:値」の文字列**で指す(`exe:code` など)。種類は、OS ごとのアダプターが決める。
//! ここでは、文字列の比較だけをして、OS の API は呼ばない。
//!
//! | 種類 | 例 | 意味 |
//! |---|---|---|
//! | `exe` | `exe:code` | Windows。実行ファイル名を小文字にして、`.exe` を外したもの。場所は見ない(入力モードの初期値だけに使い、安全の判断には使わない) |
//! | `bundle` | `bundle:com.apple.terminal` | Mac。バンドル ID |
//! | `app` | `app:org.gnome.terminal` | Linux(将来)。アプリ ID |

use crate::session::Mode;

/// 一覧の 1 行。`matches` のどれかに合うアプリは、`initial` で始める。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppModeRule {
    pub matches: Vec<String>,
    pub initial: Mode,
}

/// 直接入力で始めるアプリ(組み込み)。ターミナルと、コードエディターと、IDE。ほかは、ひらがな。
/// 文章を書くことも多いアプリ(メモ帳など)と、実行ファイルの名前を確かめられなかったものは、入れない。
const BUILTIN_DIRECT: &[&str] = &[
    // Windows ターミナル
    "exe:windowsterminal",
    "exe:cmd",
    "exe:powershell",
    "exe:pwsh",
    "exe:conhost",
    "exe:tabby",
    "exe:wezterm-gui",
    "exe:alacritty",
    "exe:hyper",
    "exe:mintty",
    // Windows コードエディター
    "exe:code",
    "exe:code - insiders",
    "exe:cursor",
    "exe:zed",
    "exe:vscodium",
    "exe:windsurf",
    "exe:sublime_text",
    "exe:neovide",
    "exe:nvim-qt",
    // Windows の IDE(JetBrains、Android Studio、Visual Studio)
    "exe:idea64",
    "exe:pycharm64",
    "exe:rider64",
    "exe:clion64",
    "exe:goland64",
    "exe:webstorm64",
    "exe:rustrover64",
    "exe:datagrip64",
    "exe:phpstorm64",
    "exe:rubymine64",
    "exe:studio64",
    "exe:devenv",
    // Linux ターミナル
    "app:gnome-terminal",
    "app:gnome-terminal-server",
    "app:org.gnome.terminal",
    "app:kgx",
    "app:org.gnome.console",
    "app:konsole",
    "app:org.kde.konsole",
    "app:alacritty",
    "app:kitty",
    "app:wezterm",
    "app:wezterm-gui",
    "app:foot",
    "app:ghostty",
    "app:tilix",
    "app:terminator",
    "app:xfce4-terminal",
    "app:mate-terminal",
    "app:lxterminal",
    "app:xterm",
    "app:urxvt",
    "app:st",
    "app:tabby",
    "app:hyper",
    // Linux コードエディター
    "app:code",
    "app:code-oss",
    "app:code-insiders",
    "app:codium",
    "app:cursor",
    "app:zed",
    "app:zed-editor",
    "app:windsurf",
    "app:sublime_text",
    "app:neovide",
    "app:nvim-qt",
    // macOS ターミナル
    "bundle:com.apple.terminal",
    "bundle:com.googlecode.iterm2",
    "bundle:com.github.wez.wezterm",
    "bundle:com.mitchellh.ghostty",
    "bundle:org.alacritty",
    "bundle:net.kovidgoyal.kitty",
    "bundle:dev.warp.warp-stable",
    // macOS コードエディター
    "bundle:com.microsoft.vscode",
    "bundle:com.microsoft.vscodeinsiders",
    "bundle:com.vscodium",
    "bundle:com.todesktop.230313mzl4w4u92",
    "bundle:dev.zed.zed",
    "bundle:com.apple.dt.xcode",
];

/// 組み込みの一覧。
pub fn builtin_rules() -> Vec<AppModeRule> {
    vec![AppModeRule {
        matches: BUILTIN_DIRECT.iter().map(|s| s.to_string()).collect(),
        initial: Mode::Direct,
    }]
}

/// `app` の最初のモード。`rules` を上から見て、最初に合った行を使う。どれにも合わなければ `default`。
/// 大文字・小文字は、区別しない。
pub fn initial_mode_for(app: &str, rules: &[AppModeRule], default: Mode) -> Mode {
    rules
        .iter()
        .find(|rule| rule.matches.iter().any(|m| m.eq_ignore_ascii_case(app)))
        .map_or(default, |rule| rule.initial)
}

/// Windows の実行ファイル名(`Code.exe`)から、アプリの名前(`exe:code`)を作る。
pub fn exe_app_id(file_name: &str) -> String {
    let name = file_name.to_ascii_lowercase();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    format!("exe:{stem}")
}

/// Linux のプログラム名・アプリ ID(`Alacritty`・`org.gnome.Terminal` など)から、アプリの名前(`app:alacritty`)を作る。
pub fn linux_app_id(program: &str) -> String {
    let base = program.rsplit('/').next().unwrap_or(program);
    format!("app:{}", base.to_ascii_lowercase())
}

/// macOS のバンドル ID(`com.apple.Terminal` など)から、アプリの名前(`bundle:com.apple.terminal`)を作る。
pub fn macos_app_id(bundle_id: &str) -> String {
    format!("bundle:{}", bundle_id.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn builtin(app: &str) -> Mode {
        initial_mode_for(app, &builtin_rules(), Mode::Hiragana)
    }

    #[test]
    fn terminals_and_code_editors_start_in_direct_mode() {
        for file in [
            "WindowsTerminal.exe",
            "cmd.exe",
            "powershell.exe",
            "pwsh.exe",
            "conhost.exe",
            "Code.exe",
            "Cursor.exe",
            "Tabby.exe",
            "wezterm-gui.exe",
            "alacritty.exe",
            "Hyper.exe",
            "mintty.exe",
            "Code - Insiders.exe",
            "Zed.exe",
            "VSCodium.exe",
            "Windsurf.exe",
            "sublime_text.exe",
            "neovide.exe",
            "nvim-qt.exe",
            "idea64.exe",
            "pycharm64.exe",
            "rider64.exe",
            "clion64.exe",
            "goland64.exe",
            "webstorm64.exe",
            "rustrover64.exe",
            "datagrip64.exe",
            "studio64.exe",
            "devenv.exe",
        ] {
            assert_eq!(builtin(&exe_app_id(file)), Mode::Direct, "{file}");
        }
    }

    #[test]
    fn other_apps_start_in_hiragana() {
        for file in [
            "notepad.exe",
            "chrome.exe",
            "codex.exe",
            "WINWORD.EXE",
            "Obsidian.exe",
            "?",
        ] {
            assert_eq!(builtin(&exe_app_id(file)), Mode::Hiragana, "{file}");
        }
    }

    #[test]
    fn the_first_matching_rule_wins_so_user_rules_can_override() {
        let mut rules = vec![AppModeRule {
            matches: vec!["EXE:Code".into()],
            initial: Mode::Hiragana,
        }];
        rules.extend(builtin_rules());
        assert_eq!(
            initial_mode_for("exe:code", &rules, Mode::Hiragana),
            Mode::Hiragana
        );
        assert_eq!(
            initial_mode_for("exe:cursor", &rules, Mode::Hiragana),
            Mode::Direct
        );
    }

    #[test]
    fn the_default_is_used_when_nothing_matches() {
        assert_eq!(
            initial_mode_for("exe:notepad", &builtin_rules(), Mode::Direct),
            Mode::Direct
        );
    }

    #[test]
    fn exe_ids_are_lowercase_without_the_extension() {
        assert_eq!(exe_app_id("WindowsTerminal.EXE"), "exe:windowsterminal");
        assert_eq!(exe_app_id("no-extension"), "exe:no-extension");
    }

    #[test]
    fn linux_terminals_and_editors_start_in_direct_mode() {
        for program in [
            "alacritty",
            "/usr/bin/kitty",
            "org.gnome.Terminal",
            "konsole",
            "code",
            "zed",
            "/opt/Tabby/tabby",
            "hyper",
            "code-insiders",
            "windsurf",
            "sublime_text",
            "neovide",
        ] {
            assert_eq!(builtin(&linux_app_id(program)), Mode::Direct, "{program}");
        }
        assert_eq!(builtin(&linux_app_id("firefox")), Mode::Hiragana);
    }

    #[test]
    fn macos_terminals_and_editors_start_in_direct_mode() {
        for bundle in [
            "com.apple.Terminal",
            "com.googlecode.iterm2",
            "com.mitchellh.ghostty",
            "com.microsoft.VSCode",
            "dev.zed.Zed",
            "com.apple.dt.Xcode",
        ] {
            assert_eq!(builtin(&macos_app_id(bundle)), Mode::Direct, "{bundle}");
        }
        assert_eq!(builtin(&macos_app_id("com.apple.Safari")), Mode::Hiragana);
    }
}
