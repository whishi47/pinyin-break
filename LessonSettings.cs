using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Windows.Forms;

namespace PinyinBreak
{
    internal sealed class LessonSettings : Form
    {
        private readonly ComboBox modes;
        private readonly ListBox videos;
        private readonly Label bankSummary;
        private readonly Label feedback;
        public LessonMode Mode { get { return (LessonMode)modes.SelectedIndex; } }
        public List<PracticeLine> Bank { get; private set; }
        public List<string> Videos { get { return videos.Items.Cast<string>().ToList(); } }

        public LessonSettings(LessonMode mode, List<PracticeLine> bank, List<string> paths)
        {
            Bank = new List<PracticeLine>(bank);
            Text = "题库和视频 · " + Program.Name;
            ClientSize = new Size(650, 485);
            AutoScaleMode = AutoScaleMode.Dpi;
            Font = Theme.Font(10);
            BackColor = Theme.Paper;
            StartPosition = FormStartPosition.CenterParent;
            MinimizeBox = false;
            MaximizeBox = false;
            ShowInTaskbar = false;
            MinimumSize = new Size(525, 380);
            var body = new TableLayoutPanel
            {
                Dock = DockStyle.Fill, AutoScroll = true, ColumnCount = 1, Padding = new Padding(19, 10, 19, 12)
            };
            body.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            Controls.Add(body);
            Add(body, Theme.Label("到时执行的任务", 12, Theme.Ink, true));
            modes = new ComboBox { DropDownStyle = ComboBoxStyle.DropDownList, Width = 245, AccessibleName = "到时执行的任务" };
            foreach (LessonMode option in Enum.GetValues(typeof(LessonMode))) modes.Items.Add(ModeLabel(option));
            modes.SelectedIndex = (int)mode;
            Add(body, modes);
            Add(body, Theme.Label("打字题库", 12, Theme.Ink, true));
            var bankButtons = new FlowLayoutPanel { Dock = DockStyle.Fill, AutoSize = true };
            Button load = Theme.Button("导入题库");
            load.Click += (sender, args) => Import();
            Button reset = Theme.Button("使用内置题库");
            reset.Click += (sender, args) =>
            {
                Bank.Clear();
                RefreshBank();
                feedback.Text = "";
            };
            bankSummary = Theme.Label("", 9, Theme.Muted);
            bankSummary.Margin = new Padding(10, 9, 0, 0);
            bankButtons.Controls.AddRange(new Control[] { load, reset, bankSummary });
            Add(body, bankButtons);
            RefreshBank();
            Add(body, Theme.Label("用表格填写汉字和拼音两列，每行 1–6 个字；导入后随机抽取。", 9, Theme.Muted));

            Add(body, Theme.Label("本地视频（按列表顺序轮换）", 12, Theme.Ink, true));
            videos = new ListBox { Dock = DockStyle.Fill, Height = 98, IntegralHeight = false, HorizontalScrollbar = true };
            foreach (string path in paths) videos.Items.Add(path);
            Add(body, videos);
            var videoButtons = new FlowLayoutPanel { Dock = DockStyle.Fill, AutoSize = true };
            Button addVideo = Theme.Button("添加 MP4");
            addVideo.Click += (sender, args) => AddVideos();
            Button remove = Theme.Button("移除所选");
            remove.Enabled = false;
            remove.Click += (sender, args) => { if (videos.SelectedIndex >= 0) videos.Items.RemoveAt(videos.SelectedIndex); };
            videos.SelectedIndexChanged += (sender, args) => remove.Enabled = videos.SelectedIndex >= 0;
            videoButtons.Controls.AddRange(new Control[] { addVideo, remove });
            Add(body, videoButtons);

            feedback = Theme.Label("", 9, Theme.Error);
            Add(body, feedback);
            var actions = new FlowLayoutPanel { Dock = DockStyle.Fill, AutoSize = true };
            Button save = Theme.Button("确定", true);
            save.Click += (sender, args) => Confirm();
            Button cancel = Theme.Button("取消");
            cancel.DialogResult = DialogResult.Cancel;
            actions.Controls.AddRange(new Control[] { save, cancel });
            Add(body, actions);
            AcceptButton = save;
            CancelButton = cancel;
        }

        public static string ModeLabel(LessonMode mode)
        {
            switch (mode)
            {
                case LessonMode.Video: return "看视频";
                case LessonMode.Alternating: return "打字 / 视频交替";
                default: return "拼音打字";
            }
        }

        private static void Add(TableLayoutPanel body, Control control)
        {
            control.Margin = new Padding(0, 3, 0, 0);
            int row = body.RowCount++;
            body.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            body.Controls.Add(control, 0, row);
        }

        private void RefreshBank()
        {
            bankSummary.Text = Bank.Count == 0 ? "当前用内置题库" : "已导入 " + Bank.Count + " 条";
        }

        private void Import()
        {
            using (var picker = new OpenFileDialog
            {
                Filter = "题库文件 (*.csv;*.tsv;*.txt)|*.csv;*.tsv;*.txt", Title = "导入 UTF-8 题库"
            })
            {
                if (picker.ShowDialog(this) != DialogResult.OK) return;
                try
                {
                    Bank = Exercise.Import(picker.FileName);
                    RefreshBank();
                    feedback.Text = "";
                }
                catch (Exception error)
                {
                    feedback.Text = error.Message;
                }
            }
        }

        private void AddVideos()
        {
            using (var picker = new OpenFileDialog
            {
                Filter = "MP4 视频 (*.mp4)|*.mp4", Title = "选择本地学习视频", Multiselect = true
            })
            {
                if (picker.ShowDialog(this) != DialogResult.OK) return;
                var seen = new HashSet<string>(Videos, StringComparer.OrdinalIgnoreCase);
                foreach (string file in picker.FileNames)
                {
                    if (new Uri(file).IsUnc)
                    {
                        feedback.Text = "请先把视频复制到孩子电脑上的本地文件夹。";
                        continue;
                    }
                    if (seen.Add(file)) videos.Items.Add(file);
                }
            }
        }

        private void Confirm()
        {
            if (Mode != LessonMode.Typing && (videos.Items.Count == 0 || Videos.Any(path => !File.Exists(path))))
            {
                feedback.Text = "视频模式至少需要一段可访问的本地 MP4，请检查列表。";
                return;
            }
            DialogResult = DialogResult.OK;
        }
    }
}
