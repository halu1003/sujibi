#![allow(unsafe_op_in_unsafe_fn)]
use crate::session::{self, Event, Request};
use std::{
    cell::RefCell,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

use crate::avatar::{Motion, Portrait};
use windows_sys::Win32::Graphics::Dwm::*;

const ACTION: usize = 101;
const FOLDER: usize = 102;
const TEXT: usize = 103;
const PAUSE: usize = 104;
const THEME: usize = 105;

#[derive(Clone, Copy)]
struct Palette {
    panel: u32,
    paper: u32,
    ink: u32,
    quiet: u32,
    accent: u32,
    active: u32,
    button: u32,
    on_button: u32,
    hover: u32,
    rule: u32,
    red: u32,
    amber: u32,
}
const fn rgb(c: u32) -> u32 {
    ((c & 255) << 16) | (c & 0xff00) | (c >> 16)
}
const NIGHT: Palette = Palette {
    panel: rgb(0x101d2c),
    paper: rgb(0x0a111c),
    ink: rgb(0xecf3fb),
    quiet: rgb(0xa0b4cb),
    accent: rgb(0x6be6d2),
    active: rgb(0x89f4e2),
    button: rgb(0x23354b),
    on_button: rgb(0x0c2e34),
    hover: rgb(0x314761),
    rule: rgb(0x233144),
    red: rgb(0xff8388),
    amber: rgb(0xffcf83),
};
const DAY: Palette = Palette {
    panel: rgb(0xeaf5f4),
    paper: rgb(0xffffff),
    ink: rgb(0x142e38),
    quiet: rgb(0x506873),
    accent: rgb(0x007464),
    active: rgb(0x005d52),
    button: rgb(0xd7e9e8),
    on_button: rgb(0xffffff),
    hover: rgb(0xc4dedd),
    rule: rgb(0xd9e6e8),
    red: rgb(0xb43844),
    amber: rgb(0x985b02),
};
thread_local! {static DARK:std::cell::Cell<bool>=const{std::cell::Cell::new(true)};}
fn palette() -> Palette {
    if DARK.get() { NIGHT } else { DAY }
}
fn theme_file() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap())
        .join("速記筆")
        .join("theme.txt")
}
unsafe fn apply_theme(h: HWND, dark: bool) {
    DARK.set(dark);
    let c = palette();
    let mode = dark as i32;
    DwmSetWindowAttribute(
        h,
        DWMWA_USE_IMMERSIVE_DARK_MODE as _,
        (&mode as *const i32).cast(),
        4,
    );
    DwmSetWindowAttribute(
        h,
        DWMWA_CAPTION_COLOR as _,
        (&c.paper as *const u32).cast(),
        4,
    );
    let button = GetDlgItem(h, THEME as _);
    SetWindowTextW(
        button,
        wide(if dark {
            "切換至淺色模式"
        } else {
            "切換至深色模式"
        })
        .as_ptr(),
    );
    for id in [ACTION, PAUSE, TEXT, FOLDER, THEME] {
        InvalidateRect(GetDlgItem(h, id as _), null(), 1);
    }
    InvalidateRect(h, null(), 1);
}
struct Layout {
    w: i32,
    h: i32,
    left: i32,
    top: i32,
    edge: i32,
    compact: bool,
    pic: RECT,
    btn_width: i32,
    btn_height: i32,
    btn_y: i32,
    folder_width: i32,
}
unsafe fn metrics(hwnd: HWND) -> Layout {
    let mut r = RECT::default();
    GetClientRect(hwnd, &mut r);
    let (w, h) = (r.right, r.bottom);
    let p = |n| dp(hwnd, n);
    let left = (w * 34 / 100).clamp(p(184), p(336));
    let compact = w - left < p(412);
    let edge = if compact { p(16) } else { p(30) };
    let short = h < p(500);
    let top = p(if short { 58 } else { 76 });
    let btn_width = left - p(if left < p(240) { 28 } else { 52 });
    let btn_height = p(if short { 43 } else { 50 });
    let btn_y = h - p(if short { 50 } else { 64 }) - 2 * btn_height - p(10);
    let room = (btn_y - top - p(if short { 78 } else { 98 })).max(p(96));
    let size = (left - p(16)).min(room).min(p(310));
    let x = (left - size) / 2;
    let y = top + (room - size) / 2;
    let pic = rect(x, y, x + size, y + size);
    Layout {
        w,
        h,
        left,
        top,
        edge,
        compact,
        pic,
        btn_width,
        btn_height,
        btn_y,
        folder_width: p(if compact { 44 } else { 145 }),
    }
}
#[derive(PartialEq, Clone, Copy)]
enum Phase {
    Loading,
    Idle,
    Starting,
    Recording,
    Paused,
    Saving,
    Saved,
    Failed,
}
struct View {
    phase: Phase,
    folder: PathBuf,
    commands: Sender<Request>,
    events: Receiver<Event>,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    closing: bool,
    seconds: u32,
    motion: Motion,
    portrait: Portrait,
    committed: String,
    draft: String,
    name: String,
    font: HFONT,
}
thread_local! { static STATE:RefCell<Option<View>>=const {RefCell::new(None)}; }

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}
fn clock(t: u32) -> String {
    format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}

