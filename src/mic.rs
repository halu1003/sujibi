//! Windows wave mapper negotiates PCM conversion for the default capture device.
use std::{
    ptr,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::Media::Audio::*;

const SAMPLES: usize = 1600;
const SIZE: u32 = size_of::<WAVEHDR>() as u32;

struct Buffer {
    header: WAVEHDR,
    pcm: [i16; SAMPLES],
}

pub struct Mic {
    handle: HWAVEIN,
    buffers: Box<[Buffer]>,
    prepared: usize,
}
// WinMM is opened without a callback or thread affinity. Only one thread
// uses the handle at a time, and moving the box does not move the headers.
unsafe impl Send for Mic {}

fn check(code: u32) -> Result<(), String> {
    if code == 0 {
        return Ok(());
    }
    let mut msg = [0; 256];
    unsafe {
        waveInGetErrorTextW(code, msg.as_mut_ptr(), msg.len() as u32);
    }
    let reason = String::from_utf16_lossy(&msg)
        .trim_end_matches('\0')
        .to_string();
    Err(format!(
        "無法使用麥克風。請檢查預設輸入裝置與麥克風權限。\n{reason} ({code})"
    ))
}

impl Mic {
    pub fn open() -> Result<Self, String> {
        let pcm = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 1,
            nSamplesPerSec: 16000,
            nAvgBytesPerSec: 32000,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let buffers = (0..30)
            .map(|_| Buffer {
                header: WAVEHDR::default(),
                pcm: [0; SAMPLES],
            })
            .collect();
        let mut mic = Self {
            handle: ptr::null_mut(),
            buffers,
            prepared: 0,
        };
        // Headers and sample data stay in the same boxed allocation until waveInReset.
        unsafe {
            check(waveInOpen(&mut mic.handle, u32::MAX, &pcm, 0, 0, 0))?;
            for buf in mic.buffers.iter_mut() {
                buf.header.lpData = buf.pcm.as_mut_ptr().cast();
                buf.header.dwBufferLength = (SAMPLES * 2) as u32;
                check(waveInPrepareHeader(mic.handle, &mut buf.header, SIZE))?;
                mic.prepared += 1;
                check(waveInAddBuffer(mic.handle, &mut buf.header, SIZE))?;
            }
        }
        Ok(mic)
    }

    pub fn record(
        &mut self,
        stop: &AtomicBool,
        pause: &AtomicBool,
        mut write: impl FnMut(&[i16]) -> Result<(), String>,
    ) -> Result<(), String> {
        unsafe {
            check(waveInStart(self.handle))?;
        }
        let mut next = 0;
        let mut last = Instant::now();
        loop {
            if stop.load(Ordering::Acquire) || pause.load(Ordering::Acquire) {
                // Reset returns all outstanding headers, including the partially filled one.
                unsafe {
                    check(waveInReset(self.handle))?;
                }
                for i in 0..self.buffers.len() {
                    let b = &self.buffers[(next + i) % self.buffers.len()];
                    let n = b.header.dwBytesRecorded as usize / 2;
                    if n > 0 {
                        write(&b.pcm[..n])?;
                    }
                }
                return Ok(());
            }
            let b = &mut self.buffers[next];
            // WHDR_DONE is written by WinMM. The driver owns the PCM until then.
            let done = unsafe { ptr::read_volatile(&raw const b.header.dwFlags) & 1 != 0 };
            if !done {
                if last.elapsed() > Duration::from_secs(5) {
                    return Err("麥克風已中斷。請重新連接後再試。".into());
                }
                thread::sleep(Duration::from_millis(12));
                continue;
            }
            last = Instant::now();
            let n = b.header.dwBytesRecorded as usize / 2;
            write(&b.pcm[..n])?;
            b.header.dwBytesRecorded = 0;
            unsafe {
                check(waveInAddBuffer(self.handle, &mut b.header, SIZE))?;
            }
            next = (next + 1) % self.buffers.len();
        }
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        if self.handle.is_null() {
            return;
        }
        unsafe {
            waveInReset(self.handle);
            for b in self.buffers.iter_mut().take(self.prepared) {
                waveInUnprepareHeader(self.handle, &mut b.header, SIZE);
            }
            waveInClose(self.handle);
        }
    }
}
