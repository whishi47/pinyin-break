using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Net;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows.Forms;

namespace PinyinBreak
{
    internal static class Theme
    {
        public static readonly Color Paper = Color.FromArgb(248, 247, 240);
        public static readonly Color Ink = Color.FromArgb(30, 52, 44);
        public static readonly Color Muted = Color.FromArgb(78, 99, 88);
        public static readonly Color Green = Color.FromArgb(30, 105, 76);
        public static readonly Color Mint = Color.FromArgb(229, 241, 225);
        public static readonly Color Line = Color.FromArgb(206, 218, 205);
        public static readonly Color Error = Color.FromArgb(161, 55, 42);

        public static Font Font(float size, FontStyle style = FontStyle.Regular)
        {
            return new Font("Microsoft YaHei UI", size, style, GraphicsUnit.Point);
        }

        public static Label Label(string text, float size, Color color, bool bold = false)
        {
            return new Label
            {
                Text = text, AutoSize = true, ForeColor = color,
                Font = Font(size, bold ? FontStyle.Bold : FontStyle.Regular)
            };
        }

        public static Button Button(string text, bool primary = false)
        {
            var button = new Button
            {
                Text = text, AutoSize = true, MinimumSize = new Size(100, 34),
                FlatStyle = FlatStyle.Flat, BackColor = primary ? Green : Color.White,
                ForeColor = primary ? Color.White : Ink, Cursor = Cursors.Hand
            };
            button.FlatAppearance.BorderColor = primary ? Green : Line;
            button.FlatAppearance.MouseOverBackColor = primary ? Color.FromArgb(24, 89, 65) : Mint;
            return button;
        }

        public static string Duration(int milliseconds)
        {
            int seconds = milliseconds / 1000;
            return string.Format("{0} 分 {1:00} 秒", seconds / 60, seconds % 60);
        }
    }

    internal static class GameTarget
    {
        public static string DefaultShortcut()
        {
            string desktop = Environment.GetFolderPath(Environment.SpecialFolder.CommonDesktopDirectory);
            string shortcut = Path.Combine(desktop, "JJ斗地主.lnk");
            return File.Exists(shortcut) ? shortcut : "";
        }

        public static string Resolve(string selection)
        {
            string file = selection.Trim().Trim('"', '“', '”');
            if (!File.Exists(file)) return "";
            if (string.Equals(Path.GetExtension(file), ".lnk", StringComparison.OrdinalIgnoreCase))
            {
                // 仅解析快捷方式的目标文件，避免执行启动参数或在设置时打开游戏。
                try
                {
                    dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell", true));
                    dynamic link = shell.CreateShortcut(Path.GetFullPath(file));
                    file = Environment.ExpandEnvironmentVariables((string)link.TargetPath);
                }
                catch (COMException) { return ""; }
                catch (TypeLoadException) { return ""; }
                catch (UnauthorizedAccessException) { return ""; }
            }
            if (!File.Exists(file) || !string.Equals(Path.GetExtension(file), ".exe", StringComparison.OrdinalIgnoreCase))
                return "";
            return Path.GetFullPath(file);
        }
    }

    internal sealed class Dashboard : Form
    {
        private readonly Session session;
        private readonly Action<Settings> save;
        private readonly Label today;
        private readonly Label round;
        private TextBox path;
        private TextBox title;
        private NumericUpDown minutes;
        private NumericUpDown length;
        private TextBox pin;
        private TextBox confirmation;
        private CheckBox enabled;
        private CheckBox autoStart;
        private Label error;
        private Label lessonSummary;
        private LessonMode lessonMode;
        private List<PracticeLine> questionBank;
        private List<string> videoPaths;
        private string pairingCode;
        private Button pairingButton;
        public readonly bool Editing;

