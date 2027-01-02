# 本機台灣華語辨識評測

## 0.5.0 自動複核與詞庫驗證

以公開語料重播雙聲道錄音，經錄音工作執行緒完成 WAV 和原稿，再觸發複核。測試檢查 WAV 逐樣本不變、原稿保留兩個來源、別名只在複核稿被取代、核對清單記錄詞庫調整。

另以六句公開台灣華語組成的雙聲道 WAV 做專名測試。Paraformer 輸出「臺北勢力集美女中」，SenseVoice 輸出「臺北勢力錦美女中。」，Qwen3-ASR 輸出「臺北市立景美女中。」。空詞庫採用第一個結果。加入「臺北市立景美女中」一行後，重跑採用第三個結果。這項測試事先知道正名，只驗證功能，不作為獨立 WER 評測。尚無公司詞庫與帶人工對照稿的會議錄音可量測實際改善幅度。

## 0.4.0 低品質音訊與離線複核

採用下方 0.3.0 同一批 60 句台灣華語、同一種 5 dB 加噪方式及詞字正規化。使用兩個 CPU 執行緒，以 100 ms 為單位餵入錄音，保留 VAD 和繁體轉換，計最終字幕。耗時不含載入模型及即時字幕的重複解碼。記憶體為本機測試行程的峰值工作集，硬體負載與分頁會影響數值。

| 方案 | 加噪 WER | 加噪 CER | 232.70 秒音訊推論時間 | 峰值工作集 |
|---|---:|---:|---:|---:|
| 原版 SenseVoiceSmall | 29.59%（87/294） | 16.94% | 沿用前次結果 | 348 MiB（第二批） |
| SenseVoice 介面的 Fun-ASR-Nano 輕量版 | 37.41%（110/294） | 19.21% | 78.50 秒 | 403 MiB |
| [離線 Paraformer 2023-09-14](https://k2-fsa.github.io/sherpa/onnx/pretrained_models/offline-paraformer/paraformer-models.html) | 23.13%（68/294） | 13.64% | 84.14 秒 | 339 MiB |
| [Qwen3-ASR 0.6B INT8](https://github.com/k2-fsa/sherpa/blob/master/docs/source/onnx/qwen3-asr/pretrained.rst) | 22.11%（65/294） | 15.91% | 315.26 秒 | 1316 MiB |
| 三模型逐句複核（重放候選文字） | 21.77%（64/294） | 13.43% | 依分歧比例而異 | 依序載入 |

即時版選擇離線 Paraformer，清晰語料的 WER 為 13.27%（原版 14.29%）。Qwen3-ASR 只在離線複核時使用，載入約 20 秒。另測降低播放速率至 92% 得到 30.61% WER。DPDFNet2 前 20 句加噪結果為 36%，原版同 20 句為 27%，未採用。

第二批使用 [tools/holdout.py](tools/holdout.py) 從同一公開測試集另選 30 位未參與第一批的說話者。套用 250–3400 Hz 帶通、40、91、144 ms 的延遲回音，再加同等強度的雜訊。原版、Paraformer、Qwen3-ASR、三模型複核的 WER 依序為 24.67%、24.00%、22.67%、22.67%，CER 依序為 17.01%、19.09%、15.77%、16.60%。在此條件下單用 Paraformer 的字錯誤率反而變高。兩批皆為模擬，未取得真實會議的人工對照稿。

三模型測試以每句最終輸出做字元編輯距離比較，忽略大小寫與標點，選取距離總和最小的候選句，同分優先 Qwen3-ASR。這是對短句候選文字的重放估算，長會議由 VAD 自動切段，實際結果會不同。另以三組雙方同時發言的測試檔驗證完整程式和輸出。原版 87 個詞錯誤的十分之一上限是 8 個，目前最佳估算 64 個，尚未達成十倍目標。

重現單模型評測時，以 `-Quality` 建置，依下方 0.3.0 的說明建置範例。執行 `meeting_wer.exe paraformer 60` 或 `meeting_wer.exe qwen 60`，再以 `python benchmark.py score eval-paraformer-noisy eval-qwen-noisy` 計分。第二批先在有 test.parquet 的語料目錄執行 holdout.py，把 SUJIBI_FIXTURES 和計分目錄切至 holdout，筆數參數改成 30。

## 0.3.0 耳機會議本機試用版

沿用下方的 60 句台灣華語、294 詞與 484 字。改用桌面程式的 Rust 辨識流程，含 Silero VAD、停頓補齊、SenseVoice、繁體轉換。逐句送入 100 ms PCM，只計最終字幕，排除音源標籤。和下方直接解碼已知完整句子的 13.27% 不同。

| 模擬條件 | 舊版 WER | 試用版 WER | 舊版 CER | 試用版 CER |
|---|---:|---:|---:|---:|
| 耳機會議，20 句本機與 40 句遠端 | 72.11% (212) | 14.97% (44) | 69.83% (338) | 8.47% (41) |
| 清晰單一聲源 | 14.29% (42) | 14.29% (42) | 7.64% (37) | 7.64% (37) |
| 單一聲源，加入約 5 dB SNR 的均勻白雜訊 | 29.59% (87) | 29.59% (87) | 16.94% (82) | 16.94% (82) |

括號為編輯錯誤數。單一聲源沿用舊版非靜音處理與結果。模擬耳機時，每三句中第一句為本機人聲加噪，其餘兩句的麥克風只收背景雜訊，電腦播放原語音。舊版只取得麥克風，遠端 40 句全部漏錄。試用版對兩條聲道各自分段，60 句都有文字，少了 168 個詞錯誤。改善主要來自輸入完整性。十倍目標需降至 7.21% 以下，本次尚未達成。

相同加噪短句另測 GTCRN、溫和頻譜抑制、將尾端數位靜音縮至 100 ms，WER 分別為 41.84%、30.27%、29.93%。三個實驗均未納入試用版。這批資料用於選擇方案，不能代替獨立會議驗收。公開朗讀語料未涵蓋實際耳機、會議壓縮、專有名詞或同一遠端多人重疊。另以同時輸入兩句不同台灣華語的測試檢查來源標籤與 WAV 雙聲道完整性。

重現時先按下方步驟準備 0.wav 至 59.wav、refs.json，設定 SUJIBI_FIXTURES 為語料目錄、SUJIBI_MODELS 為模型目錄。用 build.ps1 建置後執行 `cargo build --release --example meeting_wer --config "$env:LOCALAPPDATA\SujibiBuild\link.toml"`，把程式旁的四個 DLL 複製到範例執行檔旁，執行 meeting_wer.exe。切換到語料目錄，執行更新版 `python benchmark.py score eval-clean eval-noisy eval-mic-only eval-headset`。範例共用相同音訊的辨識結果以減少推論時間。

## 原始模型評估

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
