use anyhow::{ensure, Result};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::{implement, HSTRING},
    Graphics::Imaging::*,
    Media::{
        Capture::{Frames::*, *},
        FaceAnalysis::FaceDetector,
        MediaProperties::MediaEncodingSubtypes,
    },
    Win32::{
        Foundation::HWND,
        Media::{
            Audio::{
                eConsole, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator,
                MMDeviceEnumerator,
            },
            MediaFoundation::*,
        },
        System::{
            Com::{CoCreateInstance, StructuredStorage::*, CLSCTX_ALL},
            WinRT::*,
        },
    },
};

fn camera(tx: &mpsc::Sender<(Instant, Option<bool>)>, stop: &AtomicBool) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? }
    let detector = FaceDetector::CreateAsync()?.join()?;
    let format = FaceDetector::GetSupportedBitmapPixelFormats()?.GetAt(0)?;
    let capture = MediaCapture::new()?;
    let options = MediaCaptureInitializationSettings::new()?;
    options.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
    options.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu)?;
    options.SetSharingMode(MediaCaptureSharingMode::SharedReadOnly)?;
    capture.InitializeWithSettingsAsync(&options)?.join()?;
    let mut sources = vec![];
    for pair in capture.FrameSources()? {
        let source = pair.Value()?;
        if source.Info()?.SourceKind()? == MediaFrameSourceKind::Color {
            sources.push(source)
        }
    }
    let source = sources
        .iter()
        .find(|s| {
            s.Info().and_then(|i| i.MediaStreamType()).ok() == Some(MediaStreamType::VideoPreview)
        })
        .or(sources.first())
        .ok_or_else(|| anyhow::anyhow!("未找到摄像头"))?;
    let reader = capture
        .CreateFrameReaderWithSubtypeAndSizeAsync(
            source,
            &MediaEncodingSubtypes::Bgra8()?,
            BitmapSize {
                Width: 320,
                Height: 240,
            },
        )?
        .join()?;
    ensure!(
        reader.StartAsync()?.join()? == MediaFrameReaderStartStatus::Success,
        "摄像头启动失败"
    );
    let mut last = None;
    while !stop.load(Ordering::Relaxed) {
        let sampled = Instant::now();
        let seen = (|| -> Result<bool> {
            let frame = reader.TryAcquireLatestFrame()?;
            let time = frame.SystemRelativeTime()?.Value()?.Duration;
            if last == Some(time) {
                return Ok(false);
            }
            last = Some(time);
            let image = frame.VideoMediaFrame()?.SoftwareBitmap()?;
            let bitmap = SoftwareBitmap::Convert(&image, format)?;
            let result = detector.DetectFacesAsync(&bitmap)?.join()?.Size()? > 0;
            bitmap.Close()?;
            image.Close()?;
            frame.Close()?;
            Ok(result)
        })();
        #[cfg(test)]
        if let Err(e) = &seen {
            eprintln!("摄像头帧暂不可用 {e}");
        }
        let seen = seen.unwrap_or(false);
        if tx.send((sampled, Some(seen))).is_err() {
            break;
        }
        thread::sleep(Duration::from_millis(280));
    }
    reader.StopAsync()?.join()?;
    reader.Close()?;
    capture.Close()?;
    Ok(())
}
#[test]
#[ignore = "需在本机确认开启相机"]
fn local_camera() -> Result<()> {
    ensure!(
        std::env::var("PB_CAMERA_TEST").as_deref() == Ok("yes"),
        "未启用相机实测"
    );
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let signal = stop.clone();
    let worker = thread::spawn(move || camera(&tx, &signal));
    let start = Instant::now();
    let (mut total, mut visible) = (0, 0);
    while start.elapsed() < Duration::from_secs(8) {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok((_, value)) => {
                total += 1;
                visible += usize::from(value == Some(true));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
    }
    stop.store(true, Ordering::Relaxed);
    worker.join().unwrap()?;
    println!("samples={total} present={visible}");
    ensure!(total > 0, "未获取检测结果");
    Ok(())
}
#[implement(IMFPMediaPlayerCallback)]
struct Events(mpsc::Sender<MFP_EVENT_TYPE>);
impl IMFPMediaPlayerCallback_Impl for Events_Impl {
    fn OnMediaPlayerEvent(&self, header: *const MFP_EVENT_HEADER) {
        if let Some(h) = unsafe { header.as_ref() } {
            let _ = self.0.send(if h.hrEvent.is_err() {
                MFP_EVENT_TYPE_ERROR
            } else {
                h.eEventType
            });
        }
    }
}
/// 强制解除 Windows 系统默认音频输出设备的静音，并在系统音量过低时提升至可听范围。
pub fn ensure_system_audio_audible(min_level: f32) {
    unsafe {
        let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return;
        };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return;
        };
        let Ok(endpoint): windows::core::Result<IAudioEndpointVolume> =
            device.Activate(CLSCTX_ALL, None)
        else {
            return;
        };
        if endpoint.GetMute().is_ok_and(|m| m.as_bool()) {
            let _ = endpoint.SetMute(false, std::ptr::null());
        }
        if let Ok(level) = endpoint.GetMasterVolumeLevelScalar() {
            if level < min_level {
                let _ = endpoint.SetMasterVolumeLevelScalar(min_level, std::ptr::null());
            }
        }
    }
}

