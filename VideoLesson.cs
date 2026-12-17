using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Windows.Forms;
using System.Windows.Forms.Integration;
using MediaElement = System.Windows.Controls.MediaElement;
using MediaState = System.Windows.Controls.MediaState;
using Stretch = System.Windows.Media.Stretch;

namespace PinyinBreak
{
    internal sealed class VideoPresence
    {
        private const int MaximumObservationAge = 1100;
        private long lastSeen = -MaximumObservationAge;
        public bool CanPlay(long now) { return now - lastSeen < MaximumObservationAge; }
        public void Observe(bool seen, long now) { lastSeen = seen ? now : now - MaximumObservationAge; }
    }

    internal sealed class VideoLesson : Panel
    {
        private readonly Session session;
        private readonly Action persist;
        private readonly Action complete;
        private readonly MediaElement player;
        private readonly ElementHost host;
        private readonly Label title;
        private readonly Label progress;
        private readonly Label status;
        private readonly Label details;
        private readonly Button retry;
        private readonly Timer timer;
        private readonly Stopwatch clock = Stopwatch.StartNew();
        private readonly VideoPresence presence = new VideoPresence();
        private CameraPresence camera;
        private bool ready;
        private bool checking;
        private bool cameraPending;
        private bool playing;
        private bool parentDialog;
        private bool failedMedia;
        private bool closing;
        private long cameraStartedAt;
        private long savedPosition;

        public VideoLesson(Session session, Action persist, Action complete, Action parentRelease)
        {
            this.session = session;
            this.persist = persist;
            this.complete = complete;
            savedPosition = session.VideoPositionMilliseconds;
            BackColor = Theme.Paper;
            title = Theme.Label("观看学习视频", 25, Theme.Ink, true);
            progress = Theme.Label("00:00", 12, Theme.Green, true);
            status = Theme.Label("正在准备视频和摄像头…", 13, Theme.Ink, true);
            details = Theme.Label("摄像头仅在此任务期间启用，画面在本机即时分析。", 10, Theme.Muted);
            var parent = Theme.Button("家长解锁");
            parent.Click += (sender, args) => parentRelease();
            retry = Theme.Button("重试摄像头");
            retry.Visible = false;
            retry.Click += (sender, args) => StartCamera();
            player = new MediaElement
            {
                LoadedBehavior = MediaState.Manual,
                UnloadedBehavior = MediaState.Close,
                Stretch = Stretch.Uniform,
                Focusable = false
            };
            player.MediaOpened += (sender, args) => Opened();
            player.MediaEnded += (sender, args) => Ended();
            player.MediaFailed += (sender, args) => MediaError("视频无法播放。请由家长检查文件，或改用 H.264 编码的 MP4。");
            host = new ElementHost { Child = player, BackColor = Color.FromArgb(18, 24, 22), TabStop = false };
            Controls.AddRange(new System.Windows.Forms.Control[] { host, title, progress, status, details, retry, parent });
            timer = new Timer { Interval = 350 };
            timer.Tick += Tick;
            Resize += (sender, args) =>
            {
                int inset = Math.Max(24, Width / 12);
                title.Location = new Point(inset, 22);
                parent.Location = new Point(Math.Max(inset, Width - inset - parent.Width), 28);
                host.Bounds = new Rectangle(inset, 86, Math.Max(1, Width - inset * 2), Math.Max(1, Height - 202));
                status.Location = new Point(inset, host.Bottom + 12);
                details.Location = new Point(inset, host.Bottom + 44);
                progress.Location = new Point(Math.Max(inset, Width - inset - 155), host.Bottom + 14);
                retry.Location = new Point(Math.Max(inset, Width - inset - retry.Width), host.Bottom + 44);
            };
        }

        public void Begin()
        {
            if (!File.Exists(session.ActiveVideo))
            {
                MediaError("找不到这段视频。请由家长恢复文件，或输入 PIN 解锁。");
                return;
            }
            try
            {
                player.Source = new Uri(session.ActiveVideo, UriKind.Absolute);
                player.Pause();
                timer.Start();
                StartCamera();
            }
            catch (Exception)
            {
                MediaError("无法打开视频。请由家长检查视频文件和 Windows 媒体组件。");
            }
        }

