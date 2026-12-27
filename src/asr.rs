use opencc_fmmseg::OpenCC;
use sherpa_onnx::{
    OfflineRecognizer, OfflineRecognizerConfig, OfflineSenseVoiceModelConfig, SileroVadModelConfig,
    VadModelConfig, VoiceActivityDetector,
};
use std::{path::Path, time::Instant};

type Emit<'a> = dyn FnMut(String, bool) -> Result<(), String> + 'a;

pub struct Engine {
    model: OfflineRecognizer,
    vad: VoiceActivityDetector,
    cc: OpenCC,
    window: Vec<f32>,
    next: usize,
    pending: Vec<f32>,
}

impl Engine {
    pub fn load(dir: &Path) -> Result<Self, String> {
        let file = |name: &str| -> Result<Option<String>, String> {
            let path = dir.join(name);
            if !path.is_file() {
                return Err(format!("缺少 {name}，請重新執行 build.ps1 安裝模型。"));
            }
            Ok(Some(path.to_string_lossy().into_owned()))
        };
        let mut config = OfflineRecognizerConfig::default();
        config.model_config.sense_voice = OfflineSenseVoiceModelConfig {
            model: file("model.int8.onnx")?,
            language: Some("zh".into()),
            use_itn: true,
        };
        config.model_config.tokens = file("tokens.txt")?;
        config.model_config.num_threads = 2;
        config.model_config.provider = Some("cpu".into());
        let vad_config = VadModelConfig {
            silero_vad: SileroVadModelConfig {
                model: file("silero_vad.onnx")?,
                threshold: 0.42,
                min_silence_duration: 0.90,
                min_speech_duration: 0.16,
                window_size: 512,
                max_speech_duration: 9.0,
            },
            sample_rate: 16000,
            num_threads: 1,
            provider: Some("cpu".into()),
            ..Default::default()
        };
        let vad =
            VoiceActivityDetector::create(&vad_config, 30.).ok_or("無法載入語音偵測模型。")?;
        let model = OfflineRecognizer::create(&config).ok_or("無法載入語音辨識模型。")?;
        Ok(Self {
            model,
            vad,
            cc: OpenCC::new(),
            window: Vec::new(),
            next: 24000,
            pending: Vec::new(),
        })
    }

    pub fn reset(&mut self) {
        self.vad.reset();
        self.window.clear();
        self.pending.clear();
        self.next = 24000;
    }

    fn recognize(&self, samples: &[f32]) -> Result<String, String> {
        let stream = self.model.create_stream();
        stream.accept_waveform(16000, samples);
        self.model.decode(&stream);
        let result = stream
            .get_result()
            .ok_or("無法取得辨識結果，請檢查錄音檔。")?;
        Ok(self.cc.s2tw(result.text.trim(), true))
    }

    fn drain(&mut self, emit: &mut Emit) -> Result<(), String> {
        while let Some(segment) = self.vad.front() {
            // Silero trims the quiet consonants around an utterance. Keep the
            // pre-roll and trailing pause in both preview and final decoding.
            let samples = if self.window.len() >= segment.samples().len() {
                &self.window[..]
            } else {
                segment.samples()
            };
            let text = self.recognize(samples)?;
            self.vad.pop();
            self.window.clear();
            self.next = 24000;
            emit(text, true)?;
        }
        Ok(())
    }

    pub fn feed(&mut self, pcm: &[f32], live: bool, emit: &mut Emit) -> Result<(), String> {
        self.pending.extend_from_slice(pcm);
        while self.pending.len() >= 512 {
            let block: Vec<f32> = self.pending.drain(..512).collect();
            self.window.extend_from_slice(&block);
            self.vad.accept_waveform(&block);
            self.drain(emit)?;
            if !self.vad.detected() {
                // Retain pre-roll so previews include the first consonant.
                let discard = self.window.len().saturating_sub(10400);
                self.window.drain(..discard);
            }
        }
        if live && self.vad.detected() && self.window.len() >= self.next {
            let start = Instant::now();
            let draft = self.recognize(&self.window)?;
            let slow = start.elapsed().as_secs_f32() > self.window.len() as f32 / 40000.;
            self.next = if slow {
                usize::MAX
            } else {
                self.window.len() * 2 + 4000
            };
            emit(draft, false)?;
        }
        Ok(())
    }

    pub fn finish(&mut self, emit: &mut Emit) -> Result<(), String> {
        self.feed(&[0.0; 16384], false, emit)?;
        self.vad.flush();
        self.drain(emit)
    }
}
