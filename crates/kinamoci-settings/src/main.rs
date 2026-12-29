//! KinaMoci の設定画面(GPUI)。画面は `window`(解除は `uninstall_window`)、パイプは `worker` のスレッド。
#![windows_subsystem = "windows"]

mod add_word;
mod add_word_window;
mod controls;
mod download;
mod imported_section;
mod installed;
mod model;
mod open;
mod pack_section;
mod theme;
mod trace;
mod uninstall;
mod uninstall_window;
mod update_check;
mod update_page;
mod user_words;
mod user_words_page;
mod voice;
mod voice_key;
mod voice_page;
mod window;
mod worker;
mod zenz_section;

fn main() {
    // 更新の確かめ(`--check-update`)と、通知のボタンのリンク(`--link`)。画面を作るのは、リンクの「開く」だけ。
    // リンクはどのアプリからも開けるので、ほかの引数より先に調べる(docs/dev/update.md)
    if let Some(request) = update_check::from_args(std::env::args_os().skip(1)) {
        if let Some(page) = update_check::run(request) {
            window::run(page);
        }
        return;
    }
    // 「アプリと機能」の「アンインストール」。設定画面は作らない
    if let Some(request) = uninstall::from_args(std::env::args_os().skip(1)) {
        std::process::exit(uninstall::run(&request));
    }
    // ここから先は、画面を出す。前の版のフォルダから開かれたら、いま登録されている版の設定画面に任せる
    if installed::hand_over(std::env::args_os().skip(1)) {
        return;
    }
    // ユーザー辞書の「単語を登録する」窓だけを開く(`--register-word <読み>`。#83、core #104)
    if let Some(request) = add_word::from_args(std::env::args_os().skip(1)) {
        add_word_window::run(request);
        return;
    }
    let page = open::page_from_args(std::env::args().skip(1)).unwrap_or(open::Page::Appearance);
    window::run(page);
}
