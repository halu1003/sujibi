use crate::{
    asr::Engine,
    mic::Mic,
    playback::{Output, Playback},
};
use std::{
    fs::{self, File},
    io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{self, Sender},
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

pub enum Event {
    Ready,
    Started,
    Paused(bool),
    Level(u32, [f32; 10], bool),
    Text(String, bool),
    Saving,
    Reviewing(String),
    Saved(String, Res<String>),
    Error(String),
}

pub struct Request {
    pub stop: Arc<AtomicBool>,
    pub pause: Arc<AtomicBool>,
    pub cancel_review: Arc<AtomicBool>,
    pub folder: PathBuf,
    pub output: Option<Output>,
    pub replay: Option<PathBuf>,
}

type Res<T> = Result<T, String>;

pub fn worker(model: PathBuf, rx: mpsc::Receiver<Request>, tx: Sender<Event>) {
    work(model, rx, tx, crate::terms::Glossary::local)
}

fn work(
    model: PathBuf,
    rx: mpsc::Receiver<Request>,
    tx: Sender<Event>,
    glossary: impl Fn() -> Res<crate::terms::Glossary>,
) {
    let load = || {
        if std::env::args_os().any(|arg| arg == "--paraformer") {
            Engine::load_with(&model, crate::asr::Backend::Paraformer)
        } else {
            Engine::load(&model)
        }
    };
    let mut engine = match load() {
        Ok(m) => Some(m),
        Err(e) => {
            let _ = tx.send(Event::Error(e));
            return;
        }
    };
    let _ = tx.send(Event::Ready);
    for request in rx {
        let folder = request.folder.clone();
        let cancel = request.cancel_review.clone();
        let result = (|| {
            if engine.is_none() {
                engine = Some(load()?);
            }
            session(engine.as_mut().unwrap(), request, &tx)
        })();
        let _ = tx.send(match result {
            Ok(name) => {
                // Only review after the WAV header and the original TXT have been finalized.
                drop(engine.take());
                let wav = folder.join(&name).with_extension("wav");
                let reviewed = glossary()
                    .and_then(|terms| {
                        crate::review::run(&wav, &model, &terms, &cancel, |progress| {
                            let _ = tx.send(Event::Reviewing(progress));
                        })
                    })
                    .and_then(|file| fs::read_to_string(file).map_err(disk));
                Event::Saved(name, reviewed)
            }
            Err(e) => Event::Error(e),
        });
    }
}

fn disk(e: impl std::fmt::Display) -> String {
    format!("讀寫錄音檔案失敗。請檢查磁碟空間與資料夾權限。\n{e}")
}

fn create_pair(folder: &Path) -> Res<(PathBuf, File, File)> {
    fs::create_dir_all(folder).map_err(disk)?;
    let mut t = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut t) };
    let stamp = format!(
        "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    );
    for i in 0..1000 {
        let name = if i == 0 {
            stamp.clone()
        } else {
            format!("{stamp}-{i}")
        };
        let path = folder.join(name).with_extension("wav");
        let file = match File::create_new(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(disk(e)),
        };
        match File::create_new(path.with_extension("txt")) {
            Ok(txt) => return Ok((path, file, txt)),
            Err(e) => {
                drop(file);
                let _ = fs::remove_file(path);
                if e.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(disk(e));
                }
            }
        }
    }
    Err("無法建立不重複的檔名。".into())
}

pub const SPEC: hound::WavSpec = hound::WavSpec {
    channels: 1,
    sample_rate: 16000,
    bits_per_sample: 16,
    sample_format: hound::SampleFormat::Int,
};

