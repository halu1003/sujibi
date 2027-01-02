use crate::{
    asr::{Backend, Engine},
    terms::Glossary,
};
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
};
type Res<T> = Result<T, String>;

fn key(text: &str) -> Vec<char> {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
fn distance(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<_> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (row[j] + 1).min(above + 1).min(prev + usize::from(x != y));
            prev = above;
        }
    }
    row[b.len()]
}

// Pick an entire hypothesis with the smallest total edit distance.
// Prefer Qwen on a tie. Never splice words or generate a summary.
fn choose<'a>(q: &'a str, p: &'a str, s: &'a str) -> &'a str {
    if key(p) == key(s) {
        return s;
    }
    let candidates = [q, p, s];
    let keys = candidates.map(key);
    let qp = distance(&keys[0], &keys[1]);
    let qs = distance(&keys[0], &keys[2]);
    let ps = distance(&keys[1], &keys[2]);
    let totals = [qp + qs, qp + ps, qs + ps];
    let best = (0..3)
        .filter(|&i| !keys[i].is_empty())
        .min_by_key(|&i| totals[i])
        .unwrap_or(0);
    candidates[best]
}

// Score only the transcriptions we actually heard. A word list never supplies
// missing speech. Two independent agreeing decoders keep their consensus.
fn select(terms: &Glossary, q: &str, p: &str, s: &str) -> (String, bool) {
    let raw = choose(q, p, s);
    if terms.count == 0 {
        return (raw.into(), false);
    }
    let [(qc, qh), (pc, ph), (sc, sh)] = [q, p, s].map(|x| terms.apply(x));
    let normal = choose(&qc, &pc, &sc);
    let best = qh.max(ph).max(sh);
    let selected = if key(&pc) == key(&sc) || best == 0 {
        normal
    } else {
        [(&qc, qh), (&pc, ph), (&sc, sh)]
            .into_iter()
            .filter(|(_, hits)| *hits == best)
            .min_by_key(|(text, _)| distance(&key(text), &key(normal)))
            .map_or(normal, |(text, _)| text.as_str())
    };
    (selected.to_owned(), selected != raw)
}

struct Segment {
    end: u32,
    channel: usize,
    text: String,
}
use std::sync::atomic::{AtomicBool, Ordering};
pub const CANCELLED: &str = "已停止複核";
fn check_cancel(cancel: &AtomicBool) -> Res<()> {
    if cancel.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}
fn pass(
    path: &Path,
    dir: &Path,
    model: Backend,
    skip: &[Vec<bool>],
    stage: &str,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(String),
) -> Res<Vec<Segment>> {
    check_cancel(cancel)?;
    progress(format!("{stage}　載入模型中…"));
    let mut wav = hound::WavReader::open(path).map_err(|e| format!("讀取錄音失敗。{e}"))?;
    let spec = wav.spec();
    if spec.sample_rate != 16000
        || !matches!(spec.channels, 1 | 2)
        || spec.bits_per_sample != 16
        || spec.sample_format != hound::SampleFormat::Int
    {
        return Err("請選擇速記筆儲存的 16 kHz、16 位元 PCM 單聲道或雙聲道 WAV。".into());
    }
    let total = wav.duration();
    if total == 0 {
        return Err("錄音沒有音訊。".into());
    }
    let mut channels = vec![if model == Backend::SenseVoice {
        Engine::load(dir)?
    } else {
        Engine::load_with(dir, model)?
    }];
    if spec.channels == 2 {
        channels.push(channels[0].second_channel()?);
    }
    for engine in &mut channels {
        engine.reset()
    }
    for (engine, plan) in channels.iter_mut().zip(skip) {
        engine.skip.extend(plan.iter().copied());
    }
    let mut results = Vec::new();
    let mut pcm = vec![vec![0f32; 1600]; channels.len()];
    let mut samples = wav.samples::<i16>();
    let mut pos = 0;
    let mut last = 0;
    loop {
        check_cancel(cancel)?;
        let size = (total - pos).min(1600) as usize;
        for i in 0..size {
            for data in &mut pcm {
                let x = samples
                    .next()
                    .ok_or("錄音意外中斷。")?
                    .map_err(|e| e.to_string())?;
                data[i] = x as f32 / 32768.;
            }
        }
        pos += size as u32;
        for (channel, engine) in channels.iter_mut().enumerate() {
            let mut emit = |text, stable| {
                if stable {
                    results.push(Segment {
                        end: pos,
                        channel,
                        text,
                    });
                }
                Ok(())
            };
            if size == 0 {
                engine.finish(&mut emit)?
            } else {
                engine.feed(&pcm[channel][..size], false, &mut emit)?
            }
        }
        if size == 0 {
            break;
        }
        let percent = pos as u64 * 100 / total as u64;
        if percent >= last + 5 || percent == 100 {
            progress(format!("{stage}　{percent}%"));
            last = percent;
        }
    }
    Ok(results)
}

fn store(path: &Path, label: &str, text: &str) -> Res<PathBuf> {
    let stem = path.file_stem().ok_or("無法取得檔名。")?.to_string_lossy();
    for i in 0..1000 {
        let suffix = if i == 0 {
            String::new()
        } else {
            format!("-{i}")
        };
        let dst = path.with_file_name(format!("{stem}.{label}{suffix}.txt"));
        let mut file = match File::create_new(&dst) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("無法建立輸出檔。{e}")),
        };
        file.write_all(text.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("寫入失敗，請檢查 {}。{e}", dst.display()))?;
        return Ok(dst);
    }
    Err("同名檔案過多。".into())
}

