use opencc_fmmseg::OpenCC;
use sherpa_onnx::{
    OfflineRecognizer, OfflineRecognizerConfig, OfflineSenseVoiceModelConfig, SileroVadModelConfig,
    VadModelConfig, VoiceActivityDetector,
};
use std::sync::Arc;
use std::{path::Path, time::Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    SenseVoice,
    Paraformer,
    Qwen,
}

type Emit<'a> = dyn FnMut(String, bool) -> Result<(), String> + 'a;

pub struct Engine {
    model: Arc<OfflineRecognizer>,
    backend: Backend,
    pub skip: std::collections::VecDeque<bool>,
    vad_config: VadModelConfig,
    quiet: usize,
    vad: VoiceActivityDetector,
    cc: OpenCC,
    window: Vec<f32>,
    next: usize,
    pending: Vec<f32>,
}

impl Engine {
    pub fn load(dir: &Path) -> Result<Self, String> {
        Self::load_with(dir, Backend::SenseVoice)
    }

    pub fn load_with(dir: &Path, backend: Backend) -> Result<Self, String> {
        let file = |name: &str| -> Result<Option<String>, String> {
            let path = dir.join(name);
            if !path.is_file() {
                return Err(format!("缺少 {name}，請執行 build.ps1 -Quality 安裝模型。"));
            }
            Ok(Some(path.to_string_lossy().into_owned()))
        };
        let mut config = OfflineRecognizerConfig::default();
        match backend {
            Backend::SenseVoice => {
                config.model_config.sense_voice = OfflineSenseVoiceModelConfig {
                    model: file("model.int8.onnx")?,
                    language: Some("zh".into()),
                    use_itn: true,
                };
                config.model_config.tokens = file("tokens.txt")?;
            }
            Backend::Paraformer => {
                config.model_config.paraformer.model = file("paraformer/model.int8.onnx")?;
                config.model_config.tokens = file("paraformer/tokens.txt")?;
            }
            Backend::Qwen => {
                let q = &mut config.model_config.qwen3_asr;
                q.conv_frontend = file("qwen/conv_frontend.onnx")?;
                q.encoder = file("qwen/encoder.int8.onnx")?;
                q.decoder = file("qwen/decoder.int8.onnx")?;
                for name in ["vocab.json", "merges.txt", "tokenizer_config.json"] {
                    file(&format!("qwen/tokenizer/{name}"))?;
                }
                q.tokenizer = Some(dir.join("qwen/tokenizer").to_string_lossy().into_owned());
                q.max_new_tokens = 64;
            }
        }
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
        let model = OfflineRecognizer::create(&config).ok_or("無法載入語音辨識模型。")?;
        Self::channel(Arc::new(model), vad_config, backend)
    }

    // Independent sentence boundaries, one shared decoder on the worker thread.
    pub fn second_channel(&self) -> Result<Self, String> {
        Self::channel(self.model.clone(), self.vad_config.clone(), self.backend)
    }

    fn channel(
        model: Arc<OfflineRecognizer>,
        vad_config: VadModelConfig,
        backend: Backend,
    ) -> Result<Self, String> {
        let vad =
            VoiceActivityDetector::create(&vad_config, 30.).ok_or("無法載入語音偵測模型。")?;
        Ok(Self {
            model,
            backend,
            skip: Default::default(),
            vad_config,
            quiet: 0,
            vad,
            cc: OpenCC::new(),
            window: Vec::new(),
            next: 24000,
            pending: Vec::new(),
        })
    }

    pub fn reset(&mut self) {
        self.skip.clear();
        self.quiet = 0;
        self.vad.reset();
        self.window.clear();
        self.pending.clear();
        self.next = 24000;
    }

    fn recognize(&self, samples: &[f32]) -> Result<String, String> {
        let stream = self.model.create_stream();
        if self.backend == Backend::Qwen {
            stream.set_option("language", "Chinese");
        }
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
            // Review replays identical PCM and VAD boundaries. Preserve the
            // segment index even when two earlier decoders already agreed.
            let text = if self.skip.pop_front().unwrap_or(false) {
                String::new()
            } else {
                self.recognize(samples)?
            };
            self.vad.pop();
            self.window.clear();
            self.next = 24000;
            emit(text, true)?;
        }
        Ok(())
    }

    pub fn feed(&mut self, pcm: &[f32], live: bool, emit: &mut Emit) -> Result<(), String> {
        if pcm.iter().all(|&x| x == 0.) {
            self.quiet = self.quiet.saturating_add(pcm.len());
            if self.quiet > 32000 && !self.vad.detected() {
                return Ok(());
            }
        } else {
            self.quiet = 0;
        }
        self.accept(pcm, live, emit)
    }

    fn accept(&mut self, pcm: &[f32], live: bool, emit: &mut Emit) -> Result<(), String> {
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
        self.accept(&[0.0; 16384], false, emit)?;
        self.vad.flush();
        self.drain(emit)
    }
}
