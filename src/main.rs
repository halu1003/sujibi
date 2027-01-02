#![cfg_attr(not(test), windows_subsystem = "windows")]
mod asr;
mod avatar;
mod mic;
mod playback;
mod review;
mod session;
mod terms;
mod ui;

fn main() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let model = exe.parent().unwrap().join("models");
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        ui::error("找不到 Windows 本機應用程式資料夾。");
        return;
    };
    let folder = std::path::PathBuf::from(local).join("速記筆").join("錄音");
    ui::run(model, folder);
}