pub fn error(s: &str) {
    unsafe {
        MessageBoxW(null_mut(), wide(s).as_ptr(), w!("速記筆"), MB_ICONERROR);
    }
}

unsafe fn dp(hwnd: HWND, x: i32) -> i32 {
    (x * GetDpiForWindow(hwnd).max(96) as i32 + 48) / 96
}
unsafe fn font(size: i32, weight: i32, face: &str) -> HFONT {
    CreateFontW(
        -size,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        wide(face).as_ptr(),
    )
}
unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    let b = CreateSolidBrush(color);
    FillRect(dc, &r, b);
    DeleteObject(b);
}
unsafe fn rounded(dc: HDC, r: RECT, color: u32, d: i32) {
    let b = CreateSolidBrush(color);
    let old = SelectObject(dc, b);
    let pen = SelectObject(dc, GetStockObject(NULL_PEN));
    RoundRect(dc, r.left, r.top, r.right + 1, r.bottom + 1, d, d);
    SelectObject(dc, pen);
    SelectObject(dc, old);
    DeleteObject(b);
}
unsafe fn label(dc: HDC, mut r: RECT, msg: &str, height: i32, bold: bool, color: u32, align: u32) {
    let face = if msg.contains(':') {
        "Segoe UI"
    } else {
        "Microsoft JhengHei UI"
    };
    let f = font(height, if bold { 700 } else { 400 }, face);
    let prev = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT as _);
    SetTextColor(dc, color);
    DrawTextW(
        dc,
        wide(msg).as_ptr(),
        -1,
        &mut r,
        align | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SelectObject(dc, prev);
    DeleteObject(f);
}
unsafe fn wave(dc: HDC, x: i32, y: i32, width: i32, heights: &[i32], color: u32) {
    for (i, h) in heights.iter().enumerate() {
        let l = x + i as i32 * width;
        rounded(
            dc,
            rect(l, y - h / 2, l + width * 3 / 5, y + (h + 1) / 2),
            color,
            width / 2,
        );
    }
}
unsafe fn glyph(dc: HDC, r: RECT, s: &str, size: i32, color: u32) {
    let f = font(size, 400, "Segoe Fluent Icons");
    let prev = SelectObject(dc, f);
    let mut r = r;
    SetBkMode(dc, TRANSPARENT as _);
    SetTextColor(dc, color);
    DrawTextW(
        dc,
        wide(s).as_ptr(),
        -1,
        &mut r,
        DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX,
    );
    SelectObject(dc, prev);
    DeleteObject(f);
}
unsafe fn draw_button(b: &DRAWITEMSTRUCT) {
    let dc = b.hDC;
    let p = |n| dp(b.hwndItem, n);
    let r = b.rcItem;
    let c = palette();
    let id = b.CtlID as usize;
    let mut buf = [0u16; 64];
    let n = GetWindowTextW(b.hwndItem, buf.as_mut_ptr(), 64);
    let text = String::from_utf16_lossy(&buf[..n as usize]);
    let mut mouse = POINT::default();
    GetCursorPos(&mut mouse);
    ScreenToClient(b.hwndItem, &mut mouse);
    let hot = PtInRect(&r, mouse) != 0 || b.itemState & ODS_SELECTED != 0;
    let enabled = b.itemState & ODS_DISABLED == 0;
    let head = id == FOLDER || id == THEME;
    let stop = text.starts_with("停止");
    let primary = !head && !stop && enabled;
    let color = if head {
        if hot { c.button } else { c.paper }
    } else if primary {
        if hot { c.active } else { c.accent }
    } else if hot && enabled {
        c.hover
    } else {
        c.button
    };
    let fg = if !enabled {
        c.quiet
    } else if primary {
        c.on_button
    } else {
        c.ink
    };
    fill(dc, r, if head { c.paper } else { c.panel });
    rounded(dc, r, color, p(22));
    if head {
        let icon = if id == THEME {
            if DARK.get() { "\u{e706}" } else { "\u{e708}" }
        } else {
            "\u{e8b7}"
        };
        let full = id == FOLDER && r.right > p(70);
        let ic = if full {
            rect(p(9), 0, p(36), r.bottom)
        } else {
            r
        };
        glyph(dc, ic, icon, p(20), if hot { c.accent } else { c.quiet });
        if full {
            label(
                dc,
                rect(p(36), 0, r.right - p(10), r.bottom),
                &text,
                p(15),
                true,
                c.ink,
                DT_CENTER,
            );
        }
    } else {
        let cy = r.bottom / 2;
        let x = r.right / 2 - p(if stop { 60 } else { 52 });
        if enabled {
            if id == PAUSE {
                if text.starts_with("繼續") {
                    let pts = [
                        POINT { x, y: cy - p(8) },
                        POINT {
                            x: x + p(13),
                            y: cy,
                        },
                        POINT { x, y: cy + p(8) },
                    ];
                    let brush = CreateSolidBrush(fg);
                    let old = SelectObject(dc, brush);
                    let pen = SelectObject(dc, GetStockObject(NULL_PEN));
                    Polygon(dc, pts.as_ptr(), 3);
                    SelectObject(dc, pen);
                    SelectObject(dc, old);
                    DeleteObject(brush);
                } else {
                    for dx in [0, p(8)] {
                        rounded(
                            dc,
                            rect(x + dx, cy - p(7), x + dx + p(4), cy + p(7)),
                            fg,
                            p(2),
                        );
                    }
                }
            } else {
                rounded(
                    dc,
                    rect(x, cy - p(7), x + p(14), cy + p(7)),
                    if stop { c.red } else { fg },
                    p(if stop { 4 } else { 14 }),
                );
            }
        }
        label(
            dc,
            rect(if enabled { p(23) } else { 0 }, 0, r.right, r.bottom),
            &text,
            p(17),
            true,
            fg,
            DT_CENTER,
        );
    }
    if b.itemState & ODS_FOCUS != 0 && b.itemState & ODS_NOFOCUSRECT == 0 {
        DrawFocusRect(dc, &rect(p(5), p(5), r.right - p(5), r.bottom - p(5)));
    }
}
impl View {
    fn busy(&self) -> bool {
        matches!(
            self.phase,
            Phase::Starting | Phase::Recording | Phase::Paused | Phase::Saving
        )
    }
    unsafe fn phase(&mut self, hwnd: HWND, phase: Phase) {
        self.phase = phase;
        if phase != Phase::Recording {
            self.motion = Motion::default();
        }
        let button = GetDlgItem(hwnd, ACTION as _);
        let (text, on) = match phase {
            Phase::Loading => ("載入模型中", false),
            Phase::Starting => ("開啟麥克風中", false),
            Phase::Recording | Phase::Paused => ("停止並儲存", true),
            Phase::Saving => ("正在儲存", false),
            Phase::Failed => ("無法錄音", false),
            _ => ("開始錄音", true),
        };
        SetWindowTextW(button, wide(text).as_ptr());
        EnableWindow(button, on as _);
        let pause = GetDlgItem(hwnd, PAUSE as _);
        let active = matches!(phase, Phase::Recording | Phase::Paused);
        SetWindowTextW(
            pause,
            wide(if phase == Phase::Paused {
                "繼續錄音"
            } else {
                "暫停錄音"
            })
            .as_ptr(),
        );
        EnableWindow(pause, active as _);
        ShowWindow(pause, if active { SW_SHOWNA } else { SW_HIDE });
        layout(hwnd);
        InvalidateRect(pause, null(), 0);
        InvalidateRect(button, null(), 0);
        InvalidateRect(hwnd, null(), 0);
    }
    unsafe fn stop(&mut self, hwnd: HWND) {
        self.stop.store(true, Ordering::Release);
        self.phase(hwnd, Phase::Saving);
    }
    unsafe fn action(&mut self, hwnd: HWND) {
        match self.phase {
            Phase::Recording | Phase::Paused => self.stop(hwnd),
            Phase::Saved | Phase::Idle => {
                self.stop = Arc::new(AtomicBool::new(false));
                self.pause = Arc::new(AtomicBool::new(false));
                self.phase(hwnd, Phase::Starting);
                if self
                    .commands
                    .send(Request {
                        stop: self.stop.clone(),
                        pause: self.pause.clone(),
                        folder: self.folder.clone(),
                        replay: None,
                    })
                    .is_err()
                {
                    self.phase(hwnd, Phase::Failed);
                }
            }
            _ => (),
        }
    }
    unsafe fn toggle_pause(&self, hwnd: HWND) {
        if !matches!(self.phase, Phase::Recording | Phase::Paused) {
            return;
        }
        let wanted = self.phase == Phase::Recording;
        if self.pause.swap(wanted, Ordering::AcqRel) == wanted {
            return;
        }
        let button = GetDlgItem(hwnd, PAUSE as _);
        EnableWindow(button, 0);
        SetWindowTextW(
            button,
            wide(if wanted { "暫停中" } else { "開啟中" }).as_ptr(),
        );
    }
    unsafe fn update_text(&self, hwnd: HWND) {
        let edit = GetDlgItem(hwnd, TEXT as _);
        let body = format!("{}{}", self.committed, self.draft);
        let n = body.encode_utf16().count();
        SetWindowTextW(edit, wide(&body).as_ptr());
        ShowWindow(edit, if n > 0 { SW_SHOWNA } else { SW_HIDE });
        SendMessageW(edit, EM_SETSEL, n, n as _);
        SendMessageW(edit, EM_SCROLLCARET, 0, 0);
        InvalidateRect(hwnd, null(), 0);
    }
    unsafe fn poll(&mut self, hwnd: HWND) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Ready => self.phase(hwnd, Phase::Idle),
                Event::Paused(paused) => {
                    if matches!(self.phase, Phase::Recording | Phase::Paused) {
                        self.motion = Motion::default();
                        self.phase(
                            hwnd,
                            if paused {
                                Phase::Paused
                            } else {
                                Phase::Recording
                            },
                        );
                        SetFocus(GetDlgItem(hwnd, PAUSE as _));
                    }
                }
                Event::Started => {
                    self.seconds = 0;
                    self.motion = Motion::default();
                    self.committed.clear();
                    self.draft.clear();
                    self.name.clear();
                    self.update_text(hwnd);
                    if !self.closing {
                        self.phase(hwnd, Phase::Recording)
                    }
                }
                Event::Level(n, v) => {
                    let old = self.seconds;
                    self.seconds = n / 16000;
                    if self.phase == Phase::Recording {
                        self.motion.input(v);
                    }
                    if old != self.seconds {
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
                Event::Text(text, stable) => {
                    self.draft.clear();
                    if stable {
                        if !text.is_empty() {
                            self.committed.push_str(&text);
                            self.committed.push_str("\r\n\r\n");
                            // Keep only the recent window in the edit control. The TXT is complete.
                            if self.committed.len() > 48000 {
                                let pos = self.committed.floor_char_boundary(12000);
                                self.committed.drain(..pos);
                            }
                        }
                    } else {
                        self.draft = text
                    }
                    self.update_text(hwnd);
                }
                Event::Saving => self.phase(hwnd, Phase::Saving),
                Event::Saved(name) => {
                    self.name = name;
                    self.draft.clear();
                    self.update_text(hwnd);
                    self.phase(hwnd, Phase::Saved);
                    if self.closing {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                }
                Event::Error(msg) => {
                    self.closing = false;
                    self.phase(
                        hwnd,
                        if self.phase == Phase::Loading {
                            Phase::Failed
                        } else {
                            Phase::Idle
                        },
                    );
                    MessageBoxW(hwnd, wide(&msg).as_ptr(), w!("速記筆"), MB_ICONERROR);
                }
            }
        }
    }