pub struct Video {
    pub player: IMFPMediaPlayer,
    events: mpsc::Receiver<MFP_EVENT_TYPE>,
    faces: mpsc::Receiver<(Instant, Option<bool>)>,
    stop: Arc<AtomicBool>,
    seen: Option<Instant>,
    pub playing: bool,
    pub duration: u64,
    pub message: &'static str,
    pub state_kind: &'static str,
    pub rate_percent: u32,
    pub volume_percent: u32,
    ended: bool,
    resume: u64,
}
impl Video {
    pub unsafe fn open(
        hwnd: HWND,
        file: &str,
        position: u64,
        faces: mpsc::Receiver<(Instant, Option<bool>)>,
        stop: Arc<AtomicBool>,
    ) -> Result<Self> {
        let (send, events) = mpsc::channel();
        let callback: IMFPMediaPlayerCallback = Events(send).into();
        let mut handle = None;
        MFPCreateMediaPlayer(
            &HSTRING::from(file),
            false,
            MFP_CREATION_OPTIONS(0),
            &callback,
            Some(hwnd),
            Some(&mut handle),
        )?;
        let player = handle.ok_or_else(|| anyhow::anyhow!("播放器初始化失败"))?;
        Ok(Self {
            player,
            events,
            faces,
            stop,
            seen: None,
            playing: false,
            duration: 0,
            message: "正在打开摄像头…",
            state_kind: "starting",
            rate_percent: 100,
            volume_percent: 80,
            ended: false,
            resume: position,
        })
    }
    #[cfg_attr(test, allow(dead_code))]
    pub fn start(hwnd: HWND, file: &str, position: u64) -> Result<Self> {
        ensure_system_audio_audible(0.6);
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let video = unsafe { Self::open(hwnd, file, position, rx, stop.clone())? };
        thread::spawn(move || {
            if camera(&tx, &stop).is_err() {
                let _ = tx.send((Instant::now(), None));
            }
        });
        Ok(video)
    }
    /// 设置播放器音量并确保非静音（10%–100%）。
    pub fn set_volume(&mut self, percent: u32) -> Result<()> {
        let clamped = percent.clamp(10, 100);
        ensure_system_audio_audible(0.35);
        unsafe {
            let _ = self.player.SetMute(false);
            let _ = self.player.SetVolume(clamped as f32 / 100.0);
        }
        self.volume_percent = clamped;
        Ok(())
    }
    /// 窗口尺寸切换（如全屏/退出全屏）后通知 Media Foundation 重绘视频画面。
    pub fn update_video(&self) {
        unsafe {
            let _ = self.player.UpdateVideo();
        }
    }
    /// 仅允许向后回退重听（防止快进作弊）。
    pub fn rewind(&mut self, delta_ms: u64, position: &mut u64) -> Result<()> {
        ensure!(self.duration > 0, "视频尚未准备好");
        let step = delta_ms.min(30_000);
        let target = position.saturating_sub(step);
        unsafe {
            let value = PROPVARIANT::from((target.min(self.duration.saturating_sub(1)) * 10000) as i64);
            self.player.SetPosition(&MFP_POSITIONTYPE_100NS, &value)?;
        }
        *position = target;
        self.ended = false;
        Ok(())
    }
    /// 拔插有线/蓝牙耳机后重连默认音频输出设备并强制解除静音。
    pub fn reconnect_audio(&mut self, position: u64) -> Result<()> {
        ensure_system_audio_audible(0.6);
        unsafe {
            let _ = self.player.SetMute(false);
            let _ = self.player.SetVolume(self.volume_percent as f32 / 100.0);
            if self.duration > 0 {
                let was_playing = self.playing;
                if was_playing {
                    let _ = self.player.Pause();
                }
                let target = position.min(self.duration.saturating_sub(1));
                let value = PROPVARIANT::from((target * 10000) as i64);
                let _ = self.player.SetPosition(&MFP_POSITIONTYPE_100NS, &value);
                if was_playing {
                    let _ = self.player.Play();
                }
            }
        }
        Ok(())
    }
    /// 仅切换播放速度，不改变播放位置。
    pub fn set_rate(&mut self, percent: u32) -> Result<()> {
        ensure!(matches!(percent, 100 | 125 | 150), "最高支持 1.5 倍速");
        ensure!(self.duration > 0, "视频尚未准备好");
        unsafe {
            self.player.SetRate(percent as f32 / 100.0)?;
        }
        self.rate_percent = percent;
        Ok(())
    }
    pub fn tick(&mut self, allowed: bool, grace_ms: u64, position: &mut u64) -> Result<bool> {
        for (time, sample) in self.faces.try_iter() {
            if sample == Some(true) {
                self.seen = Some(time);
            }
            if sample.is_none() {
                self.seen = None;
                self.state_kind = "camera_error";
                self.message = "相机不可用，请检查权限或请家长解锁";
            } else {
                self.state_kind = "away";
                self.message = "已暂停，请回到镜头前";
            }
        }
        for event in self.events.try_iter() {
            match event {
                MFP_EVENT_TYPE_ERROR => anyhow::bail!("视频读取失败"),
                MFP_EVENT_TYPE_PLAYBACK_ENDED => self.ended = true,
                MFP_EVENT_TYPE_MEDIAITEM_SET => unsafe {
                    let duration =
                        PropVariantToInt64(&self.player.GetDuration(&MFP_POSITIONTYPE_100NS)?)?
                            / 10000;
                    ensure!(duration > 0, "无法读取视频长度");
                    self.duration = duration as u64;
                    let _ = self.player.SetMute(false);
                    let _ = self.player.SetVolume(self.volume_percent as f32 / 100.0);
                    if self.resume > 0 {
                        let value =
                            PROPVARIANT::from((self.resume.min(self.duration - 1) * 10000) as i64);
                        self.player.SetPosition(&MFP_POSITIONTYPE_100NS, &value)?;
                    }
                },
                _ => {}
            }
        }
        if self.duration == 0 {
            return Ok(false);
        }
        // 按家长配置的防抖宽容度（标准 2.2 秒 / 宽松 4 秒），避免孩子低头、侧脸或暗光波动时频繁闪停。
        let grace = Duration::from_millis(grace_ms.clamp(1500, 6000));
        let visible = allowed && self.seen.is_some_and(|t| t.elapsed() < grace);
        if self.ended {
            return Ok(visible);
        }
        unsafe {
            if visible != self.playing {
                if visible {
                    ensure_system_audio_audible(0.35);
                    let _ = self.player.SetMute(false);
                    let _ = self.player.SetVolume(self.volume_percent as f32 / 100.0);
                    self.player.Play()?
                } else {
                    self.player.Pause()?
                }
                self.playing = visible;
            }
            if self.playing {
                if let Ok(value) = self.player.GetPosition(&MFP_POSITIONTYPE_100NS) {
                    *position =
                        (PropVariantToInt64(&value)?.max(0) as u64 / 10000).min(self.duration);
                }
            }
        }
        Ok(false)
    }
}
impl Drop for Video {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        unsafe {
            let _ = self.player.Shutdown();
        }
    }
}
