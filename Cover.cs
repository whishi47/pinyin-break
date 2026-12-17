using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

namespace PinyinBreak
{
    internal sealed class Cover : Form
    {
        private static readonly string[] KeyboardRows = { "QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM" };
        private readonly Session session;
        private readonly Action recordAnswer;
        private readonly TextBox input;
        private readonly Button parentButton;
        private readonly Button hintButton;
        private readonly VideoLesson video;
        private bool released;
        private bool reveal;
        private string feedback = "";
        private float scale;
        private float originX;
        private float originY;
        public readonly bool HasPractice;

        public Cover(Rectangle bounds, bool hasPractice, Session session, Action recordAnswer, Action parentRelease,
            Action recordVideo, Action finishVideo)
        {
            this.session = session;
            this.recordAnswer = recordAnswer;
            HasPractice = hasPractice;
            Text = (session.ActiveLesson == LessonKind.Video ? "视频学习" : "拼音练习") + " · " + Program.Name;
            FormBorderStyle = FormBorderStyle.None;
            StartPosition = FormStartPosition.Manual;
            Bounds = bounds;
            ShowInTaskbar = false;
            TopMost = true;
            DoubleBuffered = true;
            KeyPreview = true;
            BackColor = Theme.Paper;
            if (hasPractice && session.ActiveLesson == LessonKind.Video)
            {
                video = new VideoLesson(session, recordVideo, finishVideo, parentRelease) { Dock = DockStyle.Fill };
                Controls.Add(video);
                Shown += (sender, args) => video.Begin();
            }
            else if (hasPractice)
            {
                input = new TextBox
                {
                    AccessibleName = "当前汉字的拼音", MaxLength = 12, ShortcutsEnabled = false,
                    ImeMode = ImeMode.Disable, BorderStyle = BorderStyle.FixedSingle, ForeColor = Theme.Ink
                };
                input.KeyPress += FilterKeys;
                input.TextChanged += (sender, args) => Invalidate();
                parentButton = Theme.Button("家长解锁");
                parentButton.Click += (sender, args) => { parentRelease(); if (!IsDisposed) input.Focus(); };
                hintButton = Theme.Button("查看拼音");
                hintButton.Click += (sender, args) => Reveal();
                Controls.AddRange(new Control[] { input, parentButton, hintButton });
                HighlightStage();
            }
            PlaceControls();
        }

        private bool Recall { get { return session.CompletedSyllables >= session.Settings.PracticeLength / 2; } }

        protected override bool ShowWithoutActivation { get { return !HasPractice; } }

        public void FocusPractice()
        {
            if (!HasPractice) return;
            Activate();
            if (input != null) input.Focus();
        }

        public void ParentDialog(bool show)
        {
            if (video != null) video.ParentDialog(show);
        }

        public void Release()
        {
            released = true;
            Close();
        }

        protected override void OnFormClosing(FormClosingEventArgs args)
        {
            if (!released && args.CloseReason == CloseReason.UserClosing) args.Cancel = true;
            base.OnFormClosing(args);
        }

        protected override void OnResize(EventArgs args)
        {
            base.OnResize(args);
            PlaceControls();
        }

        private void PlaceControls()
        {
            scale = Math.Max(0.1f, Math.Min(ClientSize.Width / 880f, ClientSize.Height / 652f));
            originX = (ClientSize.Width - 824 * scale) / 2;
            originY = (ClientSize.Height - 590 * scale) / 2;
            if (input == null) return;
            SetControl(input, 44, 293, 358, 36, 18);
            SetControl(hintButton, 419, 293, 103, 36, 13);
            SetControl(parentButton, 666, 17, 113, 34, 13);
        }

        private void SetControl(Control control, int x, int y, int width, int height, int textSize)
        {
            Font previous = control.Font;
            control.Font = new Font("Microsoft YaHei UI", textSize * scale, FontStyle.Regular, GraphicsUnit.Pixel);
            if (previous.FontFamily.Name == control.Font.FontFamily.Name && previous.Unit == GraphicsUnit.Pixel)
                previous.Dispose();
            control.Bounds = new Rectangle((int)(originX + x * scale), (int)(originY + y * scale),
                (int)(width * scale), (int)(height * scale));
        }

        protected override bool ProcessCmdKey(ref Message message, Keys keyData)
        {
            if (input == null) return base.ProcessCmdKey(ref message, keyData);
            if (keyData == Keys.F1 && Recall)
            {
                Reveal();
                return true;
            }
            if (ActiveControl == input && (keyData == Keys.Enter || keyData == Keys.Space))
            {
                Submit();
                return true;
            }
            return base.ProcessCmdKey(ref message, keyData);
        }

        private static void FilterKeys(object sender, KeyPressEventArgs args)
        {
            char character = char.ToLowerInvariant(args.KeyChar);
            if (character != '\b' && (character < 'a' || character > 'z')) args.Handled = true;
        }

        private void Reveal()
        {
            reveal = true;
            input.Focus();
            Invalidate();
        }

        private void Submit()
        {
            if (input.TextLength == 0) return;
            Syllable target = Exercise.CurrentLine(session)[Exercise.CurrentIndex(session)];
            if (!string.Equals(input.Text, target.Answer, StringComparison.OrdinalIgnoreCase))
            {
                feedback = "拼音还差一点，请重试。";
                input.Clear();
                Invalidate();
                return;
            }
            feedback = "";
            reveal = false;
            input.Clear();
            recordAnswer();
            if (!IsDisposed) HighlightStage();
        }

        private void HighlightStage()
        {
            hintButton.Visible = Recall;
            ActiveControl = input;
            Invalidate();
        }