pub fn run(
    path: &Path,
    dir: &Path,
    terms: &Glossary,
    cancel: &AtomicBool,
    mut progress: impl FnMut(String),
) -> Res<PathBuf> {
    let stereo = hound::WavReader::open(path)
        .map_err(|e| e.to_string())?
        .spec()
        .channels
        == 2;

    let p = pass(
        path,
        dir,
        Backend::Paraformer,
        &[],
        "1/3　Paraformer",
        cancel,
        &mut progress,
    )?;
    if p.is_empty() {
        return Err("未偵測到語音，請確認錄音內容。".into());
    }
    let s = pass(
        path,
        dir,
        Backend::SenseVoice,
        &[],
        "2/3　SenseVoice",
        cancel,
        &mut progress,
    )?;
    let aligned = |other: &[Segment]| {
        p.len() == other.len()
            && p.iter()
                .zip(other)
                .all(|(a, b)| a.end == b.end && a.channel == b.channel)
    };
    if !aligned(&s) {
        return Err("分段位置不一致。請確認錄音已儲存完畢。".into());
    }
    let skip: Vec<_> = p
        .iter()
        .zip(&s)
        .map(|(a, b)| key(&a.text) == key(&b.text))
        .collect();
    let q = if skip.iter().all(|v| *v) {
        None
    } else {
        let mut decisions = [vec![], vec![]];
        for (seg, &agreed) in p.iter().zip(&skip) {
            decisions[seg.channel].push(agreed);
        }
        let third = pass(
            path,
            dir,
            Backend::Qwen,
            &decisions,
            "3/3　Qwen3-ASR",
            cancel,
            &mut progress,
        )?;
        if !aligned(&third) {
            return Err("複核時錄音分段有變化，請重新執行。".into());
        }
        Some(third)
    };
    let mut transcript = String::new();
    let mut notes = String::new();
    for (i, (a, b)) in p.iter().zip(&s).enumerate() {
        check_cancel(cancel)?;
        let third = q.as_ref().map_or("", |x| x[i].text.as_str());
        let (selected, changed) = select(terms, third, &a.text, &b.text);
        let who = if !stereo {
            ""
        } else if a.channel == 0 {
            "【麥克風】"
        } else {
            "【電腦】"
        };
        if !key(&selected).is_empty() {
            transcript.push_str(&format!("{who}{selected}\n"))
        }
        if !skip[i] || changed {
            if changed {
                notes.push_str("詞庫調整，請核對\n");
            }
            let t = a.end / 16000;
            notes.push_str(&format!("片段結束約 {:02}:{:02}:{:02} {who}\n採用　{selected}\nParaformer　{}\nSenseVoice　{}\nQwen3-ASR　{third}\n\n",t/3600,t/60%60,t%60,a.text,b.text));
        }
    }
    if transcript.is_empty() {
        return Err("未辨識到可用的文字。".into());
    }
    check_cancel(cancel)?;
    let file = store(path, "複核", &transcript)?;
    if !notes.is_empty() {
        let list = store(path, "核對清單", &notes)?;
        progress(format!("核對清單已儲存於 {}", list.display()));
    }
    Ok(file)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancel_before_decode_preserves_input() {
        let dir = std::env::temp_dir().join(format!("cancel-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("demo.wav");
        let mut wav = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 16000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        wav.write_sample(12i16).unwrap();
        wav.finalize().unwrap();
        let before = std::fs::read(&path).unwrap();
        let e = run(
            &path,
            &dir,
            &Glossary::default(),
            &AtomicBool::new(true),
            |_| {},
        )
        .unwrap_err();
        assert_eq!(e, CANCELLED);
        assert_eq!(before, std::fs::read(&path).unwrap());
        assert!(!path.with_extension("複核.txt").exists());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn glossary_prefers_attested_name_and_marks_corrections() {
        let g = Glossary::parse("臺北市立景美女中\n晶圓,金元").unwrap();
        let q = "臺北市立景美女中";
        let p = "臺北勢力集美女中";
        let s = "臺北勢力錦美女中。";
        assert_eq!(select(&Glossary::default(), q, p, s).0, p);
        assert_eq!(select(&g, q, p, s), (q.into(), true));
        assert_eq!(select(&g, "", "金元", "金元。"), ("晶圓。".into(), true));
        assert_eq!(
            select(&g, "晶圓", "開會", "開會。"),
            ("開會。".into(), false)
        );
    }
    #[test]
    fn keeps_a_whole_sentence() {
        assert_eq!(choose("", "測試A", "測試a。"), "測試a。");
        assert_eq!(choose("開會", "開會", "開回"), "開會");
        assert_eq!(choose("休息", "開會", "開會。"), "開會。");
        assert_eq!(choose("", "上午開會", "上午開會了"), "上午開會");
        assert_eq!(distance(&key("中英A"), &key("中b")), 2);
    }
    #[test]
    fn preserves_previous_transcript() {
        let folder = std::env::temp_dir().join(format!("review-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let wav = folder.join("sample.wav");
        let a = store(&wav, "複核", "舊").unwrap();
        let b = store(&wav, "複核", "新").unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "舊");
        for f in [a, b] {
            std::fs::remove_file(f).unwrap();
        }
        std::fs::remove_dir(folder).unwrap();
    }
}