    unsafe fn paint(&mut self, hwnd: HWND) {
        let mut ps = PAINTSTRUCT::default();
        let dst = BeginPaint(hwnd, &mut ps);
        let m = metrics(hwnd);
        let p = |n| dp(hwnd, n);
        let (w, h, l, top, edge) = (m.w, m.h, m.left, m.top, m.edge);
        if w <= 0 || h <= 0 {
            EndPaint(hwnd, &ps);
            return;
        }
        let c = palette();
        let pic = m.pic;
        let painting_only_face = ps.rcPaint.left >= pic.left
            && ps.rcPaint.right <= pic.right
            && ps.rcPaint.top >= pic.top
            && ps.rcPaint.bottom <= pic.bottom;
        if painting_only_face {
            // The portrait is buffered already. Avoid a full window bitmap on each audio frame.
            self.portrait.draw(
                dst,
                pic.left,
                pic.top,
                pic.right - pic.left,
                DARK.get(),
                &self.motion,
            );
            EndPaint(hwnd, &ps);
            return;
        }
        let dc = CreateCompatibleDC(dst);
        let bmp = CreateCompatibleBitmap(dst, w, h);
        let old = SelectObject(dc, bmp);
        {
            fill(dc, rect(0, 0, l, h), c.panel);
            fill(dc, rect(l, 0, w, h), c.paper);
            fill(dc, rect(l, 0, l + 1, h), c.rule);
            fill(dc, rect(l + edge, top, w - edge, top + 1), c.rule);

            let margin = (l - m.btn_width) / 2;
            wave(
                dc,
                margin + p(1),
                top / 2,
                p(6),
                &[10, 20, 30, 17, 9].map(p),
                c.accent,
            );
            label(
                dc,
                rect(margin + p(42), 0, l, top),
                "速記筆",
                p(22),
                true,
                c.ink,
                DT_LEFT,
            );
            label(
                dc,
                rect(l + edge, 0, w - edge - m.folder_width - p(54), top),
                "即時文字稿",
                p(if m.compact { 17 } else { 20 }),
                true,
                c.ink,
                DT_LEFT,
            );

            let (status, tint) = match self.phase {
                Phase::Idle => ("準備就緒", c.accent),
                Phase::Loading => ("載入模型中", c.quiet),
                Phase::Starting => ("開啟麥克風中", c.quiet),
                Phase::Recording => ("錄音中", c.red),
                Phase::Paused => ("已暫停", c.amber),
                Phase::Saving => ("正在儲存", c.quiet),
                Phase::Saved => ("已儲存 WAV 和 TXT", c.accent),
                Phase::Failed => ("無法載入模型", c.red),
            };
            let clock_y = (pic.bottom + m.btn_y) / 2 - p(18);
            let clock_font = if l < p(224) || h < p(490) {
                p(32)
            } else {
                p(39)
            };
            label(
                dc,
                rect(0, clock_y - p(25), l, clock_y + p(25)),
                &clock(self.seconds),
                clock_font,
                false,
                c.ink,
                DT_CENTER,
            );
            let sy = clock_y + p(if h < p(500) { 29 } else { 36 });
            let show_dot = matches!(self.phase, Phase::Recording | Phase::Paused | Phase::Idle);
            if show_dot {
                let cx = l / 2 - p(if self.phase == Phase::Idle { 37 } else { 29 });
                rounded(
                    dc,
                    rect(cx - p(4), sy - p(4), cx + p(4), sy + p(4)),
                    tint,
                    p(8),
                );
            }
            label(
                dc,
                rect(if show_dot { p(16) } else { 0 }, sy - p(13), l, sy + p(13)),
                status,
                p(15),
                true,
                tint,
                DT_CENTER,
            );
            let bottom = h - p(if h < p(500) { 25 } else { 32 });
            glyph(
                dc,
                rect(l / 2 - p(56), bottom - p(13), l / 2 - p(36), bottom + p(13)),
                "\u{e720}",
                p(16),
                c.quiet,
            );
            label(
                dc,
                rect(p(21), bottom - p(14), l, bottom + p(14)),
                "預設麥克風",
                p(14),
                false,
                c.quiet,
                DT_CENTER,
            );

            let mid = (w + l) / 2;
            let footer = h - p(54);
            if self.committed.is_empty() && self.draft.is_empty() {
                let cy = (top + footer) / 2;
                let y = cy - p(40);
                let bars = [6, 12, 22, 34, 20, 10].map(p);
                wave(dc, mid - p(72), y, p(7), &bars, c.accent);
                wave(
                    dc,
                    mid + p(33),
                    y,
                    p(7),
                    &[10, 20, 34, 22, 12, 6].map(p),
                    c.accent,
                );
                glyph(
                    dc,
                    rect(mid - p(28), y - p(29), mid + p(28), y + p(29)),
                    "\u{e720}",
                    p(38),
                    c.accent,
                );
                let (heading, body) = match self.phase {
                    Phase::Recording => ("正在聆聽", "說話後，這裡會顯示繁體字幕。"),
                    Phase::Paused => ("錄音已暫停", "按「繼續錄音」重新開啟麥克風。"),
                    Phase::Saving => ("正在儲存", "正在處理最後一段錄音。"),
                    Phase::Saved => ("沒有辨識到語音", "音檔已儲存，文字稿是空白的。"),
                    Phase::Failed => ("無法啟動辨識", "請檢查模型檔案，再重新開啟。"),
                    Phase::Loading => ("正在準備離線辨識", "模型載入後即可開始錄音。"),
                    _ => ("準備好就開始吧", "按下「開始錄音」，這裡會顯示字幕。"),
                };
                label(
                    dc,
                    rect(l + p(6), cy, w - p(6), cy + p(37)),
                    heading,
                    p(if m.compact { 20 } else { 24 }),
                    true,
                    c.ink,
                    DT_CENTER,
                );
                label(
                    dc,
                    rect(l + p(5), cy + p(42), w - p(5), cy + p(72)),
                    body,
                    p(if m.compact { 14 } else { 16 }),
                    false,
                    c.quiet,
                    DT_CENTER,
                );
            }
            fill(dc, rect(l + edge, footer, w - edge, footer + 1), c.rule);
            let a = l + edge;
            glyph(
                dc,
                rect(a, footer, a + p(19), h),
                "\u{e72e}",
                p(15),
                c.quiet,
            );
            let local = if !self.name.is_empty() && !m.compact {
                self.name.as_str()
            } else {
                "本機辨識"
            };
            label(
                dc,
                rect(a + p(26), footer, w - edge - p(86), h),
                local,
                p(14),
                false,
                c.quiet,
                DT_LEFT,
            );
            let right = if self.committed.is_empty() && self.draft.is_empty() {
                "繁體中文".into()
            } else {
                format!(
                    "{} 字",
                    self.committed
                        .chars()
                        .chain(self.draft.chars())
                        .filter(|ch| !ch.is_whitespace())
                        .count()
                )
            };
            label(
                dc,
                rect(w - edge - p(90), footer, w - edge, h),
                &right,
                p(14),
                false,
                c.quiet,
                DT_RIGHT,
            );
        }
        if ps.rcPaint.left < pic.right
            && ps.rcPaint.right > pic.left
            && ps.rcPaint.top < pic.bottom
            && ps.rcPaint.bottom > pic.top
        {
            self.portrait.draw(
                dc,
                pic.left,
                pic.top,
                pic.right - pic.left,
                DARK.get(),
                &self.motion,
            );
        }
        let dirty = ps.rcPaint;
        BitBlt(
            dst,
            dirty.left,
            dirty.top,
            dirty.right - dirty.left,
            dirty.bottom - dirty.top,
            dc,
            dirty.left,
            dirty.top,
            SRCCOPY,
        );
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        EndPaint(hwnd, &ps);
    }
}
unsafe fn layout(hwnd: HWND) {
    let m = metrics(hwnd);
    let p = |n| dp(hwnd, n);
    let x = (m.left - m.btn_width) / 2;
    let y = m.btn_y;
    let pause = GetDlgItem(hwnd, PAUSE as _);
    let active =
        IsWindowVisible(pause) != 0 || (GetWindowLongW(pause, GWL_STYLE) as u32 & WS_VISIBLE) != 0;
    MoveWindow(pause, x, y, m.btn_width, m.btn_height, 1);
    let dy = if active {
        m.btn_height + p(10)
    } else {
        (m.btn_height + p(10)) / 2
    };
    MoveWindow(
        GetDlgItem(hwnd, ACTION as _),
        x,
        y + dy,
        m.btn_width,
        m.btn_height,
        1,
    );
    let right = m.w - m.edge;
    MoveWindow(
        GetDlgItem(hwnd, THEME as _),
        right - p(40),
        (m.top - p(40)) / 2,
        p(40),
        p(40),
        1,
    );
    MoveWindow(
        GetDlgItem(hwnd, FOLDER as _),
        right - p(48) - m.folder_width,
        (m.top - p(40)) / 2,
        m.folder_width,
        p(40),
        1,
    );
    MoveWindow(
        GetDlgItem(hwnd, TEXT as _),
        m.left + m.edge,
        m.top + p(23),
        (m.w - m.left - 2 * m.edge).max(1),
        (m.h - m.top - p(92)).max(1),
        1,
    );
    InvalidateRect(hwnd, null(), 0);
}