        protected override void OnPaint(PaintEventArgs args)
        {
            base.OnPaint(args);
            if (video != null) return;
            Graphics graphics = args.Graphics;
            graphics.TranslateTransform(originX, originY);
            graphics.ScaleTransform(scale, scale);
            graphics.SmoothingMode = SmoothingMode.AntiAlias;
            graphics.TextRenderingHint = System.Drawing.Text.TextRenderingHint.ClearTypeGridFit;
            if (!HasPractice)
            {
                Fill(graphics, Theme.Green, 44, 197, 56, 5);
                string message = session.ActiveLesson == LessonKind.Video ? "正在观看学习视频" : "正在进行拼音练习";
                Draw(graphics, message, 44, 231, 42, Theme.Ink, true);
                Draw(graphics, "请在另一台显示器上完成练习。", 46, 299, 18, Theme.Muted);
                return;
            }
            Draw(graphics, Program.Name, 44, 20, 19, Theme.Green, true);
            Draw(graphics, Recall ? "看汉字，回忆拼音" : "跟着拼音练习", 44, 71, 38, Theme.Ink, true);
            Draw(graphics, "完成练习后，屏幕会自动恢复。", 46, 125, 17, Theme.Muted);
            int total = session.Settings.PracticeLength;
            int completed = session.CompletedSyllables;
            Draw(graphics, string.Format("{0} / {1} 字", completed, total), 677, 125, 17, Theme.Green, true);
            Fill(graphics, Theme.Line, 44, 157, 735, 6);
            Fill(graphics, Theme.Green, 44, 157, 735f * completed / total, 6);

            Syllable[] line = Exercise.CurrentLine(session);
            int active = Exercise.CurrentIndex(session);
            for (int index = 0; index < line.Length; index++)
            {
                int x = 44 + index * 123;
                Color background = index == active ? Theme.Mint : Color.White;
                Tile(graphics, x, 185, 115, 83, background, index == active ? Theme.Green : Theme.Line);
                string pinyin = !Recall || index < active || (index == active && reveal) ? line[index].Pinyin : "· · ·";
                Center(graphics, pinyin, x, 191, 115, 25, 19, Theme.Green, index == active);
                Center(graphics, line[index].Character.ToString(), x, 220, 115, 40, 30,
                    index < active ? Theme.Muted : Theme.Ink, true);
            }
            Draw(graphics, "空格或回车确认", 549, 302, 16, Theme.Muted);
            Draw(graphics, string.IsNullOrEmpty(feedback) ? "输入不带声调的拼音，ü 用 v。" : feedback, 44, 341, 15,
                string.IsNullOrEmpty(feedback) ? Theme.Muted : Theme.Error);

            string answer = line[active].Answer;
            string typed = input.Text;
            char nextKey = (!Recall || reveal) && typed.Length < answer.Length &&
                answer.StartsWith(typed, StringComparison.OrdinalIgnoreCase) ? char.ToUpperInvariant(answer[typed.Length]) : '\0';
            for (int row = 0; row < KeyboardRows.Length; row++)
            {
                string keys = KeyboardRows[row];
                int offset = (735 - keys.Length * 62) / 2;
                for (int column = 0; column < keys.Length; column++)
                {
                    char key = keys[column];
                    int x = 44 + offset + column * 62;
                    int y = 389 + row * 49;
                    bool next = key == nextKey;
                    Tile(graphics, x, y, 54, 41, next ? Theme.Green : Color.White, next ? Theme.Green : Theme.Line);
                    Center(graphics, key.ToString(), x, y, 54, 41, 17, next ? Color.White : Theme.Ink, true);
                }
            }
            bool ready = answer.Equals(typed, StringComparison.OrdinalIgnoreCase);
            Tile(graphics, 299, 537, 225, 37, ready ? Theme.Green : Color.White, ready ? Theme.Green : Theme.Line);
            Center(graphics, "空格", 299, 537, 225, 37, 15, ready ? Color.White : Theme.Muted, false);
        }

        private static void Draw(Graphics graphics, string text, float x, float y, int size, Color color, bool bold = false)
        {
            using (var brush = new SolidBrush(color))
            using (var font = new Font("Microsoft YaHei UI", size, bold ? FontStyle.Bold : FontStyle.Regular, GraphicsUnit.Pixel))
                graphics.DrawString(text, font, brush, x, y, StringFormat.GenericTypographic);
        }

        private static void Center(Graphics graphics, string text, int x, int y, int width, int height,
            int size, Color color, bool bold)
        {
            using (var brush = new SolidBrush(color))
            using (var font = new Font("Microsoft YaHei UI", size, bold ? FontStyle.Bold : FontStyle.Regular, GraphicsUnit.Pixel))
            using (var format = new StringFormat { Alignment = StringAlignment.Center, LineAlignment = StringAlignment.Center })
                graphics.DrawString(text, font, brush, new RectangleF(x, y, width, height), format);
        }

        private static void Fill(Graphics graphics, Color color, float x, float y, float width, float height)
        {
            using (var brush = new SolidBrush(color)) graphics.FillRectangle(brush, x, y, width, height);
        }

        private static void Tile(Graphics graphics, int x, int y, int width, int height, Color fill, Color border)
        {
            using (var path = new GraphicsPath())
            using (var brush = new SolidBrush(fill))
            using (var pen = new Pen(border))
            {
                const int diameter = 12;
                path.AddArc(x, y, diameter, diameter, 180, 90);
                path.AddArc(x + width - diameter, y, diameter, diameter, 270, 90);
                path.AddArc(x + width - diameter, y + height - diameter, diameter, diameter, 0, 90);
                path.AddArc(x, y + height - diameter, diameter, diameter, 90, 90);
                path.CloseFigure();
                graphics.FillPath(brush, path);
                graphics.DrawPath(pen, path);
            }
        }
    }
}
