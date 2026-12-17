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
        Media::MediaFoundation::*,
        System::{Com::StructuredStorage::*, WinRT::*},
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
pub struct Video {
    pub player: IMFPMediaPlayer,
    events: mpsc::Receiver<MFP_EVENT_TYPE>,
    faces: mpsc::Receiver<(Instant, Option<bool>)>,
    stop: Arc<AtomicBool>,
    seen: Option<Instant>,
    pub playing: bool,
    pub duration: u64,
    pub message: &'static str,
    pub rate_percent: u32,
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
            rate_percent: 100,
            ended: false,
            resume: position,
        })
    }
    #[cfg_attr(test, allow(dead_code))]
    pub fn start(hwnd: HWND, file: &str, position: u64) -> Result<Self> {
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
    pub fn tick(&mut self, allowed: bool, position: &mut u64) -> Result<bool> {
        for (time, sample) in self.faces.try_iter() {
            self.seen = sample.filter(|x| *x).map(|_| time);
            self.message = if sample.is_none() {
                "相机不可用，请检查权限或请家长解锁"
            } else {
                "已暂停，请回到镜头前"
            };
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
        let visible = allowed
            && self
                .seen
                .is_some_and(|t| t.elapsed() < Duration::from_millis(950));
        if self.ended {
            return Ok(visible);
        }
        unsafe {
            if visible != self.playing {
                if visible {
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
