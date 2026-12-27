# 速記筆

Windows 11 x64 專用的 Rust 桌面錄音程式。預設模型在 CPU 上執行，安裝完成後可斷網使用。程式不會主動把錄音或辨識內容送到網路。

![速記筆偵測到聲音後的聆聽畫面](previews/listening.png)

## 在另一台電腦使用

在私人儲存庫的 Releases 下載 `Sujibi-0.2.1-Windows-x64.zip`，先「全部解壓縮」，再開啟 `Windows-x64\速記筆.exe`。保留同一目錄內的 DLL 和 models。整包的 `source` 資料夾含 Rust 原始碼及建置說明。GitHub 的 Source code 壓縮檔只含原始碼，需自行建置。

## 使用

1. 開啟解壓縮後的程式，或本機建置安裝的 `%LOCALAPPDATA%\Sujibi\速記筆.exe`。啟動會先載入模型，這段時間不會開啟麥克風。
2. 按「開始錄音」，等左側計時器下方出現「錄音中」。使用 Windows 預設麥克風。說話一小段後會顯示繁體字幕，暫時結果可能在停頓時修正。
3. 需要中斷時按「暫停錄音」。計時器下方顯示「已暫停」後，麥克風已釋放，計時停止。先前收進的聲音仍可能更新最後一句字幕。暫停期間不寫入聲音，也不補靜音。建議在一句話說完時暫停，從詞語中間切斷容易造成錯字。
4. 按「繼續錄音」從同一份錄音接著錄，或在暫停時直接按「停止並儲存」。錄音或暫停時關閉視窗也會觸發停止與存檔。等到顯示「已儲存 WAV 和 TXT」再取檔。
5. 按「開啟資料夾」取回檔案。每次錄音產生一組同名 WAV 與 TXT，暫停和繼續不另建檔案。

## 會議筆記介面

剛開始錄音時，角色會揮手。偵測到一段明顯聲音後會托著下巴，句子間的停頓仍保持聆聽姿勢。暫停或停止時恢復揮手，繼續錄音後再等下一段聲音。這個反應看音量，無法區分人聲與持續噪音。聆聽姿勢使用依原圖製作的 `assets/listening.png`。

左側是角色、音量環、計時與錄音按鈕，右側是即時繁體文字稿。錄音時，每 10 毫秒計算一次音量。外圈保留約一秒的變化，左右耳尖各自回彈。聲音變小時，耳朵漸漸回到原位，暫停或停止後立即靜止。聲音來自麥克風，環境噪音也可能讓耳朵移動。動畫不依賴字幕是否已經辨識完成。

預設為深色模式，按右上角太陽圖示切到淺色，按月亮圖示返回深色。錄音中也能切換。主題偏好儲存在 %LOCALAPPDATA%\速記筆\theme.txt。角色使用使用者提供的 assets/character-source.png，原圖直接嵌入程式，不依賴暫存資料夾。右側文字稿可用滑鼠滾輪或鍵盤捲動。

先前的三款[互動介面草稿](介面草稿.html)，可在瀏覽器切換不同版面與按鈕狀態。草稿使用預設文字和模擬時間，不會存取麥克風或真的存檔。

檔案存放在 `%LOCALAPPDATA%\速記筆\錄音`。WAV 為 16 kHz 單聲道 PCM16，約每小時 115 MB。TXT 是 UTF-8 純文字，每個確認的語音片段一行。長時間錄音時視窗只保留近期字幕，完整內容以 TXT 為準。沒有偵測到語音時 TXT 為空白。單檔接近 WAV 的 4 GB 上限時會停止並提示。

## 注意事項

- 本機辨識仍會有錯字，請對照音檔確認人名、數字和會議決議。多人重疊說話、較遠的聲音、強烈環境噪音都可能使字幕漏字。此版沒有分辨說話者或錄製電腦內部播放音訊的功能。
- 若沒有音量變化，請確認 Windows「系統 → 音效 → 輸入」與「隱私權與安全性 → 麥克風」中的桌面應用程式權限。CPU 忙碌時字幕可能落後，停止後程式會處理剩餘的音訊。
- 檔案未加密。避免將錄音資料夾加入雲端同步。錄製會議前請告知參與者。

## 建置與測試

需要 PowerShell 7、Rust stable x86_64-pc-windows-msvc、Visual C++ Build Tools 和 Windows SDK。這台電腦已在 `%LOCALAPPDATA%\SujibiBuild` 設置專案用 Rust，沒有更改全域 PATH。關閉使用中的速記筆再執行。

```powershell
pwsh -File .\build.ps1
```

腳本驗證模型與原生程式庫 SHA-256、建置 Release、執行基本測試並安裝到本機。完整資料夾需一併保留，包含程式、DLL、models。可用 `-Destination` 指定其他安裝目錄。測試版的程式庫也要放在測試執行檔旁，避免誤載 Windows 內建的舊版 ONNX Runtime。

執行 [評測步驟](BENCHMARK.md) 的 prepare 後，使用 `pwsh -File .\build.ps1 -Fixtures <測試音檔目錄>` 驗證靜音、即時字幕、繁體轉換、尾句和 WAV 逐樣本一致性。這個測試用公開語料模擬收音，不會存取麥克風。Python 只用來準備評測資料及比較模型，桌面程式不依賴 Python。

## 模型與元件

- 語音辨識採用 [FunAudioLLM 團隊的 SenseVoiceSmall](https://huggingface.co/FunAudioLLM/SenseVoiceSmall) 與 [csukuangfj 的 ONNX INT8 轉換](https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17)。模型依原作者 FunASR Model License v1.1 及其說明使用。
- [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) 與 [ONNX Runtime](https://github.com/microsoft/onnxruntime) 提供 CPU 推論。[Silero VAD](https://github.com/snakers4/silero-vad) 偵測說話與停頓。[OpenCC FMMSEG](https://github.com/laisuk/OpenCC-FMMSEG) 將辨識結果轉成台灣繁體字形。
- [開發項目清單](PLAN.md) 和 [模型評測報告](BENCHMARK.md) 記錄選型和限制。
