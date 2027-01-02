//! Run the same 60 recordings through both input paths. No microphone access.
#[path = "../src/asr.rs"]
mod asr;

use asr::{Backend, Engine};
use std::{env, fs::File, io::Write, path::PathBuf};

fn decode(engine: &mut Engine, audio: &[i16]) -> String {
    engine.reset();
    let mut result = String::new();
    let mut emit = |text: String, stable: bool| {
        if stable {
            result.push_str(&text);
        }
        Ok(())
    };
    for chunk in audio.chunks(1600) {
        let pcm: Vec<_> = chunk.iter().map(|&s| s as f32 / 32768.).collect();
        engine.feed(&pcm, false, &mut emit).unwrap();
    }
    engine.finish(&mut emit).unwrap();
    result
}

fn main() {
    let root = PathBuf::from(env::var_os("SUJIBI_FIXTURES").expect("set SUJIBI_FIXTURES"));
    let models = PathBuf::from(env::var_os("SUJIBI_MODELS").expect("set SUJIBI_MODELS"));
    let mut args = env::args().skip(1);
    let backend = args.next().unwrap_or_else(|| "sense".to_owned());
    let count = args
        .next()
        .map(|s| s.parse::<usize>().unwrap())
        .unwrap_or(60);
    let mut mic = match backend.as_str() {
        "sense" => Engine::load(&models),
        "paraformer" => Engine::load_with(&models, Backend::Paraformer),
        "qwen" => Engine::load_with(&models, Backend::Qwen),
        _ => panic!("expected sense, paraformer or qwen"),
    }
    .unwrap();
    let prefix = if backend == "sense" {
        String::new()
    } else {
        format!("{backend}-")
    };
    let mut system = mic.second_channel().unwrap();
    let [mut clean, mut noisy, mut before, mut after] = ["clean", "noisy", "mic-only", "headset"]
        .map(|name| File::create(root.join(format!("eval-{prefix}{name}.hyp"))).unwrap());
    for i in 0..count {
        let samples: Vec<i16> = hound::WavReader::open(root.join(format!("{i}.wav")))
            .unwrap()
            .into_samples()
            .map(Result::unwrap)
            .collect();
        let rms = (samples.iter().map(|&s| (s as f64).powi(2)).sum::<f64>() / samples.len() as f64)
            .sqrt();
        let mut seed = 1000 + i as u32;
        // Deterministic uniform background at nominal 5 dB SNR.
        let noise: Vec<_> = samples
            .iter()
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                ((seed as f64 / 2147483648.0 - 1.) * 3f64.sqrt() * rms * 10f64.powf(-5. / 20.))
                    as i16
            })
            .collect();
        let local: Vec<_> = samples
            .iter()
            .zip(&noise)
            .map(|(x, n)| x.saturating_add(*n))
            .collect();
        let local_text = decode(&mut mic, &local);
        let remote_text = decode(&mut system, &samples);
        writeln!(clean, "{remote_text}").unwrap();
        writeln!(noisy, "{local_text}").unwrap();
        if i % 3 == 0 {
            writeln!(before, "{local_text}").unwrap();
            writeln!(after, "{local_text}").unwrap();
        } else {
            let background = decode(&mut mic, &noise);
            writeln!(before, "{background}").unwrap();
            writeln!(after, "{background}{remote_text}").unwrap();
        }
    }
}
