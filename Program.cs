using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Win32;

namespace PinyinBreak
{
    internal static class Program
    {
        internal const string Name = "拼音休息站";
        internal const string ProductKey = "PinyinBreak";
        internal const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";

        [STAThread]
        private static void Main(string[] arguments)
        {
            Native.EnableDpiAwareness();
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            Application.SetUnhandledExceptionMode(UnhandledExceptionMode.ThrowException);
            bool firstInstance;
            using (var mutex = new Mutex(true, @"Local\PinyinBreak_053c1d", out firstInstance))
            {
                if (!firstInstance)
                {
                    MessageBox.Show("拼音休息站已在运行。请通过任务栏通知区域打开面板。", Name);
                    return;
                }
                try
                {
                    string directory = Path.Combine(
                        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), ProductKey, "Data");
                    using (var application = new MonitorApplication(new SessionStore(directory), ConfigureStartup))
                    {
                        if (arguments.Contains("/settings")) application.ShowSetup();
                        Application.Run(application);
                    }
                }
                catch (Exception error)
                {
                    MessageBox.Show("拼音休息站无法继续运行。\n" + error.Message, Name,
                        MessageBoxButtons.OK, MessageBoxIcon.Error);
                }
            }
        }

        private static void ConfigureStartup(bool enabled)
        {
            using (RegistryKey key = Registry.CurrentUser.CreateSubKey(RunKey))
            {
                if (enabled) key.SetValue(ProductKey, "\"" + Application.ExecutablePath + "\"");
                else key.DeleteValue(ProductKey, false);
            }
        }
    }

    internal sealed class MonitorApplication : ApplicationContext
    {
        private readonly SessionStore store;
        private readonly Action<bool> configureStartup;
        private readonly Session session;
        private readonly System.Windows.Forms.Timer timer;
        private readonly NotifyIcon tray;
        private readonly Stopwatch uptime = Stopwatch.StartNew();
        private readonly List<Cover> covers = new List<Cover>();
        private Dashboard dashboard;
        private long lastTick;
        private long lastSave;
        private DateTime lastTickDate;
        private bool previouslyPlaying;
        private bool settingsOpen;
        private bool saveFailed;
        private bool dirty;
        private bool remoteBusy;
        private bool remoteFailed;
        private long nextRemoteSync;

        public MonitorApplication(SessionStore store, Action<bool> configureStartup)
        {
            this.store = store;
            this.configureStartup = configureStartup;
            session = store.Load();
            var menu = new ContextMenuStrip();
            menu.Items.Add("查看用时", null, (sender, args) => OpenDashboard(false));
            menu.Items.Add("家长设置", null, (sender, args) => OpenDashboard(true));
            menu.Items.Add("退出", null, (sender, args) => Quit());
            tray = new NotifyIcon
            {
                Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath) ?? SystemIcons.Application,
                Text = Program.Name,
                ContextMenuStrip = menu,
                Visible = true
            };
            tray.DoubleClick += (sender, args) => OpenDashboard(false);
            timer = new System.Windows.Forms.Timer { Interval = 500 };
            timer.Tick += Tick;
            timer.Start();
            if (!Pin.IsConfigured(session.Settings)) OpenDashboard(true);
        }

        public void ShowSetup()
        {
            if (!session.PracticeRequired && Pin.IsConfigured(session.Settings)) OpenDashboard(true);
        }

        private void Tick(object sender, EventArgs args)
        {
            IntPtr foreground = Native.GetForegroundWindow();
            long now = uptime.ElapsedMilliseconds;
            DateTime localNow = DateTime.Now;
            long elapsed = now - lastTick;
            bool watching = session.Settings.Enabled && Pin.IsConfigured(session.Settings) && !session.PracticeRequired;
            // 休眠后或消息循环长时间停止后，前台窗口不再能代表间隔内的实际使用。
            if (watching && previouslyPlaying && elapsed > 0 && elapsed <= 2000)
            {
                session.RecordPlay(lastTickDate, (int)elapsed);
                dirty = true;
            }
            previouslyPlaying = watching && !session.PracticeRequired &&
                Native.MatchesGame(foreground, session.Settings);
            lastTick = now;
            lastTickDate = localNow;
            if (dirty && (session.PracticeRequired || !previouslyPlaying || now - lastSave >= 2000)) Persist();
            tray.Text = Program.Name + "  ·  今日 " + Theme.Duration(session.TodayMilliseconds(localNow));
            if (dashboard != null && !dashboard.IsDisposed) dashboard.UpdateAmounts();
            if (session.PracticeRequired) ShowCovers(foreground);
            if (!remoteBusy && now >= nextRemoteSync && !string.IsNullOrEmpty(session.Settings.PairingCode))
                Synchronize();
        }

        private async void Synchronize()
        {
            remoteBusy = true;
            string code = session.Settings.PairingCode;
            var status = new RemoteStatus
            {
                Today = session.TodayMilliseconds(DateTime.Today) / 1000,
                Round = session.RoundMilliseconds / 1000,
                Lesson = !session.PracticeRequired ? "None" :
                    session.ActiveLesson == LessonKind.Video ? "Video" : "Typing",
                Revision = session.RemoteRevision,
                Command = session.LastRemoteCommand,
                Game = Path.GetFileName(session.Settings.GamePath),
                Timing = !session.Settings.Enabled ? "disabled" : previouslyPlaying ? "playing" : "idle"
            };
            try
            {
                var client = new Pairing(code);
                RemoteEnvelope update = await Task.Run(() => client.Sync(status));
                if (code != session.Settings.PairingCode || update == null) return;
                if (update.Command != null && update.Command.Action == "release") ApplyCommand(update.Command);
                if (update.Policy != null && update.Policy.Revision > session.RemoteRevision && !session.PracticeRequired)
                {
                    RemoteContent content = await Task.Run(() => client.Fetch(update.Policy, store.RemoteDirectory));
                    if (code != session.Settings.PairingCode) return;
                    if (!session.PracticeRequired) ApplyRemoteSettings(content);
                }
                if (update.Command != null && update.Command.Action == "start") ApplyCommand(update.Command);
                remoteFailed = false;
            }
            catch (Exception)
            {
                if (code == session.Settings.PairingCode && !remoteFailed)
                {
                    tray.ShowBalloonTip(4500, Program.Name, "家长后台暂时无法同步，继续使用本机已有的设置。",
                        ToolTipIcon.Warning);
                    remoteFailed = true;
                }
            }
            finally
            {
                nextRemoteSync = uptime.ElapsedMilliseconds + 5000;
                remoteBusy = false;
            }
        }

        private void ApplyRemoteSettings(RemoteContent content)
        {
            Settings settings = session.Settings;
            settings.LimitMinutes = content.Policy.Minutes;
            settings.PracticeLength = content.Policy.PracticeLength;
            settings.LessonMode = content.Mode;
            settings.QuestionBank = content.Bank;
            settings.VideoPaths = content.Videos;
            session.RemoteRevision = content.Policy.Revision;
            session.RequirePracticeIfDue();
            dirty = true;
            Persist();
        }

        private void ApplyCommand(RemoteCommand command)
        {
            if (command.Id <= session.LastRemoteCommand ||
                command.Expires <= DateTimeOffset.UtcNow.ToUnixTimeSeconds()) return;
            session.LastRemoteCommand = command.Id;
            if (command.Action == "start" && !session.PracticeRequired) session.StartLesson();
            if (command.Action == "release" && session.PracticeRequired)
            {
                FinishLesson();
                return;
            }
            dirty = true;
            Persist();
        }

        private void ShowCovers(IntPtr foreground)
        {
            if (settingsOpen) return;
            Screen[] screens = Screen.AllScreens;
            if (covers.Count != screens.Length ||
                screens.Any(screen => !covers.Any(cover => cover.Bounds == screen.Bounds)))
            {
                CloseCovers();
                if (dashboard != null && !dashboard.IsDisposed) dashboard.Close();
                Screen practiceScreen = foreground == IntPtr.Zero ? Screen.PrimaryScreen : Screen.FromHandle(foreground);
                foreach (Screen screen in screens)
                {
                    var cover = new Cover(screen.Bounds, screen.DeviceName == practiceScreen.DeviceName,
                        session, RecordAnswer, ParentRelease, SaveVideoProgress, FinishLesson);
                    covers.Add(cover);
                    cover.Show();
                }
                Native.MinimizeGame(foreground, session.Settings);
                covers.First(cover => cover.HasPractice).FocusPractice();
                return;
            }

            // 屏保、锁屏和 Windows 安全桌面由系统控制，普通桌面返回后继续显示练习。
            Cover practice = covers.First(cover => cover.HasPractice);
            if (foreground != IntPtr.Zero && !covers.Any(cover => cover.Handle == foreground))
            {
                Native.MinimizeGame(foreground, session.Settings);
                foreach (Cover cover in covers) Native.RaiseCover(cover.Handle);
                practice.FocusPractice();
            }
        }

        private void RecordAnswer()
        {
            session.CompletedSyllables++;
            if (session.CompletedSyllables >= session.Settings.PracticeLength)
            {
                FinishLesson();
                return;
            }
            dirty = true;
            Persist();
        }

        private void ParentRelease()
        {
            if (!AskPin()) return;
            FinishLesson();
        }

        private void SaveVideoProgress()
        {
            dirty = true;
            Persist();
        }

        private void FinishLesson()
        {
            session.EndPractice();
            CloseCovers();
            dirty = true;
            Persist();
        }

        private bool AskPin()
        {
            if (settingsOpen) return false;
            if (!Pin.IsConfigured(session.Settings)) return true;
            settingsOpen = true;
            Cover active = covers.FirstOrDefault(cover => cover.HasPractice);
            if (active != null) active.ParentDialog(true);
            try
            {
                using (var prompt = new PinPrompt(session.Settings))
                {
                    Form owner = active ?? (Form)dashboard;
                    return prompt.ShowDialog(owner) == DialogResult.OK;
                }
            }
            finally
            {
                settingsOpen = false;
                if (active != null && !active.IsDisposed) active.ParentDialog(false);
            }
        }

        private void CloseCovers()
        {
            foreach (Cover cover in covers) cover.Release();
            covers.Clear();
        }

        private void OpenDashboard(bool edit)
        {
            if (session.PracticeRequired)
            {
                if (edit) ParentRelease();
                else ShowCovers(Native.GetForegroundWindow());
                return;
            }
            if (dashboard != null && !dashboard.IsDisposed)
            {
                dashboard.Activate();
                if (!edit || dashboard.Editing) return;
            }
            if (edit && !AskPin()) return;
            if (dashboard != null && !dashboard.IsDisposed) dashboard.Close();
            dashboard = new Dashboard(session, edit, value => SaveSettings(value), () => OpenDashboard(true));
            dashboard.Show();
        }

        private void SaveSettings(Settings value)
        {
            Settings previous = session.Settings;
            bool newTarget = !string.Equals(previous.GamePath, value.GamePath, StringComparison.OrdinalIgnoreCase) ||
                !string.Equals(previous.TitleKeyword, value.TitleKeyword, StringComparison.OrdinalIgnoreCase);
            configureStartup(value.StartWithWindows);
            if (!string.Equals(value.PairingCode, previous.PairingCode, StringComparison.Ordinal))
            {
                session.RemoteRevision = 0;
                session.LastRemoteCommand = 0;
                nextRemoteSync = 0;
                remoteFailed = false;
            }
            session.Settings = value;
            if (newTarget) session.RoundMilliseconds = 0;
            previouslyPlaying = false;
            session.RequirePracticeIfDue();
            dirty = true;
            Persist();
            if (saveFailed) throw new IOException("设置暂未保存到磁盘，请检查本机存储空间后重试。");
        }

        private void Persist()
        {
            try
            {
                store.Save(session);
                lastSave = uptime.ElapsedMilliseconds;
                dirty = false;
                saveFailed = false;
            }
            catch (Exception error)
            {
                if (!(error is IOException) && !(error is UnauthorizedAccessException)) throw;
                if (!saveFailed)
                {
                    tray.ShowBalloonTip(6000, Program.Name, "暂时无法保存用时或练习进度，将继续重试。",
                        ToolTipIcon.Warning);
                }
                saveFailed = true;
            }
        }

        private void Quit()
        {
            if (!AskPin()) return;
            if (dirty) Persist();
            CloseCovers();
            if (dashboard != null && !dashboard.IsDisposed) dashboard.Close();
            ExitThread();
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing)
            {
                timer.Dispose();
                tray.Visible = false;
                tray.ContextMenuStrip.Dispose();
                tray.Icon.Dispose();
                tray.Dispose();
                CloseCovers();
            }
            base.Dispose(disposing);
        }
    }

    internal sealed class WindowChoice
    {
        public string Title;
        public string Path;
        public override string ToString() { return Title + "  ·  " + System.IO.Path.GetFileName(Path); }
    }

    internal static class Native
    {
        private delegate bool EnumWindowsCallback(IntPtr window, IntPtr parameter);
        [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowsCallback callback, IntPtr parameter);
        [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll")] private static extern bool ShowWindowAsync(IntPtr window, int command);
        [DllImport("user32.dll")]
        private static extern bool SetWindowPos(IntPtr window, IntPtr insertAfter, int x, int y, int width, int height, uint flags);
        [DllImport("user32.dll")] private static extern bool SetProcessDpiAwarenessContext(IntPtr context);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern int GetWindowText(IntPtr window, StringBuilder value, int capacity);
        [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
        [DllImport("kernel32.dll")] private static extern IntPtr OpenProcess(uint access, bool inherit, uint processId);
        [DllImport("kernel32.dll")] private static extern bool CloseHandle(IntPtr handle);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
        private static extern bool QueryFullProcessImageName(IntPtr process, int flags, StringBuilder path, ref int length);
        private static readonly uint ThisProcess = (uint)Process.GetCurrentProcess().Id;
        private const uint QueryLimitedInformation = 0x1000;
        private const int Minimize = 6;
        private const uint KeepSizeAndPosition = 0x0001 | 0x0002;
        private const uint ShowWithoutActivation = 0x0010 | 0x0040;

        public static void EnableDpiAwareness()
        {
            try { SetProcessDpiAwarenessContext(new IntPtr(-4)); }
            catch (EntryPointNotFoundException) { /* 较早的 Windows 10 由系统负责缩放。 */ }
        }

        public static List<WindowChoice> Windows()
        {
            var windows = new List<WindowChoice>();
            EnumWindows((window, parameter) =>
            {
                if (!IsWindowVisible(window)) return true;
                string title = Title(window);
                if (string.IsNullOrWhiteSpace(title)) return true;
                string path = ImagePath(window);
                if (!string.IsNullOrEmpty(path)) windows.Add(new WindowChoice { Title = title, Path = path });
                return true;
            }, IntPtr.Zero);
            return windows.OrderBy(window => window.Title, StringComparer.CurrentCulture).ToList();
        }

        public static bool MatchesGame(IntPtr window, Settings settings)
        {
            if (window == IntPtr.Zero || string.IsNullOrEmpty(settings.GamePath)) return false;
            if (!string.IsNullOrEmpty(settings.TitleKeyword) &&
                Title(window).IndexOf(settings.TitleKeyword, StringComparison.OrdinalIgnoreCase) < 0) return false;
            return string.Equals(ImagePath(window), settings.GamePath, StringComparison.OrdinalIgnoreCase);
        }

        public static void MinimizeGame(IntPtr window, Settings settings)
        {
            // 独占全屏的游戏需要先退到后台，游戏进程本身保持运行。
            if (MatchesGame(window, settings)) ShowWindowAsync(window, Minimize);
        }

        public static void RaiseCover(IntPtr window)
        {
            SetWindowPos(window, new IntPtr(-1), 0, 0, 0, 0, KeepSizeAndPosition | ShowWithoutActivation);
        }

        private static string Title(IntPtr window)
        {
            var buffer = new StringBuilder(512);
            GetWindowText(window, buffer, buffer.Capacity);
            return buffer.ToString();
        }

        private static string ImagePath(IntPtr window)
        {
            uint processId;
            GetWindowThreadProcessId(window, out processId);
            if (processId == 0 || processId == ThisProcess) return "";
            IntPtr process = OpenProcess(QueryLimitedInformation, false, processId);
            if (process == IntPtr.Zero) return "";
            try
            {
                var buffer = new StringBuilder(32768);
                int length = buffer.Capacity;
                return QueryFullProcessImageName(process, 0, buffer, ref length) ? buffer.ToString() : "";
            }
            finally
            {
                CloseHandle(process);
            }
        }
    }
}
