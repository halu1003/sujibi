//! Offline review of Sujibi's WAV recordings. The decoders run sequentially so
//! the larger Qwen model never needs to coexist with the two smaller models.
#[path = "../asr.rs"]
mod asr;
#[path = "../review.rs"]
mod review;
#[path = "../terms.rs"]
mod terms;
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, time::Instant};
use windows_sys::{Win32::UI::Controls::Dialogs::*, core::w};

type Res<T> = Result<T, String>;

fn pick() -> Res<Option<PathBuf>> {
    let mut buf = vec![0u16; 32768];
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("速記筆")
        .join("錄音");
    let initial: Vec<_> = dir.to_string_lossy().encode_utf16().chain([0]).collect();
    let mut file = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        lpstrFilter: w!("速記筆錄音 (*.wav)\0*.wav\0"),
        lpstrInitialDir: initial.as_ptr(),
        lpstrTitle: w!("選擇要重新辨識的速記筆錄音"),
        Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_EXPLORER,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut file) } == 0 {
        let code = unsafe { CommDlgExtendedError() };
        return if code == 0 {
            Ok(None)
        } else {
            Err(format!("無法開啟選檔視窗（{code}）"))
        };
    }
    let len = buf.iter().position(|x| *x == 0).unwrap_or(buf.len());
    Ok(Some(OsString::from_wide(&buf[..len]).into()))
}

fn review(path: &std::path::Path) -> Res<PathBuf> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("找不到程式目錄。")?.join("models");
    let terms = terms::Glossary::local()?;
    let start = Instant::now();
    let file = review::run(
        path,
        &dir,
        &terms,
        &std::sync::atomic::AtomicBool::new(false),
        |stage| println!("{stage}"),
    )?;
    println!(
        "完成，耗時 {:.0} 秒。\n{}",
        start.elapsed().as_secs_f64(),
        file.display()
    );
    Ok(file)
}

fn main() {
    let arg = std::env::args_os().nth(1);
    let interactive = arg.is_none();
    let input = if let Some(name) = arg {
        Ok(Some(PathBuf::from(name)))
    } else {
        pick()
    };
    let result = input.and_then(|input| input.map(|p| review(&p)).transpose());
    match result {
        Ok(None) => {}
        Ok(Some(file)) => {
            if interactive {
                let _ = std::process::Command::new("explorer.exe")
                    .arg("/select,")
                    .arg(file)
                    .spawn();
            }
        }
        Err(error) => {
            eprintln!("{error}");
            if interactive {
                println!("按 Enter 關閉。");
                let _ = std::io::stdin().read_line(&mut String::new());
            }
            std::process::exit(1);
        }
    }
}
