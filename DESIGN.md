---
name: 速記筆
description: Windows 本機錄音與即時繁體文字稿
colors:
  night-panel: "#101d2c"
  night-paper: "#0a111c"
  night-ink: "#ecf3fb"
  night-quiet: "#a0b4cb"
  night-accent: "#6be6d2"
  night-active: "#89f4e2"
  night-button: "#23354b"
  night-on-button: "#0c2e34"
  night-hover: "#314761"
  night-rule: "#233144"
  night-red: "#ff8388"
  night-amber: "#ffcf83"
  night-portrait: "#184545"
  night-ring-start: "#68efcd"
  night-ring-end: "#519afc"
  day-panel: "#eaf5f4"
  day-paper: "#ffffff"
  day-ink: "#142e38"
  day-quiet: "#506873"
  day-accent: "#007464"
  day-active: "#005d52"
  day-button: "#d7e9e8"
  day-on-button: "#ffffff"
  day-hover: "#c4dedd"
  day-rule: "#d9e6e8"
  day-red: "#b43844"
  day-amber: "#985b02"
  day-portrait: "#c7eae6"
  day-ring-start: "#007865"
  day-ring-end: "#285cb7"
typography:
  clock:
    fontFamily: "Segoe UI"
    fontSize: "39px"
    fontWeight: 400
  headline:
    fontFamily: "Microsoft JhengHei UI"
    fontSize: "24px"
    fontWeight: 700
  body:
    fontFamily: "Microsoft JhengHei UI"
    fontSize: "23px"
    fontWeight: 400
  title:
    fontFamily: "Microsoft JhengHei UI"
    fontSize: "22px"
    fontWeight: 700
  section:
    fontFamily: "Microsoft JhengHei UI"
    fontSize: "20px"
    fontWeight: 700
  action:
    fontFamily: "Microsoft JhengHei UI"
    fontSize: "17px"
    fontWeight: 700
  detail:
    fontFamily: "Microsoft JhengHei UI"
    fontSize: "16px"
    fontWeight: 400
  label:
    fontFamily: "Microsoft JhengHei UI"
    fontSize: "15px"
    fontWeight: 700
  small:
    fontFamily: "Microsoft JhengHei UI"
    fontSize: "14px"
    fontWeight: 400
rounded:
  button: "11px"
spacing:
  panel: "26px"
  panel-compact: "14px"
  transcript: "30px"
  transcript-compact: "16px"
  control-gap: "10px"
  focus-inset: "5px"
components:
  night-record:
    backgroundColor: "{colors.night-accent}"
    textColor: "{colors.night-on-button}"
    typography: "{typography.action}"
    rounded: "{rounded.button}"
    height: "50px"
  night-pause:
    backgroundColor: "{colors.night-accent}"
    textColor: "{colors.night-on-button}"
    typography: "{typography.action}"
    rounded: "{rounded.button}"
    height: "50px"
  night-resume:
    backgroundColor: "{colors.night-accent}"
    textColor: "{colors.night-on-button}"
    typography: "{typography.action}"
    rounded: "{rounded.button}"
    height: "50px"
  night-stop:
    backgroundColor: "{colors.night-button}"
    textColor: "{colors.night-ink}"
    typography: "{typography.action}"
    rounded: "{rounded.button}"
    height: "50px"
  night-disabled:
    backgroundColor: "{colors.night-button}"
    textColor: "{colors.night-quiet}"
    typography: "{typography.action}"
    rounded: "{rounded.button}"
    height: "50px"
  night-folder:
    backgroundColor: "{colors.night-paper}"
    textColor: "{colors.night-ink}"
    typography: "{typography.label}"
    rounded: "{rounded.button}"
    height: "40px"
    width: "145px"
  night-theme:
    backgroundColor: "{colors.night-paper}"
    textColor: "{colors.night-quiet}"
    rounded: "{rounded.button}"
    height: "40px"
    width: "40px"
  night-clock:
    backgroundColor: "{colors.night-panel}"
    textColor: "{colors.night-ink}"
    typography: "{typography.clock}"
  night-captions:
    backgroundColor: "{colors.night-paper}"
    textColor: "{colors.night-ink}"
    typography: "{typography.body}"
  day-record:
    backgroundColor: "{colors.day-accent}"
    textColor: "{colors.day-on-button}"
    typography: "{typography.action}"
    rounded: "{rounded.button}"
    height: "50px"
  day-pause:
    backgroundColor: "{colors.day-accent}"
    textColor: "{colors.day-on-button}"
    typography: "{typography.action}"
    rounded: "{rounded.button}"
    height: "50px"
  day-resume:
    backgroundColor: "{colors.day-accent}"
    textColor: "{colors.day-on-button}"
    typography: "{typography.action}"
    rounded: "{rounded.button}"
    height: "50px"
  day-stop:
    backgroundColor: "{colors.day-button}"
    textColor: "{colors.day-ink}"
    typography: "{typography.action}"
    rounded: "{rounded.button}"
    height: "50px"
  day-disabled:
    backgroundColor: "{colors.day-button}"
    textColor: "{colors.day-quiet}"
    typography: "{typography.action}"
    rounded: "{rounded.button}"
    height: "50px"
  day-folder:
    backgroundColor: "{colors.day-paper}"
    textColor: "{colors.day-ink}"
    typography: "{typography.label}"
    rounded: "{rounded.button}"
    height: "40px"
    width: "145px"
  day-theme:
    backgroundColor: "{colors.day-paper}"
    textColor: "{colors.day-quiet}"
    rounded: "{rounded.button}"
    height: "40px"
    width: "40px"
  day-clock:
    backgroundColor: "{colors.day-panel}"
    textColor: "{colors.day-ink}"
    typography: "{typography.clock}"
  day-captions:
    backgroundColor: "{colors.day-paper}"
    textColor: "{colors.day-ink}"
    typography: "{typography.body}"