        private async void StartCamera()
        {
            if (cameraPending || closing || failedMedia) return;
            if (camera != null) camera.Dispose();
            camera = new CameraPresence();
            retry.Visible = false;
            cameraPending = true;
            cameraStartedAt = clock.ElapsedMilliseconds;
            status.Text = "正在开启摄像头…";
            try
            {
                await camera.Start();
                if (!closing && !failedMedia) status.Text = "请坐到摄像头前，检测到人脸后开始播放。";
            }
            catch (Exception)
            {
                if (!closing && !failedMedia) CameraError();
            }
            finally
            {
                cameraPending = false;
            }
        }

        private void Opened()
        {
            if (closing || failedMedia) return;
            if (!player.HasVideo || !player.NaturalDuration.HasTimeSpan)
            {
                MediaError("这个文件没有可用的视频画面，或无法确定播放长度。");
                return;
            }
            double end = player.NaturalDuration.TimeSpan.TotalMilliseconds;
            session.VideoPositionMilliseconds = Math.Min(session.VideoPositionMilliseconds, (long)Math.Max(0, end - 350));
            player.Position = TimeSpan.FromMilliseconds(session.VideoPositionMilliseconds);
            ready = true;
            UpdateProgress();
        }

        private async void Tick(object sender, EventArgs args)
        {
            if (closing || failedMedia || parentDialog) return;
            long now = clock.ElapsedMilliseconds;
            if (cameraPending && now - cameraStartedAt > 10000)
                status.Text = "摄像头仍在启动，请检查 Windows 的摄像头权限。";
            // 没有及时收到新画面时停止播放，旧检测结果不能持续有效。
            if (playing && !presence.CanPlay(now)) Apply(false);
            if (!ready || checking || cameraPending || camera == null) return;
            checking = true;
            try
            {
                bool seen = await camera.HasFace();
                if (closing || failedMedia || parentDialog) return;
                presence.Observe(seen, now);
                Apply(presence.CanPlay(clock.ElapsedMilliseconds));
            }
            catch (Exception)
            {
                if (!closing && !failedMedia) CameraError();
            }
            finally
            {
                checking = false;
            }
        }

        private void Apply(bool seen)
        {
            if (seen)
            {
                if (playing)
                    session.VideoPositionMilliseconds = Math.Max(session.VideoPositionMilliseconds, (long)player.Position.TotalMilliseconds);
                else
                {
                    player.Play();
                    playing = true;
                }
                status.Text = "检测到有人在电脑前 · 正在播放";
                if (session.VideoPositionMilliseconds - savedPosition >= 2000) SavePosition();
            }
            else
            {
                if (playing)
                {
                    player.Pause();
                    // 最后一段未确认在座的时间不纳入进度，回来后从确认位置继续。
                    player.Position = TimeSpan.FromMilliseconds(session.VideoPositionMilliseconds);
                    playing = false;
                    SavePosition();
                }
                status.Text = "未检测到人脸 · 已暂停，请回到电脑前";
            }
            UpdateProgress();
        }

        private void UpdateProgress()
        {
            TimeSpan watched = TimeSpan.FromMilliseconds(session.VideoPositionMilliseconds);
            TimeSpan length = player.NaturalDuration.HasTimeSpan ? player.NaturalDuration.TimeSpan : TimeSpan.Zero;
            progress.Text = FormatTime(watched) + " / " + FormatTime(length);
        }

        private static string FormatTime(TimeSpan time)
        {
            return string.Format("{0:00}:{1:00}", (int)time.TotalMinutes, time.Seconds);
        }

        private void SavePosition()
        {
            savedPosition = session.VideoPositionMilliseconds;
            persist();
        }

        public void ParentDialog(bool show)
        {
            parentDialog = show;
            presence.Observe(false, clock.ElapsedMilliseconds);
            if (show && playing) Apply(false);
        }

        private void Ended()
        {
            if (!closing && !failedMedia && !parentDialog && playing && presence.CanPlay(clock.ElapsedMilliseconds))
            {
                complete();
                return;
            }
            if (!closing && playing) Apply(false);
        }

        private void CameraError()
        {
            Apply(false);
            camera.Dispose();
            camera = null;
            status.Text = "摄像头暂不可用 · 视频已暂停";
            details.Text = "请检查摄像头连接和 Windows 的桌面应用相机权限。";
            retry.Visible = true;
        }

        private void MediaError(string message)
        {
            if (closing) return;
            failedMedia = true;
            timer.Stop();
            if (camera != null) camera.Dispose();
            status.Text = message;
            details.Text = "";
            retry.Visible = false;
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing && !closing)
            {
                closing = true;
                timer.Dispose();
                if (camera != null) camera.Dispose();
                player.Close();
            }
            base.Dispose(disposing);
        }
    }
}
