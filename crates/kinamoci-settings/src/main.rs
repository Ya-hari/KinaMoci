//! KinaMoci の設定画面。画面は Slint(`ui/`)、設定とサーバーの結線は `ui_bridge`、パイプは `worker` のスレッド。
#![windows_subsystem = "windows"]

mod model;
mod ui_bridge;
mod worker;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let app = App::new()?;
    let bridge = ui_bridge::install(&app);
    let result = app.run();
    // 画面を閉じる直前の変更も、書いてから終わる
    drop(app);
    bridge.finish();
    result
}
