# 本機台灣華語辨識評測

本機實測中，[SenseVoiceSmall](https://huggingface.co/FunAudioLLM/SenseVoiceSmall) 的 [INT8 版](https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17) 在三個模型、四種設定中得到最低 WER 及 CER。這個結果只代表本次抽樣和參數，不代表所有模型或會議錄音。

## 樣本和方法

在這台 Ryzen 5 3500U 筆電上，從 [Common Voice 19 zh-TW](https://huggingface.co/datasets/JacobLinCool/common_voice_19_0_zh-TW) 的 test 分割 5,013 筆中，依序取索引 floor(i × 5013 / 60)，i 從 0 到 59。60 段來自 60 個不同 client_id，合計 232.704 秒。全數轉為 16 kHz 單聲道 PCM16。資料集標示為 CC0。未使用使用者的麥克風或私人檔案做評測。

比較條件為 sherpa-onnx 2.0.4、CPU、每個辨識器 2 個執行緒。每段各自建立辨識串流。SenseVoice 鎖定中文、開啟 ITN，輸入完整短句。串流模型每次輸入 100 ms，尾端補 800 ms 靜音。這是已知短句邊界的測試，不包括實際錄音的語音活動偵測、重算暫時字幕與繁體顯示。

| 模型設定 | WER 詞錯誤率 | CER 字錯誤率 | 推論秒數 | RTF |
|---|---:|---:|---:|---:|
| SenseVoiceSmall INT8 | **13.27%**（39/294） | **7.44%**（36/484） | 164.81 | 0.708 |
| [Zipformer 中英雙語](https://k2-fsa.github.io/sherpa/onnx/pretrained_models/online-transducer/zipformer-transducer-models.html) INT8 encoder，FP32 decoder、joiner，modified beam search | 21.43%（63/294） | 13.84%（67/484） | 198.33 | 0.852 |
| [串流 Paraformer 中英雙語](https://k2-fsa.github.io/sherpa/onnx/pretrained_models/online-paraformer/paraformer-models.html) INT8，greedy | 32.99%（97/294） | 21.07%（102/484） | 188.05 | 0.808 |
| Zipformer 中英雙語，全 INT8，greedy | 92.18%（271/294） | 61.36%（297/484） | 123.41 | 0.530 |

- 對答案與預測做 NFKC、轉小寫、OpenCC t2s、只保留字母與數字（含漢字）。用 jieba 0.42.1 預設詞典，HMM 關閉。每句各自計算替換、刪除、插入的最少總數，再加總除以參考詞或字總數。中文分詞會改變 WER，統一繁簡會忽略異體字差別。
- 速度數字包括特徵計算與解碼，不含載入模型及音檔讀取。RTF 小於 1 表示這次推論時間短於音訊。部分測試與建置同時執行，CPU 和記憶體負載不同，秒數僅供估算。
- Zipformer 全 INT8 的輸出有明顯重字，因此又測了混合精度和不同解碼的組合。兩項設定同時變動，無法歸因於其中之一。
- 這些是短句朗讀樣本，沒有評估台語、多人重疊、遠距收音和長會議。其他模型、不同參數或更大的樣本可能改變排序。

## 桌面程式實測

以 Rust 程式每 100 ms 餵入 PCM，透過實際 WAV 寫入、背景讀取、Silero VAD、SenseVoice 與 OpenCC s2tw、TXT 寫入流程，替代實體麥克風。以四段樣本調整切段後保留約 0.65 秒前置聲音和 0.9 秒停頓。這四段用於功能回歸，不能視為獨立準確率驗證。

最後一次單獨重播，2 秒靜音沒有產生文字。14.00 秒四句錄音於第 3.15 秒看見第一個暫時結果，最後一句於第 15.32 秒確認，15.41 秒完成。確認四句、繁體字、逐樣本 WAV 一致與文字稿內容。Windows 預設輸入格式查詢成功，沒有實際錄取使用者環境聲音。尚需以現場麥克風確認收音品質。

## 重現評測

以下都在獨立的暫存目錄操作，使用 [tools/benchmark.py](tools/benchmark.py)。Python 3.13，安裝 sherpa-onnx 2.0.4、numpy 2.2.6、scipy 1.18.1、pyarrow 27.0.0、soundfile 0.14.0、jieba 0.42.1、opencc-python-reimplemented 0.1.7。

1. 將資料集的 `data/test-00000-of-00001.parquet` 下載成 `test.parquet`，SHA-256 為 `A217179D33BEB293E291171912D7D68487BC981113BB47F82424BC1F1D50E25F`。
2. 將程式 models 內的 model.int8.onnx 與 tokens.txt 複製到暫存目錄，檔名前加 `sense-`。將 [Paraformer](https://huggingface.co/csukuangfj/sherpa-onnx-streaming-paraformer-bilingual-zh-en) 的 encoder.int8.onnx、decoder.int8.onnx 與 tokens.txt 下載並在檔名前加 `para-`。解開 [Zipformer 模型包](https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-streaming-zipformer-bilingual-zh-en-2023-02-20.tar.bz2)，保留原目錄名。
3. 執行 `python benchmark.py prepare`。接著依序執行 `python benchmark.py sense`、`python benchmark.py para`、`python benchmark.py zip`、`python benchmark.py zip_beam`。
4. 執行 `python benchmark.py score sense para zip zip_beam`。prepare 也會產生桌面程式整合測試需要的 silence.wav 和 speech.wav。
