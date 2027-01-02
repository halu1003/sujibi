//! WASAPI playback recording. All COM objects stay on the thread which opens them.
use std::{collections::VecDeque, ptr};
use windows::{
    Win32::{Media::Audio::*, System::Com::*, UI::Shell::PropertiesSystem::PROPERTYKEY},
    core::{GUID, HSTRING, Result as WinResult},
};

#[derive(Clone, Default, Debug)]
pub struct Output {
    id: Option<String>,
    pub name: String,
}

struct Apartment;
impl Apartment {
    fn enter() -> WinResult<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn enumerator() -> WinResult<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

pub fn outputs() -> WinResult<Vec<Output>> {
    let _com = Apartment::enter()?;
    unsafe {
        let list = enumerator()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut devices = Vec::new();
        let key = PROPERTYKEY {
            fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
            pid: 14,
        };
        for i in 0..list.GetCount()? {
            let dev = list.Item(i)?;
            let name = dev
                .OpenPropertyStore(STGM_READ)?
                .GetValue(&key)?
                .to_string();
            let raw = dev.GetId()?;
            let id = raw.to_string();
            CoTaskMemFree(Some(raw.as_ptr().cast()));
            if let Ok(id) = id {
                devices.push(Output { id: Some(id), name });
            }
        }
        Ok(devices)
    }
}

pub struct Playback {
    capture: IAudioCaptureClient,
    client: IAudioClient,
    queued: VecDeque<i16>,
    // Release COM interfaces before uninitializing the apartment.
    _com: Apartment,
}

impl Playback {
    pub fn open(output: &Output) -> Result<Self, String> {
        Self::init(output).map_err(|e| {
            format!("無法開啟電腦聲音。請確認耳機已連線，重新選擇會議使用的播放裝置。\n{e}")
        })
    }
    fn init(output: &Output) -> WinResult<Self> {
        let com = Apartment::enter()?;
        unsafe {
            let devices = enumerator()?;
            let device = match &output.id {
                Some(id) => devices.GetDevice(&HSTRING::from(id))?,
                None => devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?,
            };
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let format = WAVEFORMATEX {
                wFormatTag: 1,
                nChannels: 1,
                nSamplesPerSec: 16000,
                nAvgBytesPerSec: 32000,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                30_000_000,
                0,
                &format,
                None,
            )?;
            let capture = client.GetService::<IAudioCaptureClient>()?;
            Ok(Self {
                capture,
                client,
                queued: VecDeque::new(),
                _com: com,
            })
        }
    }
    pub fn start(&self) -> Result<(), String> {
        unsafe { self.client.Start() }.map_err(|e| format!("無法開始錄製電腦聲音。\n{e}"))
    }

    fn drain(&mut self) -> WinResult<()> {
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let mut data = ptr::null_mut();
                let (mut frames, mut flags) = (0, 0);
                self.capture
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if frames == 0 {
                    break;
                }
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    self.queued.resize(self.queued.len() + frames as usize, 0);
                } else {
                    self.queued.extend(std::slice::from_raw_parts(
                        data.cast::<i16>(),
                        frames as usize,
                    ));
                }
                self.capture.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }

    pub fn read(&mut self, count: usize) -> Result<Vec<i16>, String> {
        self.drain().map_err(|e| {
            format!("電腦播放裝置已中斷，請重新選擇耳機。已收音的部分保留在錄音資料夾。\n{e}")
        })?;
        // The microphone is the time base. An idle endpoint sends no packets.
        // Keep enough playback for all 30 outstanding WinMM buffers during
        // scheduling stalls. Only discard data outside that recovery window.
        let excess = self.queued.len().saturating_sub(30 * 1600);
        self.queued.drain(..excess);
        let mut pcm = vec![0; count];
        let len = count.min(self.queued.len());
        for (dst, x) in pcm[count - len..].iter_mut().zip(self.queued.drain(..len)) {
            *dst = x;
        }
        Ok(pcm)
    }
}
impl Drop for Playback {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "Requires an active Windows playback device. Does not start recording."]
fn endpoint_format() {
    let devices = outputs().unwrap();
    println!("Playback endpoints: {}", devices.len());
    let _capture = Playback::open(&Output::default()).unwrap();
}
