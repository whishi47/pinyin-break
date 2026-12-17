using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;
using PinyinBreak;
using Windows.Graphics.Imaging;
using Windows.Media.FaceAnalysis;
using NativePlayer = System.Windows.Controls.MediaElement;

internal static class Verify
{
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool GetUserObjectInformation(IntPtr handle, int index, System.Text.StringBuilder value, int length, out int required);
    [DllImport("user32.dll")]
    private static extern IntPtr GetThreadDesktop(uint threadId);
    [DllImport("kernel32.dll")]
    private static extern uint GetCurrentThreadId();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr FindWindow(string className, string title);

    [STAThread]
    private static int Main(string[] arguments)
    {
        File.AppendAllText("verify.log", "Starting isolated test." + Environment.NewLine);
        try
        {
            var desktopName = new System.Text.StringBuilder(256);
            int needed;
            GetUserObjectInformation(GetThreadDesktop(GetCurrentThreadId()), 2, desktopName, desktopName.Capacity * 2, out needed);
            Check(desktopName.ToString().StartsWith("PinyinBreakVerification_"), "isolated Windows desktop");
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            Check(new Syllable('绿', "lǜ").Answer == "lv", "tone removal and ü key");
            VerifyBankAndSelection();
            VerifyCameraAndVideo();
            var directory = Path.Combine(Environment.CurrentDirectory, "verification-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(directory);
            string shortcut = Path.Combine(directory, "JJ斗地主.lnk");
            dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
            dynamic link = shell.CreateShortcut(shortcut);
            link.TargetPath = Path.GetFullPath("FixtureGame.exe");
            link.Arguments = "--test";
            link.Save();
            Check(GameTarget.Resolve("\"" + shortcut + "\"") == Path.GetFullPath("FixtureGame.exe"),
                "public desktop shortcut resolves without running its target");
            Check(GameTarget.Resolve(Path.Combine(directory, "missing.lnk")) == "", "missing shortcut is rejected");
            Check(Pairing.ServerIdentity().Split('|').Length == 3, "public server pin embedded");
            var store = new SessionStore(directory);
            var session = new Session();
            session.Settings.GamePath = GameTarget.Resolve(shortcut);
            session.Settings.TitleKeyword = "斗地主";
            session.Settings.LimitMinutes = 1;
            session.Settings.PracticeLength = 6;
            session.Settings.StartWithWindows = false;
            using (var configuration = new Dashboard(session, true, saved => {}, () => {}))
            {
                configuration.Show();
                Field<TextBox>(configuration, "path").Text = shortcut;
                SavePreview(configuration, "settings-preview.png");
            }
            session.Settings.QuestionBank.Add(new PracticeLine { Text = "秋风吹过田野", Pinyin = "qiū fēng chuī guò tián yě" });
            Pin.Set(session.Settings, "768421");
            Check(Pin.Verify(session.Settings, "768421") && !Pin.Verify(session.Settings, "123456"), "PIN validation");

            DateTime yesterday = DateTime.Today.AddDays(-1);
            session.RecordPlay(yesterday.AddDays(1).AddMilliseconds(-400), 800);
            Check(session.TodayMilliseconds(yesterday) == 400 && session.TodayMilliseconds(DateTime.Today) == 400,
                "midnight split");
            session.RoundMilliseconds = 59500;
            store.Save(session);
            Check(store.Load().RoundMilliseconds == 59500, "persist game usage");
            SampleGameWindow(session.Settings, int.Parse(arguments[0]));

            using (var monitor = new MonitorApplication(store, value => { throw new Exception("Unexpected startup registry write"); }))
            {
                Field<System.Windows.Forms.Timer>(monitor, "timer").Stop();
                Call(monitor, "OpenDashboard", false);
                Dashboard dashboard = Field<Dashboard>(monitor, "dashboard");
                SavePreview(dashboard, "dashboard-preview.png");
                var uptime = Field<Stopwatch>(monitor, "uptime");
                Thread.Sleep(520);
                SetField(monitor, "lastTick", uptime.ElapsedMilliseconds - 520);
                SetField(monitor, "lastTickDate", DateTime.Now.AddMilliseconds(-520));
                Call(monitor, "Tick", null, EventArgs.Empty);
                Check(!store.Load().PracticeRequired, "non-game interval does not consume time");
                SetField(monitor, "previouslyPlaying", true);
                SetField(monitor, "lastTick", uptime.ElapsedMilliseconds - 520);
                SetField(monitor, "lastTickDate", DateTime.Now.AddMilliseconds(-520));
                Call(monitor, "Tick", null, EventArgs.Empty);
                Check(store.Load().PracticeRequired, "crossing the configured minute requires practice");
                Cover cover = Practice(monitor);
                Check(cover.TopMost && cover.Bounds == Screen.PrimaryScreen.Bounds, "practice covers monitor");
                cover.Close();
                Check(!cover.IsDisposed, "ordinary window close keeps practice open");
                Answer(cover, "wrong");
                Check(store.Load().CompletedSyllables == 0, "incorrect pinyin does not advance");
                Check(KeyAnswer(cover, "qiu", Keys.Enter), "Enter confirms in the input box");
                Check(KeyAnswer(cover, "feng", Keys.Space), "Space confirms in the input box");
                Check(store.Load().CompletedSyllables == 2, "correct answers persist");
                SavePreview(cover, "practice-preview.png");
            }
            using (var monitor = new MonitorApplication(store, value => { throw new Exception("Unexpected startup registry write"); }))
            {
                Field<System.Windows.Forms.Timer>(monitor, "timer").Stop();
                Call(monitor, "Tick", null, EventArgs.Empty);
                Check(store.Load().PracticeRequired && store.Load().CompletedSyllables == 2, "restart restores pending practice");
                Cover cover = Practice(monitor);
                Answer(cover, "chui");
                Check(Field<Button>(cover, "hintButton").Visible, "second half uses recall and offers a hint");
                Answer(cover, "guo");
                Answer(cover, "tian");
                Answer(cover, "ye");
                Session finished = store.Load();
                Check(cover.IsDisposed && !finished.PracticeRequired && finished.RoundMilliseconds == 0 &&
                    finished.TodayMilliseconds(DateTime.Today) >= 920, "completing practice unlocks and preserves today's total");
            }
            using (var prompt = new PinPrompt(session.Settings))
            {
                prompt.Show();
                foreach (Control control in prompt.Controls)
                {
                    TextBox input = control as TextBox;
                    if (input != null) input.Text = "768421";
                }
                ((Button)prompt.AcceptButton).PerformClick();
                Check(prompt.DialogResult == DialogResult.OK, "PIN dialog accepts the parent code");
            }
            return 0;
        }
        catch (Exception error)
        {
            File.AppendAllText("verify.log", error + Environment.NewLine);
            return 1;
        }
    }

    private static void VerifyBankAndSelection()
    {
        List<PracticeLine> bank = Exercise.Import(Path.GetFullPath("../../outputs/拼音题库模板.csv"));
        Check(bank.Count == 5 && bank[2].Pinyin.Contains("lǜ"), "UTF-8 template imports all rows and tone marks");
        var orders = new HashSet<string>();
        for (int sample = 0; sample < 12; sample++)
        {
            List<PracticeLine> deck = Exercise.Draw(bank, 23);
            orders.Add(string.Join("|", deck.ConvertAll(item => item.Text)));
            Check(new HashSet<PracticeLine>(deck.GetRange(0, 5)).Count == 5, "bank samples without repeating before exhaustion");
        }
        Check(orders.Count > 1, "rounds shuffle the same imported bank");
        string invalid = Path.GetFullPath("invalid-verification.csv");
        File.WriteAllText(invalid, "汉字,拼音\n秋风,qiu");
        bool rejected = false;
        try { Exercise.Import(invalid); }
        catch (FormatException) { rejected = true; }
        Check(rejected, "wrong syllable counts are rejected before saving");
        var alternating = new Session();
        alternating.Settings.LessonMode = LessonMode.Alternating;
        alternating.Settings.VideoPaths.Add(Path.GetFullPath("fixture-lesson.mp4"));
        alternating.Settings.VideoPaths.Add(Path.GetFullPath("second.mp4"));
        alternating.Settings.LimitMinutes = 1;
        Pin.Set(alternating.Settings, "768421");
        alternating.RecordPlay(DateTime.Now, 60000);
        Check(alternating.ActiveLesson == LessonKind.Typing, "alternating mode starts with typing");
        alternating.EndPractice();
        alternating.RecordPlay(DateTime.Now, 60000);
        Check(alternating.ActiveLesson == LessonKind.Video && alternating.ActiveVideo.EndsWith("fixture-lesson.mp4"),
            "alternating mode selects first video on the next round");
        alternating.EndPractice();
        alternating.RecordPlay(DateTime.Now, 60000);
        alternating.EndPractice();
        alternating.RecordPlay(DateTime.Now, 60000);
        Check(alternating.ActiveLesson == LessonKind.Video && alternating.ActiveVideo.EndsWith("second.mp4"),
            "video playlist advances in order");
    }

    private static void VerifyCameraAndVideo()
    {
        var presence = new VideoPresence();
        Check(!presence.CanPlay(0), "video starts paused without presence");
        presence.Observe(true, 50);
        Check(presence.CanPlay(100) && !presence.CanPlay(1600), "stale camera observation fails closed");
        presence.Observe(false, 1700);
        Check(!presence.CanPlay(1700), "absence pauses without a grace period");
        var detector = CameraPresence.Complete(FaceDetector.CreateAsync()).GetAwaiter().GetResult();
        var formats = FaceDetector.GetSupportedBitmapPixelFormats();
        using (var blank = new SoftwareBitmap(formats[0], 320, 240))
        {
            var faces = CameraPresence.Complete(detector.DetectFacesAsync(blank)).GetAwaiter().GetResult();
            Check(faces.Count == 0, "Windows camera analysis finds no face in a blank frame");
        }

        var session = new Session
        {
            ActiveVideo = Path.GetFullPath("fixture-lesson.mp4"),
            ActiveLesson = LessonKind.Video,
            PracticeRequired = true,
            VideoPositionMilliseconds = 600
        };
        bool ended = false;
        int checkpoints = 0;
        using (var host = new Form { Width = 820, Height = 540 })
        using (var video = new VideoLesson(session, () => checkpoints++, () => ended = true, () => {}) { Dock = DockStyle.Fill })
        {
            host.Controls.Add(video);
            host.Show();
            var player = Field<NativePlayer>(video, "player");
            player.Source = new Uri(session.ActiveVideo);
            player.Pause();
            Check(WaitFor(() => Field<bool>(video, "ready"), 6000), "Windows MP4 opens with a resumable video position");
            Check(WaitFor(() => player.Position.TotalMilliseconds >= 570, 1200), "video resumes at saved position");
            double before = player.Position.TotalMilliseconds;
            WaitFor(() => false, 250);
            Check(Math.Abs(player.Position.TotalMilliseconds - before) < 100, "video does not play before presence");

            Call(video, "Apply", true);
            Check(WaitFor(() => player.Position.TotalMilliseconds > before + 250, 1600), "video advances when presence resumes");
            Call(video, "Apply", true);
            Call(video, "Apply", false);
            double checkpoint = session.VideoPositionMilliseconds;
            WaitFor(() => false, 350);
            Check(Math.Abs(player.Position.TotalMilliseconds - checkpoint) < 120 && checkpoints > 0 && !ended,
                "absence holds the video and saves the verified position without unlocking");

            var watcher = Field<VideoPresence>(video, "presence");
            var watchClock = Field<Stopwatch>(video, "clock");
            watcher.Observe(true, watchClock.ElapsedMilliseconds);
            Call(video, "Apply", true);
            Check(WaitFor(() =>
            {
                watcher.Observe(true, watchClock.ElapsedMilliseconds);
                return ended;
            }, 6500), "watching the remaining video raises completion");
        }
    }

    private static bool WaitFor(Func<bool> condition, int limit)
    {
        Stopwatch stopwatch = Stopwatch.StartNew();
        while (stopwatch.ElapsedMilliseconds < limit)
        {
            Application.DoEvents();
            if (condition()) return true;
            Thread.Sleep(15);
        }
        return condition();
    }

    private static void SampleGameWindow(Settings settings, int processId)
    {
        using (Process game = Process.GetProcessById(processId))
        {
            Check(game.WaitForInputIdle(5000), "fixture opens a Windows window");
            WindowChoice option = Native.Windows().Find(item => item.Path == settings.GamePath && item.Title.Contains("斗地主"));
            Check(option != null, "window picker reads real process path and window title");
            IntPtr gameWindow = FindWindow(null, option.Title);
            Check(gameWindow != IntPtr.Zero && Native.MatchesGame(gameWindow, settings),
                "game matches executable and window title");
            settings.TitleKeyword = "其他窗口";
            Check(!Native.MatchesGame(gameWindow, settings), "shared process title filter");
            settings.TitleKeyword = "斗地主";
        }
    }

    private static Cover Practice(MonitorApplication monitor)
    {
        return Field<List<Cover>>(monitor, "covers").Find(item => item.HasPractice);
    }

    private static void Answer(Cover cover, string text)
    {
        Field<TextBox>(cover, "input").Text = text;
        Call(cover, "Submit");
    }

    private static bool KeyAnswer(Cover cover, string text, Keys key)
    {
        cover.ActiveControl = Field<TextBox>(cover, "input");
        Field<TextBox>(cover, "input").Text = text;
        MethodInfo method = typeof(Cover).GetMethod("ProcessCmdKey", BindingFlags.Instance | BindingFlags.NonPublic);
        return (bool)method.Invoke(cover, new object[] { new Message(), key });
    }

    private static void SavePreview(Form form, string path)
    {
        Application.DoEvents();
        using (var image = new Bitmap(form.ClientSize.Width, form.ClientSize.Height))
        {
            form.DrawToBitmap(image, new Rectangle(Point.Empty, image.Size));
            image.Save(path);
        }
    }

    private static T Field<T>(object value, string field)
    {
        return (T)value.GetType().GetField(field, BindingFlags.Instance | BindingFlags.NonPublic).GetValue(value);
    }

    private static void SetField(object value, string field, object replacement)
    {
        value.GetType().GetField(field, BindingFlags.Instance | BindingFlags.NonPublic).SetValue(value, replacement);
    }

    private static void Call(object value, string method, params object[] arguments)
    {
        value.GetType().GetMethod(method, BindingFlags.Instance | BindingFlags.NonPublic).Invoke(value, arguments);
    }

    private static void Check(bool condition, string message)
    {
        if (!condition) throw new Exception("FAIL: " + message);
        File.AppendAllText("verify.log", "PASS: " + message + Environment.NewLine);
    }
}