        public Dashboard(Session session, bool edit, Action<Settings> save, Action openSettings)
        {
            this.session = session;
            this.save = save;
            Editing = edit;
            Text = edit ? "家长设置 · " + Program.Name : Program.Name;
            Font = Theme.Font(10);
            AutoScaleMode = AutoScaleMode.Dpi;
            StartPosition = FormStartPosition.CenterScreen;
            ClientSize = new Size(690, edit ? 710 : 330);
            MinimumSize = new Size(555, 320);
            MaximizeBox = false;
            BackColor = Theme.Paper;
            ForeColor = Theme.Ink;

            var body = new TableLayoutPanel
            {
                Dock = DockStyle.Fill, AutoScroll = true, ColumnCount = 1,
                Padding = new Padding(24, 16, 24, 16)
            };
            body.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            Controls.Add(body);
            Add(body, Theme.Label(Program.Name, 25, Theme.Ink, true), 0);
            Add(body, Theme.Label(edit ? "家长设置" : "游戏用时", 11, Theme.Muted), 6);

            var totals = new TableLayoutPanel
            {
                ColumnCount = 2, AutoSize = true, Dock = DockStyle.Fill, BackColor = Theme.Mint,
                Padding = new Padding(13, 8, 13, 8)
            };
            totals.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50));
            totals.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50));
            totals.Controls.Add(Theme.Label("今天累计", 9, Theme.Muted), 0, 0);
            totals.Controls.Add(Theme.Label("本轮已用", 9, Theme.Muted), 1, 0);
            today = Theme.Label("", 18, Theme.Ink, true);
            round = Theme.Label("", 18, Theme.Ink, true);
            totals.Controls.Add(today, 0, 1);
            totals.Controls.Add(round, 1, 1);
            Add(body, totals, 14);
            if (edit)
            {
                AddSettings(body);
            }
            else
            {
                Settings settings = session.Settings;
                string gameName = string.IsNullOrEmpty(settings.GamePath) ? "待选择" : Path.GetFileName(settings.GamePath);
                Add(body, Theme.Label("游戏  " + gameName + "    ·    每轮 " + settings.LimitMinutes + " 分钟",
                    11, Theme.Ink), 11);
                string status = !Pin.IsConfigured(settings) ? "请先选择游戏并设置家长 PIN。" :
                    settings.Enabled ? "计时已开启，仅统计游戏窗口在前台的时间。" : "计时已暂停。";
                Add(body, Theme.Label(status, 10, Theme.Muted), 9);
                Button button = Theme.Button("家长设置", true);
                button.Click += (sender, args) => openSettings();
                Add(body, button, 17);
            }
            UpdateAmounts();
        }

        public void UpdateAmounts()
        {
            string todayText = Theme.Duration(session.TodayMilliseconds(DateTime.Now));
            string roundText = Theme.Duration(session.RoundMilliseconds);
            if (today.Text != todayText) today.Text = todayText;
            if (round.Text != roundText) round.Text = roundText;
        }

        private static void Add(TableLayoutPanel body, Control control, int gap)
        {
            control.Margin = new Padding(0, gap, 0, 0);
            int row = body.RowCount++;
            body.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            body.Controls.Add(control, 0, row);
        }

        private void AddSettings(TableLayoutPanel body)
        {
            Settings current = session.Settings;
            lessonMode = current.LessonMode;
            questionBank = new List<PracticeLine>(current.QuestionBank);
            videoPaths = new List<string>(current.VideoPaths);
            pairingCode = current.PairingCode;
            Add(body, Theme.Label("计时程序或桌面快捷方式", 11, Theme.Ink, true), 12);
            var target = new TableLayoutPanel { ColumnCount = 3, Dock = DockStyle.Fill, AutoSize = true };
            target.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            target.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
            target.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
            string selection = string.IsNullOrEmpty(current.GamePath) ? GameTarget.DefaultShortcut() : current.GamePath;
            path = new TextBox { Text = selection, Dock = DockStyle.Fill,
                Margin = new Padding(0, 5, 8, 0), AccessibleName = "斗地主程序路径" };
            Button choose = Theme.Button("从窗口选择");
            Button browse = Theme.Button("浏览程序");
            choose.Click += (sender, args) => SelectWindow();
            browse.Click += (sender, args) =>
            {
                using (var picker = new OpenFileDialog
                {
                    Filter = "程序或快捷方式 (*.exe;*.lnk)|*.exe;*.lnk", DereferenceLinks = false,
                    Title = "选择游戏程序或快捷方式"
                })
                {
                    if (picker.ShowDialog(this) == DialogResult.OK)
                    {
                        path.Text = picker.FileName;
                        title.Clear();
                    }
                }
            };
            target.Controls.Add(path, 0, 0);
            target.Controls.Add(choose, 1, 0);
            target.Controls.Add(browse, 2, 0);
            Add(body, target, 4);
            var targetHint = Theme.Label("", 9, Theme.Muted);
            Action showTarget = () =>
            {
                string resolved = GameTarget.Resolve(path.Text);
                targetHint.Text = resolved.Length == 0 ? "请选择程序，或打开游戏后点「从窗口选择」。"
                    : "计时目标为 " + Path.GetFileName(resolved) + "。进入牌桌后若未计时，请从窗口重新选择。";
            };
            showTarget();
            path.Leave += (sender, args) => showTarget();
            browse.Click += (sender, args) => showTarget();
            choose.Click += (sender, args) => showTarget();
            Add(body, targetHint, 2);
            title = new TextBox { Text = current.TitleKeyword, Dock = DockStyle.Fill, MaxLength = 120 };
            Add(body, Theme.Label("窗口标题关键词（共用大厅或浏览器时填写，例如“斗地主”）", 9, Theme.Muted), 6);
            Add(body, title, 4);

            var limits = TwoColumns();
            minutes = new NumericUpDown { Minimum = 1, Maximum = 240, Value = current.LimitMinutes, Width = 118 };
            length = new NumericUpDown { Minimum = 6, Maximum = 96, Value = current.PracticeLength, Width = 118 };
            AddField(limits, 0, "每轮游戏分钟数", minutes);
            AddField(limits, 1, "每轮练习字数", length);
            Add(body, limits, 14);

            var lessons = new FlowLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, WrapContents = true };
            Button changeLessons = Theme.Button("题库和视频");
            lessonSummary = Theme.Label("", 9, Theme.Muted);
            lessonSummary.Margin = new Padding(8, 10, 0, 0);
            changeLessons.Click += (sender, args) =>
            {
                using (var editor = new LessonSettings(lessonMode, questionBank, videoPaths))
                {
                    if (editor.ShowDialog(this) != DialogResult.OK) return;
                    lessonMode = editor.Mode;
                    questionBank = editor.Bank;
                    videoPaths = editor.Videos;
                    UpdateLessonSummary();
                }
            };
            lessons.Controls.Add(changeLessons);
            lessons.Controls.Add(lessonSummary);
            pairingButton = Theme.Button(string.IsNullOrEmpty(pairingCode) ? "连接家长后台" : "家长后台已配对");
            pairingButton.Click += (sender, args) => EditPairing();
            lessons.Controls.Add(pairingButton);
            Add(body, lessons, 9);
            UpdateLessonSummary();

            var passwords = TwoColumns();
            pin = new TextBox { UseSystemPasswordChar = true, MaxLength = 12, Width = 165 };
            confirmation = new TextBox { UseSystemPasswordChar = true, MaxLength = 12, Width = 165 };
            AddField(passwords, 0, Pin.IsConfigured(current) ? "新家长 PIN（留空沿用）" : "家长 PIN（6–12 位数字）", pin);
            AddField(passwords, 1, "确认 PIN", confirmation);
            Add(body, passwords, 13);

            var toggles = TwoColumns();
            enabled = new CheckBox { Text = "启用游戏计时", Checked = current.Enabled, AutoSize = true };
            autoStart = new CheckBox { Text = "登录 Windows 时启动", Checked = current.StartWithWindows, AutoSize = true };
            toggles.Controls.Add(enabled, 0, 0);
            toggles.Controls.Add(autoStart, 1, 0);
            Add(body, toggles, 14);
            error = Theme.Label("", 9, Theme.Error);
            Add(body, error, 6);
            Button saveButton = Theme.Button("保存设置", true);
            saveButton.Click += (sender, args) => Commit();
            Add(body, saveButton, 6);
        }

        private void UpdateLessonSummary()
        {
            string bank = questionBank.Count == 0 ? "内置题库" : "自定义 " + questionBank.Count + " 条";
            lessonSummary.Text = LessonSettings.ModeLabel(lessonMode) + "  ·  " + bank + "  ·  " + videoPaths.Count + " 段视频";
        }

        private void EditPairing()
        {
            using (var prompt = new Form
            {
                Text = "连接家长后台", Font = Theme.Font(10), BackColor = Theme.Paper,
                ClientSize = new Size(540, 205), StartPosition = FormStartPosition.CenterParent,
                AutoScaleMode = AutoScaleMode.Dpi, MinimizeBox = false, MaximizeBox = false,
                ShowInTaskbar = false, FormBorderStyle = FormBorderStyle.FixedDialog
            })
            {
                var label = Theme.Label("在家长后台点「连接孩子电脑」，输入 8 位数字配对码。", 10, Theme.Ink);
                label.Location = new Point(18, 18);
                var input = new TextBox
                {
                    Location = new Point(20, 52), Width = 496, MaxLength = 512,
                    AccessibleName = "8 位数字配对码或完整配对码"
                };
                input.TextChanged += (sender, args) => input.UseSystemPasswordChar = input.TextLength > 8;
                Label message = Theme.Label("", 9, Theme.Error);
                message.Location = new Point(18, 90);
                Button confirm = Theme.Button("连接", true);
                confirm.Location = new Point(19, 130);
                Button disconnect = Theme.Button("取消配对");
                disconnect.Location = new Point(132, 130);
                disconnect.Enabled = !string.IsNullOrEmpty(pairingCode);
                disconnect.Click += (sender, args) => { input.Clear(); prompt.DialogResult = DialogResult.OK; };
                confirm.Click += async (sender, args) =>
                {
                    string code = input.Text.Trim();
                    bool wasPaired = pairingCode.Length > 0;
                    confirm.Enabled = disconnect.Enabled = input.Enabled = false;
                    message.Text = "正在连接…";
                    try
                    {
                        if (code.Length == 8)
                        {
                            code = await Task.Run(() => Pairing.Enroll(Pairing.ServerIdentity(), code));
                        }
                        else
                        {
                            new Pairing(code);
                        }
                        if (prompt.IsDisposed) return;
                        input.Text = code;
                        prompt.DialogResult = DialogResult.OK;
                    }
                    catch (FormatException failure) { message.Text = failure.Message; }
                    catch (WebException failure)
                    {
                        using (var response = failure.Response as HttpWebResponse)
                        {
                            message.Text = response != null && response.StatusCode == HttpStatusCode.Forbidden
                                ? "配对码有误或已失效，请核对数字或重新生成。"
                                : "无法连接家长后台，请检查网络后重试。";
                        }
                    }
                    finally
                    {
                        if (!prompt.IsDisposed)
                        {
                            confirm.Enabled = input.Enabled = true;
                            disconnect.Enabled = wasPaired;
                        }
                    }
                };
                prompt.Controls.AddRange(new Control[] { label, input, message, confirm, disconnect });
                prompt.AcceptButton = confirm;
                if (prompt.ShowDialog(this) == DialogResult.OK)
                {
                    pairingCode = input.Text.Trim();
                    pairingButton.Text = pairingCode.Length == 0 ? "连接家长后台" : "已配对，待保存";
                }
            }
        }

        private static TableLayoutPanel TwoColumns()
        {
            var table = new TableLayoutPanel { ColumnCount = 2, AutoSize = true, Dock = DockStyle.Fill };
            table.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50));
            table.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50));
            return table;
        }

        private static void AddField(TableLayoutPanel table, int column, string label, Control field)
        {
            field.AccessibleName = label;
            table.Controls.Add(Theme.Label(label, 10, Theme.Ink), column, 0);
            table.Controls.Add(field, column, 1);
        }

        private void SelectWindow()
        {
            using (var picker = new Form
            {
                Text = "选择已打开的游戏窗口", Font = Theme.Font(10), StartPosition = FormStartPosition.CenterParent,
                AutoScaleMode = AutoScaleMode.Dpi, ClientSize = new Size(580, 340),
                MinimizeBox = false, MaximizeBox = false, ShowInTaskbar = false, BackColor = Theme.Paper
            })
            {
                var list = new ListBox { Dock = DockStyle.Fill, IntegralHeight = false, HorizontalScrollbar = true };
                foreach (WindowChoice option in Native.Windows()) list.Items.Add(option);
                var footer = new FlowLayoutPanel { Dock = DockStyle.Bottom, Height = 46, Padding = new Padding(8, 3, 8, 0) };
                Button confirm = Theme.Button("选中此窗口", true);
                confirm.Enabled = false;
                confirm.Click += (sender, args) => picker.DialogResult = DialogResult.OK;
                list.SelectedIndexChanged += (sender, args) => confirm.Enabled = list.SelectedItem != null;
                list.DoubleClick += (sender, args) => { if (confirm.Enabled) picker.DialogResult = DialogResult.OK; };
                footer.Controls.Add(confirm);
                Button refresh = Theme.Button("刷新窗口");
                refresh.Click += (sender, args) =>
                {
                    list.Items.Clear();
                    foreach (WindowChoice option in Native.Windows()) list.Items.Add(option);
                };
                footer.Controls.Add(refresh);
                picker.Controls.Add(list);
                picker.Controls.Add(footer);
                picker.AcceptButton = confirm;
                if (picker.ShowDialog(this) == DialogResult.OK && list.SelectedItem is WindowChoice)
                {
                    var selected = (WindowChoice)list.SelectedItem;
                    path.Text = selected.Path;
                    title.Text = selected.Title.IndexOf("斗地主", StringComparison.Ordinal) >= 0 ? "斗地主" : "";
                }
            }
        }

        private void Commit()
        {
            string resolved = GameTarget.Resolve(path.Text);
            if (resolved.Length == 0)
            {
                error.Text = "无法识别游戏程序。请进入牌桌后点「从窗口选择」。";
                return;
            }
            if ((pin.TextLength != 0 || confirmation.TextLength != 0 || !Pin.IsConfigured(session.Settings)) &&
                (!Pin.IsValid(pin.Text) || pin.Text != confirmation.Text))
            {
                error.Text = "请输入两次相同的 PIN，长度为 6–12 位数字。";
                return;
            }
            var value = new Settings
            {
                GamePath = resolved, TitleKeyword = title.Text.Trim(), LimitMinutes = (int)minutes.Value,
                PracticeLength = (int)length.Value, Enabled = enabled.Checked, StartWithWindows = autoStart.Checked,
                PinSalt = session.Settings.PinSalt, PinHash = session.Settings.PinHash,
                LessonMode = lessonMode, QuestionBank = questionBank, VideoPaths = videoPaths, PairingCode = pairingCode
            };
            try
            {
                if (pin.TextLength != 0) Pin.Set(value, pin.Text);
                save(value);
                Close();
            }
            catch (Exception failure)
            {
                error.Text = "保存设置失败。 " + failure.Message;
            }
        }
    }

    internal sealed class PinPrompt : Form
    {
        private static int failures;
        private static DateTime retryAfter;

        public PinPrompt(Settings settings)
        {
            Text = "家长验证";
            Font = Theme.Font(10);
            AutoScaleMode = AutoScaleMode.Dpi;
            ClientSize = new Size(355, 170);
            StartPosition = FormStartPosition.CenterParent;
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MinimizeBox = false;
            MaximizeBox = false;
            ShowInTaskbar = false;
            TopMost = true;
            BackColor = Theme.Paper;
            var label = Theme.Label("输入家长 PIN", 13, Theme.Ink, true);
            label.Location = new Point(21, 17);
            var input = new TextBox { Location = new Point(23, 51), Width = 307, MaxLength = 12, UseSystemPasswordChar = true };
            Label status = Theme.Label("", 9, Theme.Error);
            status.Location = new Point(21, 83);
            Button confirm = Theme.Button("验证", true);
            confirm.Location = new Point(22, 117);
            Button cancel = Theme.Button("取消");
            cancel.Location = new Point(131, 117);
            cancel.DialogResult = DialogResult.Cancel;
            confirm.Click += (sender, args) =>
            {
                if (DateTime.UtcNow < retryAfter)
                {
                    status.Text = "尝试次数过多，请等待约 30 秒后重试。";
                    return;
                }
                if (Pin.Verify(settings, input.Text))
                {
                    failures = 0;
                    DialogResult = DialogResult.OK;
                    return;
                }
                failures++;
                if (failures % 5 == 0) retryAfter = DateTime.UtcNow.AddSeconds(30);
                status.Text = "PIN 不正确。";
                input.SelectAll();
            };
            Controls.AddRange(new Control[] { label, input, status, confirm, cancel });
            AcceptButton = confirm;
            CancelButton = cancel;
            ActiveControl = input;
        }
    }
}