fn session(engine: &mut Engine, req: Request, tx: &Sender<Event>) -> Res<String> {
    let mut mic = if req.replay.is_none() {
        Some(Mic::open()?)
    } else {
        None
    };
    let stereo = req.output.is_some();
    let spec = hound::WavSpec {
        channels: if stereo { 2 } else { 1 },
        ..SPEC
    };
    let mut remote = if stereo {
        Some(engine.second_channel()?)
    } else {
        None
    };
    let (path, wav, mut txt) = create_pair(&req.folder)?;
    let mut out = hound::WavWriter::new(BufWriter::new(wav), spec).map_err(disk)?;
    out.flush().map_err(disk)?;
    let mut input = BufReader::new(File::open(&path).map_err(disk)?);
    // Hound uses a 44-byte PCM header for both mono and stereo at 16 bits.
    input.seek(SeekFrom::Start(44)).map_err(disk)?;
    let available = AtomicU32::new(0);
    // File offsets and pause boundaries travel in capture order, even when
    // recognition lags and the user has already resumed several times.
    enum Progress {
        Written(u32),
        Boundary,
    }
    let (progress, updates) = mpsc::channel();
    let stop = &req.stop;
    let pause = &req.pause;
    engine.reset();
    thread::scope(|scope| -> Res<()> {
        let writer = &mut out;
        let latest = &available;
        let capture = scope.spawn(move || -> Res<()> {
            let out = writer;
            let mut push = |pcm: &[i16], other: Option<&[i16]>| -> Res<()> {
                if out.duration() > (u32::MAX / 2 - 4096) / spec.channels as u32 {
                    return Err("WAV 已接近 4 GB，請開始下一段錄音。".into());
                }
                for (i, &x) in pcm.iter().enumerate() {
                    out.write_sample(x).map_err(disk)?;
                    if let Some(output) = other {
                        out.write_sample(output[i]).map_err(disk)?;
                    }
                }
                out.flush().map_err(disk)?;
                latest.store(out.duration(), Ordering::Release);
                progress
                    .send(Progress::Written(out.duration()))
                    .map_err(|_| "字幕處理已中斷。")?;
                let mut levels = crate::avatar::envelope(pcm);
                let mut system_active = false;
                if let Some(remote) = other {
                    system_active = remote.iter().any(|x| x.unsigned_abs() > 40);
                    for (a, b) in levels.iter_mut().zip(crate::avatar::envelope(remote)) {
                        *a = a.max(b);
                    }
                }
                let _ = tx.send(Event::Level(out.duration(), levels, system_active));
                Ok(())
            };
            let mut replay = req
                .replay
                .as_ref()
                .map(hound::WavReader::open)
                .transpose()
                .map_err(disk)?;
            if let Some(source) = &replay {
                if source.spec() != spec {
                    return Err("測試音檔需為 16 kHz PCM16 且聲道數須相符。".into());
                }
            }
            let mut first = true;
            while !stop.load(Ordering::Acquire) {
                let mut playback = if replay.is_none() {
                    req.output.as_ref().map(Playback::open).transpose()?
                } else {
                    None
                };
                if let Some(p) = &playback {
                    p.start()?;
                }
                let _ = tx.send(if first {
                    Event::Started
                } else {
                    Event::Paused(false)
                });
                first = false;
                if let Some(source) = &mut replay {
                    while !pause.load(Ordering::Acquire) && !stop.load(Ordering::Acquire) {
                        let pcm = source
                            .samples::<i16>()
                            .take(1600 * spec.channels as usize)
                            .collect::<Result<Vec<_>, _>>()
                            .map_err(disk)?;
                        if pcm.is_empty() {
                            return Ok(());
                        }
                        if stereo {
                            let (left, right): (Vec<_>, Vec<_>) =
                                pcm.chunks_exact(2).map(|x| (x[0], x[1])).unzip();
                            push(&left, Some(&right))?;
                        } else {
                            push(&pcm, None)?;
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                } else if let Some(mut source) = mic.take() {
                    source.record(stop, pause, |local| {
                        let system = playback.as_mut().map(|p| p.read(local.len())).transpose()?;
                        push(local, system.as_deref())
                    })?;
                    // Drop closes the device before we acknowledge the pause.
                }
                drop(playback);
                if stop.load(Ordering::Acquire) {
                    break;
                }
                progress
                    .send(Progress::Boundary)
                    .map_err(|_| "字幕處理已中斷。")?;
                let _ = tx.send(Event::Paused(true));
                while pause.load(Ordering::Acquire) && !stop.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(12));
                }
                if stop.load(Ordering::Acquire) {
                    break;
                }
                if replay.is_none() {
                    mic = Some(Mic::open()?);
                }
            }
            Ok(())
        });
        let mut cursor = 0;
        let mut buf = [0u8; 6400];
        let stride = spec.channels as usize * 2;
        let mut publish = |s: String, stable: bool, label: &str| -> Res<()> {
            let s = if s.is_empty() || !stereo {
                s
            } else {
                format!("【{label}】{s}")
            };
            if stable && !s.is_empty() {
                writeln!(txt, "{s}").map_err(disk)?;
            }
            let _ = tx.send(Event::Text(s, stable));
            Ok(())
        };
        let mut process = |data: Option<(&[u8], bool)>| -> Res<()> {
            for (idx, channel) in std::iter::once(&mut *engine)
                .chain(remote.iter_mut())
                .enumerate()
            {
                let mut emit =
                    |s, stable| publish(s, stable, if idx == 0 { "麥克風" } else { "電腦" });
                if let Some((bytes, live)) = data {
                    let off = idx * 2;
                    let pcm: Vec<_> = bytes
                        .chunks_exact(stride)
                        .map(|x| i16::from_le_bytes([x[off], x[off + 1]]) as f32 / 32768.)
                        .collect();
                    channel.feed(&pcm, live, &mut emit)?;
                } else {
                    channel.finish(&mut emit)?;
                    channel.reset();
                }
            }
            Ok(())
        };
        let decode = (|| -> Res<()> {
            let mut pending = false;
            for update in updates {
                let Progress::Written(end) = update else {
                    if pending {
                        process(None)?;
                    }

                    pending = false;
                    continue;
                };
                let n = (end - cursor) as usize;
                if n > buf.len() / stride {
                    return Err("收音區塊大小異常。".into());
                }
                pending = true;
                input.read_exact(&mut buf[..n * stride]).map_err(disk)?;
                cursor += n as u32;
                let live = available.load(Ordering::Acquire).saturating_sub(cursor) <= 3200
                    && !pause.load(Ordering::Acquire)
                    && !stop.load(Ordering::Acquire);
                process(Some((&buf[..n * stride], live)))?;
            }
            let _ = tx.send(Event::Saving);
            if pending {
                process(None)?;
            }
            Ok(())
        })();
        stop.store(true, Ordering::Release);
        let recorded = capture.join().map_err(|_| "收音意外中斷。".to_string())?;
        recorded.and(decode).and(txt.sync_all().map_err(disk))
    })
    .and(out.finalize().map_err(disk))?;
    Ok(path.file_stem().unwrap().to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn files_are_distinct_and_paired() {
        let dir = std::env::temp_dir().join(format!("速記筆測試-{}", std::process::id()));
        let a = create_pair(&dir).unwrap().0;
        let b = create_pair(&dir).unwrap().0;
        assert_ne!(a, b);
        for path in [a, b] {
            fs::remove_file(path.with_extension("txt")).unwrap();
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires the model bundle and two 16 kHz mono WAV fixtures"]
fn real_time_replay() {
    let root = PathBuf::from(std::env::var_os("SUJIBI_FIXTURES").unwrap());
    let folder = root.join("驗證輸出");
    let mut engine = Engine::load(Path::new(&std::env::var_os("SUJIBI_MODELS").unwrap())).unwrap();
    for name in ["silence", "speech"] {
        let path = root.join(format!("{name}.wav"));
        let req = Request {
            cancel_review: Default::default(),
            stop: Arc::new(AtomicBool::new(false)),
            pause: Arc::new(AtomicBool::new(false)),
            folder: folder.clone(),
            output: None,
            replay: Some(path.clone()),
        };
        let (tx, rx) = mpsc::channel();
        let start = std::time::Instant::now();
        let mut shown = Vec::new();
        let mut live = false;
        let result = thread::scope(|scope| {
            let task =
                scope.spawn(move || session(&mut engine, req, &tx).map(|file| (engine, file)));
            let mut saving = false;
            for event in rx {
                match event {
                    Event::Saving => saving = true,
                    Event::Text(text, stable) if !text.is_empty() => {
                        println!(
                            "{:.2}s stable={stable} {text}",
                            start.elapsed().as_secs_f32()
                        );
                        live |= !saving;
                        if stable {
                            shown.push(text);
                        }
                    }
                    _ => (),
                }
            }
            task.join().unwrap().unwrap()
        });
        engine = result.0;
        let base = folder.join(result.1);
        let pcm = |p| {
            hound::WavReader::open(p)
                .unwrap()
                .into_samples::<i16>()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let samples = pcm(path);
        assert_eq!(samples, pcm(base.with_extension("wav")));
        let text = fs::read_to_string(base.with_extension("txt")).unwrap();
        println!(
            "{name} audio={:.2}s elapsed={:.2}s",
            samples.len() as f32 / 16000.,
            start.elapsed().as_secs_f32()
        );
        assert_eq!(text.trim(), shown.join("\n"));
        if name == "silence" {
            assert!(text.is_empty())
        } else {
            assert!(live);
            assert!(text.contains("刷卡"));
            assert!(text.contains("東西"));
            assert!(text.contains("笑"));
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires the model bundle and speech.wav"]
fn pause_resume_then_save_while_paused() {
    let root = PathBuf::from(std::env::var_os("SUJIBI_FIXTURES").unwrap());
    let folder = root.join("中斷測試");
    let mut engine = Engine::load(Path::new(&std::env::var_os("SUJIBI_MODELS").unwrap())).unwrap();
    let path = root.join("speech.wav");
    let stop = Arc::new(AtomicBool::new(false));
    let pause = Arc::new(AtomicBool::new(false));
    let req = Request {
        cancel_review: Default::default(),
        stop: stop.clone(),
        pause: pause.clone(),
        folder: folder.clone(),
        output: None,
        replay: Some(path.clone()),
    };
    let (tx, rx) = mpsc::channel();
    let mut count = 0;
    let mut resumed = false;
    let mut paused = false;
    let mut holds = 0;
    let mut lines = Vec::new();
    let (base, held_count) = thread::scope(|scope| {
        let task = scope.spawn(move || session(&mut engine, req, &tx));
        let mut held_count = 0;
        for event in rx {
            match event {
                Event::Level(n, _, _) => {
                    assert!(!paused, "samples received during pause");
                    assert!(n > count);
                    count = n;
                    if (!resumed && n >= 51200) || (resumed && n >= 112000) {
                        pause.store(true, Ordering::Release);
                    }
                }
                Event::Paused(true) => {
                    paused = true;
                    holds += 1;
                    held_count = count;
                    thread::sleep(Duration::from_millis(480));
                    if resumed {
                        stop.store(true, Ordering::Release)
                    } else {
                        pause.store(false, Ordering::Release)
                    }
                }
                Event::Paused(false) => {
                    assert_eq!(count, held_count);
                    paused = false;
                    resumed = true;
                }
                Event::Text(s, true) if !s.is_empty() => lines.push(s),
                _ => (),
            }
        }
        (folder.join(task.join().unwrap().unwrap()), held_count)
    });
    assert_eq!(holds, 2);
    assert_eq!(count, held_count);
    let pcm = |p| {
        hound::WavReader::open(p)
            .unwrap()
            .into_samples::<i16>()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    let written = pcm(base.with_extension("wav"));
    assert_eq!(written.len(), count as usize);
    assert_eq!(written, pcm(path)[..count as usize]);
    let text = fs::read_to_string(base.with_extension("txt")).unwrap();
    assert_eq!(text.trim(), lines.join("\n"));
    assert_eq!(text.matches("刷卡").count(), 1);
    assert_eq!(text.matches("東西").count(), 1);
    println!(
        "Two pauses, {} samples, saved while paused: {}",
        count, text
    );
}

#[cfg(test)]
#[test]
#[ignore = "needs Common Voice fixture and local ASR models"]
fn split_meeting_tracks() {
    let root = PathBuf::from(std::env::var_os("SUJIBI_FIXTURES").unwrap());
    let folder = root.join("雙聲道測試");
    fs::create_dir_all(&folder).unwrap();
    let models = PathBuf::from(std::env::var_os("SUJIBI_MODELS").unwrap());
    let input = folder.join(format!("stereo-{}.wav", std::process::id()));
    let mut wav = hound::WavWriter::create(
        &input,
        hound::WavSpec {
            channels: 2,
            ..SPEC
        },
    )
    .unwrap();
    let left: Vec<_> = hound::WavReader::open(root.join("0.wav"))
        .unwrap()
        .into_samples::<i16>()
        .map(Result::unwrap)
        .collect();
    let right: Vec<_> = hound::WavReader::open(root.join("20.wav"))
        .unwrap()
        .into_samples::<i16>()
        .map(Result::unwrap)
        .collect();
    // Both people speak at the same time. Each recognizer must retain its own words.
    for i in 0..left.len().max(right.len()) {
        wav.write_sample(*left.get(i).unwrap_or(&0)).unwrap();
        wav.write_sample(*right.get(i).unwrap_or(&0)).unwrap();
    }
    wav.finalize().unwrap();
    let req = Request {
        cancel_review: Default::default(),
        folder: folder.clone(),
        stop: Arc::new(AtomicBool::new(false)),
        pause: Arc::new(AtomicBool::new(false)),
        output: Some(Output::default()),
        replay: Some(input.clone()),
    };
    let (tx, rx) = mpsc::channel();
    let (send, requests) = mpsc::channel();
    send.send(req).unwrap();
    drop(send);
    let handle = thread::spawn(move || {
        work(models, requests, tx, || {
            crate::terms::Glossary::parse("測試卡,刷卡")
        })
    });
    let mut stages = Vec::new();
    let mut active = false;
    let mut saving = false;
    let (name, reviewed) = loop {
        match rx.recv_timeout(Duration::from_secs(180)).unwrap() {
            Event::Saving => saving = true,
            Event::Reviewing(stage) => {
                assert!(saving);
                stages.push(stage);
            }
            Event::Level(_, _, true) => active = true,
            Event::Saved(name, reviewed) => break (name, reviewed.unwrap()),
            Event::Error(msg) => panic!("{msg}"),
            _ => {}
        }
    };
    handle.join().unwrap();
    let path = folder.join(name);
    println!("review: {reviewed} phases: {stages:?}");
    assert!(active);
    for stage in ["1/3", "2/3"] {
        assert!(stages.iter().any(|s| s.starts_with(stage)));
    }
    assert!(reviewed.contains("測試卡") && reviewed.contains("【電腦】"));
    assert_eq!(
        fs::read_to_string(path.with_extension("複核.txt")).unwrap(),
        reviewed
    );
    assert!(
        fs::read_to_string(path.with_extension("核對清單.txt"))
            .unwrap()
            .contains("詞庫調整")
    );
    let text = fs::read_to_string(path.with_extension("txt")).unwrap();
    println!("{text}");
    assert!(
        text.lines()
            .any(|s| s.starts_with("【麥克風】") && s.contains("刷卡"))
    );
    assert!(
        text.lines()
            .any(|s| s.starts_with("【電腦】") && s.contains("東西"))
    );
    assert_eq!(
        fs::read(input).unwrap(),
        fs::read(path.with_extension("wav")).unwrap()
    );
}