unsafe extern "system" fn wnd(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_GETMINMAXINFO => {
            (*(lp as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                x: dp(hwnd, 540),
                y: dp(hwnd, 472),
            };
            return 0;
        }
        WM_SIZE => {
            layout(hwnd);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_DRAWITEM => {
            if lp != 0 {
                draw_button(&*(lp as *const DRAWITEMSTRUCT));
            }
            return 1;
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            let dc = wp as HDC;
            SetBkColor(dc, palette().paper);
            SetTextColor(dc, palette().ink);
            SetDCBrushColor(dc, palette().paper);
            return GetStockObject(DC_BRUSH) as _;
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return 0;
        }
        WM_DPICHANGED => {
            let r = *(lp as *const RECT);
            SetWindowPos(
                hwnd,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        WM_COMMAND | WM_TIMER | WM_CLOSE | WM_PAINT => (),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    STATE.with(|cell| {
        let Ok(mut slot) = cell.try_borrow_mut() else {
            if msg == WM_PAINT {
                ValidateRect(hwnd, null());
            }
            return 0;
        };
        let Some(s) = slot.as_mut() else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        match msg {
            WM_COMMAND if wp == ACTION => s.action(hwnd),
            WM_COMMAND if wp == PAUSE => s.toggle_pause(hwnd),
            WM_COMMAND if wp == FOLDER => {
                let result = std::fs::create_dir_all(&s.folder).and_then(|_| {
                    std::process::Command::new("explorer.exe")
                        .arg(&s.folder)
                        .spawn()
                });
                if result.is_err() {
                    error("無法開啟錄音資料夾。")
                }
            }
            WM_TIMER => {
                s.poll(hwnd);
                if s.motion.tick() && IsIconic(hwnd) == 0 {
                    InvalidateRect(hwnd, &metrics(hwnd).pic, 0);
                }
            }
            WM_COMMAND if wp == THEME => {
                let dark = !DARK.get();
                apply_theme(hwnd, dark);
                let file = theme_file();
                if let Err(err) = std::fs::create_dir_all(file.parent().unwrap())
                    .and_then(|_| std::fs::write(file, if dark { "dark" } else { "light" }))
                {
                    error(&format!("這次已切換主題，但無法儲存偏好。\n{err}"));
                }
            }
            WM_PAINT => s.paint(hwnd),
            WM_DPICHANGED => {
                let f = font(dp(hwnd, 23), 400, "Microsoft JhengHei UI");
                SendMessageW(GetDlgItem(hwnd, TEXT as _), WM_SETFONT, f as _, 1);
                DeleteObject(s.font);
                s.font = f;
                layout(hwnd);
            }
            WM_CLOSE => {
                if s.busy() {
                    s.closing = true;
                    s.stop(hwnd)
                } else {
                    DestroyWindow(hwnd);
                }
            }
            _ => (),
        }
        0
    })
}

pub fn run(model: PathBuf, folder: PathBuf) {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let inst = GetModuleHandleW(null());
        let class = w!("SujibiWindow");
        let wc = WNDCLASSW {
            hInstance: inst,
            lpszClassName: class,
            lpfnWndProc: Some(wnd),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let factor = GetDpiForSystem() as i32;
        let width = (934 * factor / 96).min(GetSystemMetrics(SM_CXSCREEN) - 36);
        let height = (646 * factor / 96).min(GetSystemMetrics(SM_CYSCREEN) - 86);
        let h = CreateWindowExW(
            0,
            class,
            w!("速記筆"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            (GetSystemMetrics(SM_CXSCREEN) - width) / 2,
            (GetSystemMetrics(SM_CYSCREEN) - height) / 2,
            width,
            height,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        if h.is_null() {
            error("無法開啟速記筆視窗。");
            return;
        }
        for id in [ACTION, PAUSE, FOLDER, THEME] {
            let title = if id == ACTION {
                w!("載入模型中")
            } else {
                w!("開啟資料夾")
            };
            CreateWindowExW(
                0,
                w!("BUTTON"),
                title,
                WS_VISIBLE | WS_CHILD | WS_TABSTOP | BS_OWNERDRAW as u32,
                0,
                0,
                0,
                0,
                h,
                id as HMENU,
                inst,
                null(),
            );
        }
        let edit = CreateWindowExW(
            0,
            w!("EDIT"),
            null(),
            WS_CHILD | WS_TABSTOP | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32,
            0,
            0,
            0,
            0,
            h,
            TEXT as HMENU,
            inst,
            null(),
        );
        let f = font(dp(h, 23), 400, "Microsoft JhengHei UI");
        SendMessageW(edit, WM_SETFONT, f as _, 1);
        let (commands, requests) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let mut s = View {
            phase: Phase::Loading,
            folder,
            commands,
            events,
            stop: Arc::new(AtomicBool::new(false)),
            pause: Arc::new(AtomicBool::new(false)),
            closing: false,
            seconds: 0,
            motion: Motion::default(),
            portrait: Portrait::new(),
            committed: String::new(),
            draft: String::new(),
            name: String::new(),
            font: f,
        };
        let dark = !matches!(
            std::fs::read_to_string(theme_file()).as_deref(),
            Ok("light")
        );
        apply_theme(h, dark);
        s.phase(h, Phase::Loading);
        STATE.with(|c| *c.borrow_mut() = Some(s));
        layout(h);
        ShowWindow(h, SW_SHOW);
        SetTimer(h, 1, 33, None);
        std::thread::spawn(move || session::worker(model, requests, tx));
        let mut msg = MSG::default();
        let mut hover = null_mut();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_MOUSEWHEEL && IsWindowVisible(edit) != 0 {
                let wheel = (msg.wParam >> 16) as i16;
                SendMessageW(edit, EM_LINESCROLL, 0, -(wheel as isize) * 3 / 120);
                continue;
            }
            if msg.message == WM_KEYDOWN {
                if msg.wParam == VK_TAB as usize {
                    let target =
                        GetNextDlgTabItem(h, GetFocus(), (GetKeyState(VK_SHIFT as i32) < 0) as _);
                    SetFocus(target);
                    continue;
                }
                if msg.wParam == VK_RETURN as usize
                    && msg.lParam & (1 << 30) == 0
                    && GetFocus() != edit
                {
                    let id = if GetFocus() == GetDlgItem(h, THEME as _) {
                        THEME
                    } else if GetFocus() == GetDlgItem(h, PAUSE as _) {
                        PAUSE
                    } else if GetFocus() == GetDlgItem(h, FOLDER as _) {
                        FOLDER
                    } else {
                        ACTION
                    };
                    SendMessageW(h, WM_COMMAND, id, 0);
                    continue;
                }
            }
            if msg.message == WM_MOUSEMOVE && msg.hwnd != hover {
                if !hover.is_null() {
                    InvalidateRect(hover, null(), 0);
                }
                hover = msg.hwnd;
                InvalidateRect(hover, null(), 0);
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        STATE.with(|c| {
            if let Some(s) = c.take() {
                DeleteObject(s.font);
            }
        });
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn elapsed() {
        assert_eq!(super::clock(3662), "01:01:02");
    }
}