---

# 速記筆設計系統

## Overview

**左側錄音，右側讀稿**

左欄集中顯示角色頭像、錄音時間、狀態與控制按鈕。右欄保留完整的閱讀空間，頂端可開啟資料夾和切換主題。

- 深色為預設，淺色沿用相同配置。
- 角色雙耳和外環跟隨收音強弱變化。

## Colors

深色採藏藍面板與深藍黑稿面，淺色採薄荷色面板與白色稿面。青綠用於波形和主要操作。程式會記住上次選擇的主題。

**狀態提示**　準備就緒用青綠，錄音中用紅色，已暫停用琥珀色。三種狀態都在計時器下方顯示同色圓點與文字。

## Typography

中文使用微軟正黑體 UI。文字稿採一般字重，標題、狀態及錄音按鈕加粗。計時器採 Segoe UI 一般字重，顯示時、分、秒。

## Layout

尺寸以 96 DPI 為基準。視窗預設 934 × 646，最小 540 × 472。左欄占內容寬度的 34%，限制在 184 到 336 之間。右欄頁尾固定高 54。

- 左欄寬度小於 240 時，縮小按鈕兩側留白。左欄窄於 224 或內容高度低於 490 時，計時器縮為 32 px。
- 右欄窄於 412 時，資料夾只顯示圖示，頁尾省略檔名。欄標題、空白狀態標題與說明分別縮為 17、20、14 px。
- 內容高度低於 500 時，頂列由 76 縮至 58，錄音按鈕高度降至 43。

## Elevation & Depth

兩欄以底色和細線分隔。右欄頂列與頁尾各有一條內縮的分隔線，視窗內不加陰影。

## Shapes

圓角按鈕以實心圓、雙直條、向右三角形和紅色方塊分別表示開始、暫停、繼續及停止。角色耳尖伸出圓框，青綠到藍色的短柱環繞頭像。

## Components

- **角色**　取自使用者提供的 `assets/character-source.png`。錄音時，100 根音量柱呈現最近約一秒的聲音強弱。兩耳隨音量抬起、回彈，臉部與手保持穩定。暫停或停止後恢復靜止。
- **錄音控制**　待機顯示「開始錄音」。錄音後，上方按鈕切換「暫停錄音」與「繼續錄音」，下方固定為「停止並儲存」。處理中的按鈕停用並顯示進度。滑鼠移入時改變底色，鍵盤焦點框內縮。
- **文字稿**　無文字時，麥克風與左右波形搭配當前狀態提示。有文字時，顯示可捲動的唯讀字幕，自動跟到最新一段。頁尾左側顯示「本機辨識」或已儲存的檔名，右側從「繁體中文」切換為畫面上的非空白字數。
- **主題切換**　右上角的太陽切換至淺色，月亮切換至深色。視窗標題列同步換色。

## Do's and Don'ts

- 縮小視窗時保留兩欄與文字稿字級。
- 暫停時保留已辨識的文字與停止儲存操作。
- 不要把停止和儲存拆成兩個步驟。
- 不要在待機或暫停時模擬收音動態。
