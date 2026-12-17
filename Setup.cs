using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Win32;

[assembly: AssemblyTitle("学习休息站安装向导")]
[assembly: AssemblyProduct("学习休息站")]
[assembly: AssemblyVersion("2.4.1.0")]

internal static class Setup
{
    internal const string Name = "学习休息站";
    internal const string VersionText = "2.4.1";
    internal const string Product = "PinyinBreak";
    internal const string ExeName = "PinyinBreak.exe";
    internal const string SetupName = "Uninstall.exe";
    internal const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
    internal const string UninstallKey = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\PinyinBreak";

    internal static readonly string DefaultInstallDirectory = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", Product);
    internal static readonly string DataDirectory = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), Product);
    internal static readonly string StartMenuShortcut = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.Programs), Name + ".lnk");
    internal static readonly string DesktopShortcut = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), Name + ".lnk");

    [STAThread]
    private static void Main(string[] arguments)
    {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        try
        {
            bool silent = HasArg(arguments, "/silent") || HasArg(arguments, "/S");
            bool silentUninstall = HasArg(arguments, "/silent-uninstall");
            bool uninstall = HasArg(arguments, "/uninstall") ||
                string.Equals(Path.GetFileName(Application.ExecutablePath), SetupName, StringComparison.OrdinalIgnoreCase);

            if (arguments.Length == 2 && arguments[0] == "/cleanup")
            {
                FinishCleanup(int.Parse(arguments[1]), GetInstalledDirectory());
            }
            else if (arguments.Length == 3 && arguments[0] == "/cleanup")
            {
                FinishCleanup(int.Parse(arguments[1]), arguments[2]);
            }
            else if (silentUninstall)
            {
                PerformUninstall(GetInstalledDirectory(), false, true, null);
            }
            else if (uninstall)
            {
                Application.Run(new UninstallForm());
            }
            else if (silent)
            {
                string dir = GetArgValue(arguments, "/dir=") ?? GetInstalledDirectory();
                PerformInstall(dir, true, true, false, true, true, null);
            }
            else
            {
                Application.Run(new InstallWizardForm());
            }
        }
        catch (Exception error)
        {
            if (HasArg(arguments, "/silent") || HasArg(arguments, "/S") || HasArg(arguments, "/silent-uninstall"))
            {
                Console.Error.WriteLine(error.Message);
                Environment.ExitCode = 1;
            }
            else
            {
                MessageBox.Show(error.Message, Name + " 安装向导", MessageBoxButtons.OK, MessageBoxIcon.Error);
            }
        }
    }

    private static bool HasArg(string[] args, string flag)
    {
        return Array.Exists(args, a => string.Equals(a, flag, StringComparison.OrdinalIgnoreCase));
    }

    private static string GetArgValue(string[] args, string prefix)
    {
        foreach (string a in args)
        {
            if (a.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
            {
                string val = a.Substring(prefix.Length).Trim().Trim('"');
                if (!string.IsNullOrEmpty(val)) return val;
            }
        }
        return null;
    }

    internal static string GetInstalledDirectory()
    {
        try
        {
            using (RegistryKey key = Registry.CurrentUser.OpenSubKey(UninstallKey))
            {
                if (key != null)
                {
                    string loc = key.GetValue("InstallLocation") as string;
                    if (!string.IsNullOrWhiteSpace(loc)) return loc.Trim();
                }
            }
        }
        catch { }
        return DefaultInstallDirectory;
    }

    internal static void PerformInstall(
        string targetDir,
        bool createDesktopShortcut,
        bool createStartMenuShortcut,
        bool autoStart,
        bool launchAfter,
        bool silent,
        Action<int, string> report)
    {
        Action<int, string> progress = report ?? ((p, m) => { });
        progress(5, "正在检查系统运行环境...");
        using (RegistryKey framework = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full"))
        {
            int release = framework == null ? 0 : Convert.ToInt32(framework.GetValue("Release", 0));
            if (release < 461808)
                throw new InvalidOperationException("请先通过 Windows 更新安装 .NET Framework 4.7.2 或更高版本。");
        }

        string cleanDir = Path.GetFullPath(targetDir.Trim());
        string previousDir = GetInstalledDirectory();

        progress(20, "正在关闭运行中的旧版本...");
        StopRunningApp();

        progress(45, "正在写入主程序与卸载程序...");
        InstallFiles(cleanDir);

        string app = Path.Combine(cleanDir, ExeName);
        string uninstaller = Path.Combine(cleanDir, SetupName);

        // 若用户更换了新安装路径，清理旧目录中遗留的可执行文件
        if (!string.Equals(Path.GetFullPath(previousDir), cleanDir, StringComparison.OrdinalIgnoreCase) && Directory.Exists(previousDir))
        {
            progress(65, "正在清理旧目录残留文件...");
            try
            {
                string oldExe = Path.Combine(previousDir, ExeName);
                string oldUninst = Path.Combine(previousDir, SetupName);
                if (File.Exists(oldExe)) File.Delete(oldExe);
                if (File.Exists(oldUninst)) File.Delete(oldUninst);
                if (Directory.GetFileSystemEntries(previousDir).Length == 0) Directory.Delete(previousDir);
            }
            catch { }
        }

        progress(78, "正在创建快捷方式与系统卸载项...");
        if (createStartMenuShortcut)
        {
            CreateShortcut(StartMenuShortcut, app, cleanDir);
            string legacyShortcut = Path.Combine(Path.GetDirectoryName(StartMenuShortcut), "拼音休息站.lnk");
            if (File.Exists(legacyShortcut)) File.Delete(legacyShortcut);
        }
        if (createDesktopShortcut)
        {
            CreateShortcut(DesktopShortcut, app, cleanDir);
        }

        using (RegistryKey run = Registry.CurrentUser.CreateSubKey(RunKey))
        {
            if (autoStart) run.SetValue(Product, Quote(app));
        }

        long estimatedKb = new FileInfo(app).Length / 1024;
        using (RegistryKey key = Registry.CurrentUser.CreateSubKey(UninstallKey))
        {
            key.SetValue("DisplayName", Name);
            key.SetValue("DisplayVersion", VersionText);
            key.SetValue("Publisher", "学习休息站");
            key.SetValue("InstallLocation", cleanDir);
            key.SetValue("DisplayIcon", app);
            key.SetValue("EstimatedSize", (int)Math.Max(1, estimatedKb), RegistryValueKind.DWord);
            key.SetValue("UninstallString", Quote(uninstaller) + " /uninstall");
            key.SetValue("QuietUninstallString", Quote(uninstaller) + " /silent-uninstall");
            key.SetValue("NoModify", 1, RegistryValueKind.DWord);
            key.SetValue("NoRepair", 1, RegistryValueKind.DWord);
        }

        progress(100, "安装完成！");
        if (launchAfter)
        {
            Process.Start(new ProcessStartInfo(app, "/settings") { WorkingDirectory = cleanDir, UseShellExecute = true });
        }
    }

    internal static void PerformUninstall(string installDir, bool removeUserData, bool silent, Action<int, string> report)
    {
        Action<int, string> progress = report ?? ((p, m) => { });
        progress(20, "正在停止学习休息站进程...");
        StopRunningApp();

        progress(50, "正在删除程序文件与快捷方式...");
        string app = Path.Combine(installDir, ExeName);
        if (File.Exists(app)) File.Delete(app);

        foreach (string lnk in new[]
        {
            StartMenuShortcut,
            Path.Combine(Path.GetDirectoryName(StartMenuShortcut), "拼音休息站.lnk"),
            DesktopShortcut
        })
        {
            try { if (File.Exists(lnk)) File.Delete(lnk); } catch { }
        }

        progress(75, "正在清理启动项与注册表信息...");
        using (RegistryKey key = Registry.CurrentUser.OpenSubKey(RunKey, true))
        {
            if (key != null) key.DeleteValue(Product, false);
        }
        Registry.CurrentUser.DeleteSubKeyTree(UninstallKey, false);

        if (removeUserData && Directory.Exists(DataDirectory))
        {
            progress(88, "正在清理本机设置与缓存数据...");
            try { Directory.Delete(DataDirectory, true); } catch { }
        }

        progress(100, "卸载完成！");

        // 交由临时副本在本进程退出后清理自身 Uninstall.exe 及空安装目录
        string helper = Path.Combine(Path.GetTempPath(), Product + "-cleanup-" + Guid.NewGuid().ToString("N") + ".exe");
        File.Copy(Application.ExecutablePath, helper, true);
        using (Process current = Process.GetCurrentProcess())
        {
            Process.Start(new ProcessStartInfo(helper, "/cleanup " + current.Id + " " + Quote(installDir))
            {
                UseShellExecute = false,
                CreateNoWindow = true
            });
        }
    }

    private static void StopRunningApp()
    {
        foreach (Process process in Process.GetProcessesByName(Product))
        {
            using (process)
            {
                try
                {
                    process.Kill();
                    process.WaitForExit(5000);
                }
                catch { }
            }
        }
    }

    private static void InstallFiles(string directory)
    {
        Directory.CreateDirectory(directory);
        string app = Path.Combine(directory, ExeName);
        string uninstaller = Path.Combine(directory, SetupName);
        string stage = Path.Combine(directory, Guid.NewGuid().ToString("N"));
        string nextApp = stage + ".app";
        string nextSetup = stage + ".setup";
        string backup = stage + ".bak";
        string target = app;
        try
        {
            Assembly installer = Assembly.GetExecutingAssembly();
            using (Stream resource = installer.GetManifestResourceStream(ExeName))
            {
                if (resource == null) throw new InvalidDataException("安装文件不完整，请重新下载安装包。");
                using (var destination = new FileStream(nextApp, FileMode.CreateNew)) resource.CopyTo(destination);
            }
            target = uninstaller;
            using (Stream source = File.OpenRead(installer.Location))
            using (var destination = new FileStream(nextSetup, FileMode.CreateNew)) source.CopyTo(destination);

            FileAttributes? previous = Publish(nextSetup, uninstaller, backup);
            target = app;
            try
            {
                Publish(nextApp, app, null);
            }
            catch
            {
                if (previous.HasValue)
                {
                    File.Replace(backup, uninstaller, null);
                    File.SetAttributes(uninstaller, previous.Value);
                }
                else File.Delete(uninstaller);
                throw;
            }
            if (File.Exists(backup)) File.Delete(backup);
        }
        catch (Exception error)
        {
            if (!(error is IOException) && !(error is UnauthorizedAccessException)) throw;
            throw new IOException("无法写入 " + Path.GetFileName(target) + "。请确认目标目录有写入权限，或关闭杀毒软件拦截后重试。\n\n" + error.Message, error);
        }
        finally
        {
            if (File.Exists(nextApp)) File.Delete(nextApp);
            if (File.Exists(nextSetup)) File.Delete(nextSetup);
        }
    }

    private static FileAttributes? Publish(string source, string destination, string backup)
    {
        if (!File.Exists(destination))
        {
            File.Move(source, destination);
            return null;
        }
        FileAttributes attributes = File.GetAttributes(destination);
        if ((attributes & FileAttributes.ReparsePoint) != 0)
            throw new IOException("安装目标为符号链接，请更换安装目录。");
        bool readOnly = (attributes & FileAttributes.ReadOnly) != 0;
        if (readOnly) File.SetAttributes(destination, attributes & ~FileAttributes.ReadOnly);
        try
        {
            File.Replace(source, destination, backup);
            return attributes;
        }
        catch
        {
            if (readOnly && File.Exists(destination)) File.SetAttributes(destination, attributes);
            throw;
        }
    }

    private static void CreateShortcut(string shortcutPath, string app, string workDir)
    {
        string dir = Path.GetDirectoryName(shortcutPath);
        if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
        Type shellType = Type.GetTypeFromProgID("WScript.Shell");
        dynamic shell = Activator.CreateInstance(shellType);
        dynamic shortcut = shell.CreateShortcut(shortcutPath);
        shortcut.TargetPath = app;
        shortcut.WorkingDirectory = workDir;
        shortcut.Description = Name;
        shortcut.IconLocation = app + ",0";
        shortcut.Save();
    }

    private static void FinishCleanup(int parentId, string installDir)
    {
        try
        {
            using (Process parent = Process.GetProcessById(parentId))
            {
                if (!parent.WaitForExit(10000)) return;
            }
        }
        catch (ArgumentException) { }
        if (!string.IsNullOrEmpty(installDir) && Directory.Exists(installDir))
        {
            try
            {
                string uninst = Path.Combine(installDir, SetupName);
                if (File.Exists(uninst)) File.Delete(uninst);
                if (Directory.GetFileSystemEntries(installDir).Length == 0) Directory.Delete(installDir);
            }
            catch { }
        }
    }

    internal static string FormatFreeSpace(string path)
    {
        try
        {
            string root = Path.GetPathRoot(Path.GetFullPath(path));
            if (!string.IsNullOrEmpty(root))
            {
                DriveInfo drive = new DriveInfo(root);
                if (drive.IsReady)
                {
                    double gb = drive.AvailableFreeSpace / (1024.0 * 1024.0 * 1024.0);
                    return string.Format("目标磁盘可用空间：{0:F1} GB（安装约需 4 MB）", gb);
                }
            }
        }
        catch { }
        return "安装约需 4 MB 磁盘空间";
    }

    private static string Quote(string path) { return "\"" + path + "\""; }
}

internal sealed class InstallWizardForm : Form
{
    private readonly Panel _configPanel = new Panel();
    private readonly Panel _progressPanel = new Panel();
    private readonly Panel _donePanel = new Panel();

    private readonly TextBox _pathBox = new TextBox();
    private readonly Label _spaceLabel = new Label();
    private readonly CheckBox _desktopCheck = new CheckBox();
    private readonly CheckBox _startMenuCheck = new CheckBox();
    private readonly CheckBox _autoStartCheck = new CheckBox();
    private readonly CheckBox _launchCheck = new CheckBox();

    private readonly ProgressBar _progressBar = new ProgressBar();
    private readonly Label _progressLabel = new Label();
    private readonly Label _doneDetail = new Label();

    private readonly Button _cancelBtn = new Button();
    private readonly Button _actionBtn = new Button();

    private bool _installing;
    private bool _finished;

    public InstallWizardForm()
    {
        Text = Setup.Name + " v" + Setup.VersionText + " 安装向导";
        ClientSize = new Size(560, 410);
        FormBorderStyle = FormBorderStyle.FixedDialog;
        MaximizeBox = false;
        StartPosition = FormStartPosition.CenterScreen;
        BackColor = Color.White;
        Font = new Font("Microsoft YaHei UI", 9.5f, FontStyle.Regular);
        try { Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath); } catch { }

        // Header banner
        Panel header = new Panel
        {
            Dock = DockStyle.Top,
            Height = 84,
            BackColor = Color.FromArgb(24, 119, 242),
            Padding = new Padding(24, 16, 24, 12)
        };
        Label title = new Label
        {
            Text = Setup.Name + "  v" + Setup.VersionText,
            ForeColor = Color.White,
            Font = new Font("Microsoft YaHei UI", 15f, FontStyle.Bold),
            AutoSize = true,
            Location = new Point(24, 15)
        };
        Label subtitle = new Label
        {
            Text = "Windows 学习端标准安装向导 · 支持自定义安装目录与一键静默更新",
            ForeColor = Color.FromArgb(224, 240, 255),
            Font = new Font("Microsoft YaHei UI", 9f),
            AutoSize = true,
            Location = new Point(25, 48)
        };
        header.Controls.Add(title);
        header.Controls.Add(subtitle);

        // Footer bar
        Panel footer = new Panel
        {
            Dock = DockStyle.Bottom,
            Height = 62,
            BackColor = Color.FromArgb(248, 250, 252)
        };
        Panel divider = new Panel { Dock = DockStyle.Top, Height = 1, BackColor = Color.FromArgb(226, 232, 240) };
        footer.Controls.Add(divider);

        _cancelBtn.Text = "取消";
        _cancelBtn.Size = new Size(92, 34);
        _cancelBtn.Location = new Point(328, 15);
        _cancelBtn.FlatStyle = FlatStyle.System;
        _cancelBtn.Click += (s, e) => Close();

        _actionBtn.Text = "立即安装";
        _actionBtn.Size = new Size(112, 34);
        _actionBtn.Location = new Point(428, 15);
        _actionBtn.BackColor = Color.FromArgb(24, 119, 242);
        _actionBtn.ForeColor = Color.White;
        _actionBtn.FlatStyle = FlatStyle.Flat;
        _actionBtn.FlatAppearance.BorderSize = 0;
        _actionBtn.Click += OnPrimaryClick;

        footer.Controls.Add(_cancelBtn);
        footer.Controls.Add(_actionBtn);

        // Step 1: Config panel
        _configPanel.Bounds = new Rectangle(24, 100, 512, 236);
        Label pathTitle = new Label
        {
            Text = "选择安装位置",
            Font = new Font("Microsoft YaHei UI", 10f, FontStyle.Bold),
            ForeColor = Color.FromArgb(30, 41, 59),
            AutoSize = true,
            Location = new Point(0, 2)
        };
        _pathBox.Text = Setup.GetInstalledDirectory();
        _pathBox.Location = new Point(0, 30);
        _pathBox.Size = new Size(416, 28);
        _pathBox.TextChanged += (s, e) => UpdateSpaceHint();

        Button browseBtn = new Button
        {
            Text = "浏览...",
            Location = new Point(424, 29),
            Size = new Size(88, 28),
            FlatStyle = FlatStyle.System
        };
        browseBtn.Click += OnBrowsePath;

        _spaceLabel.Location = new Point(0, 64);
        _spaceLabel.Size = new Size(510, 20);
        _spaceLabel.ForeColor = Color.FromArgb(100, 116, 139);
        _spaceLabel.Font = new Font("Microsoft YaHei UI", 8.5f);

        Label optTitle = new Label
        {
            Text = "附加任务",
            Font = new Font("Microsoft YaHei UI", 10f, FontStyle.Bold),
            ForeColor = Color.FromArgb(30, 41, 59),
            AutoSize = true,
            Location = new Point(0, 96)
        };

        _desktopCheck.Text = "创建桌面快捷方式";
        _desktopCheck.Checked = true;
        _desktopCheck.AutoSize = true;
        _desktopCheck.Location = new Point(4, 126);

        _startMenuCheck.Text = "创建开始菜单快捷方式";
        _startMenuCheck.Checked = true;
        _startMenuCheck.AutoSize = true;
        _startMenuCheck.Location = new Point(220, 126);

        _autoStartCheck.Text = "开机自动启动学习休息站";
        _autoStartCheck.Checked = true;
        _autoStartCheck.AutoSize = true;
        _autoStartCheck.Location = new Point(4, 158);

        _launchCheck.Text = "安装完成后立即打开家长设置";
        _launchCheck.Checked = true;
        _launchCheck.AutoSize = true;
        _launchCheck.Location = new Point(4, 190);

        _configPanel.Controls.AddRange(new Control[]
        {
            pathTitle, _pathBox, browseBtn, _spaceLabel,
            optTitle, _desktopCheck, _startMenuCheck, _autoStartCheck, _launchCheck
        });

        // Step 2: Progress panel
        _progressPanel.Bounds = _configPanel.Bounds;
        _progressPanel.Visible = false;
        Label progTitle = new Label
        {
            Text = "正在安装学习休息站，请稍候...",
            Font = new Font("Microsoft YaHei UI", 11f, FontStyle.Bold),
            AutoSize = true,
            Location = new Point(0, 46)
        };
        _progressBar.Location = new Point(0, 86);
        _progressBar.Size = new Size(512, 24);
        _progressBar.Maximum = 100;
        _progressLabel.Location = new Point(0, 122);
        _progressLabel.Size = new Size(512, 24);
        _progressLabel.ForeColor = Color.FromArgb(100, 116, 139);
        _progressPanel.Controls.AddRange(new Control[] { progTitle, _progressBar, _progressLabel });

        // Step 3: Done panel
        _donePanel.Bounds = _configPanel.Bounds;
        _donePanel.Visible = false;
        Label doneTitle = new Label
        {
            Text = "✓  学习休息站 v" + Setup.VersionText + " 已安装完成！",
            Font = new Font("Microsoft YaHei UI", 13f, FontStyle.Bold),
            ForeColor = Color.FromArgb(22, 163, 74),
            AutoSize = true,
            Location = new Point(0, 34)
        };
        _doneDetail.Location = new Point(0, 78);
        _doneDetail.Size = new Size(512, 110);
        _doneDetail.ForeColor = Color.FromArgb(51, 65, 85);
        _donePanel.Controls.AddRange(new Control[] { doneTitle, _doneDetail });

        Controls.Add(_configPanel);
        Controls.Add(_progressPanel);
        Controls.Add(_donePanel);
        Controls.Add(footer);
        Controls.Add(header);

        UpdateSpaceHint();
    }

    private void UpdateSpaceHint()
    {
        _spaceLabel.Text = Setup.FormatFreeSpace(_pathBox.Text);
    }

    private void OnBrowsePath(object sender, EventArgs e)
    {
        using (FolderBrowserDialog dlg = new FolderBrowserDialog())
        {
            dlg.Description = "选择「学习休息站」的安装目录";
            dlg.SelectedPath = Directory.Exists(_pathBox.Text) ? _pathBox.Text : Setup.DefaultInstallDirectory;
            if (dlg.ShowDialog(this) == DialogResult.OK && !string.IsNullOrWhiteSpace(dlg.SelectedPath))
            {
                string chosen = dlg.SelectedPath.TrimEnd('\\');
                if (!chosen.EndsWith(Setup.Product, StringComparison.OrdinalIgnoreCase))
                {
                    chosen = Path.Combine(chosen, Setup.Product);
                }
                _pathBox.Text = chosen;
            }
        }
    }

    private async void OnPrimaryClick(object sender, EventArgs e)
    {
        if (_finished)
        {
            Close();
            return;
        }
        if (_installing) return;

        string dir = _pathBox.Text.Trim();
        if (string.IsNullOrEmpty(dir))
        {
            MessageBox.Show(this, "请先选择有效的安装路径。", Setup.Name, MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }

        _installing = true;
        _configPanel.Visible = false;
        _progressPanel.Visible = true;
        _cancelBtn.Enabled = false;
        _actionBtn.Enabled = false;

        bool desktop = _desktopCheck.Checked;
        bool startMenu = _startMenuCheck.Checked;
        bool autoStart = _autoStartCheck.Checked;
        bool launch = _launchCheck.Checked;

        try
        {
            await Task.Run(() => Setup.PerformInstall(dir, desktop, startMenu, autoStart, launch, false, (pct, msg) =>
            {
                BeginInvoke((Action)(() =>
                {
                    _progressBar.Value = Math.Min(100, Math.Max(0, pct));
                    _progressLabel.Text = msg;
                }));
            }));

            _finished = true;
            _progressPanel.Visible = false;
            _donePanel.Visible = true;
            _doneDetail.Text = "安装目录：" + Path.GetFullPath(dir) + "\n\n"
                + "以后可在「家长设置 → 左下角检查更新」中一键安全升级，无需重复下载安装。\n"
                + "如需卸载，可在 Windows「设置 → 应用」中直接卸载。";
            _cancelBtn.Visible = false;
            _actionBtn.Text = "完成";
            _actionBtn.Enabled = true;
        }
        catch (Exception err)
        {
            _installing = false;
            _progressPanel.Visible = false;
            _configPanel.Visible = true;
            _cancelBtn.Enabled = true;
            _actionBtn.Enabled = true;
            MessageBox.Show(this, err.Message, Setup.Name + " 安装失败", MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
    }
}

internal sealed class UninstallForm : Form
{
    private readonly CheckBox _cleanDataCheck = new CheckBox();
    private readonly ProgressBar _progressBar = new ProgressBar();
    private readonly Label _statusLabel = new Label();
    private readonly Button _uninstallBtn = new Button();
    private readonly Button _cancelBtn = new Button();
    private bool _running;

    public UninstallForm()
    {
        string dir = Setup.GetInstalledDirectory();
        Text = "卸载 " + Setup.Name;
        ClientSize = new Size(480, 260);
        FormBorderStyle = FormBorderStyle.FixedDialog;
        MaximizeBox = false;
        StartPosition = FormStartPosition.CenterScreen;
        BackColor = Color.White;
        Font = new Font("Microsoft YaHei UI", 9.5f);
        try { Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath); } catch { }

        Label title = new Label
        {
            Text = "确定要卸载 " + Setup.Name + " 吗？",
            Font = new Font("Microsoft YaHei UI", 12.5f, FontStyle.Bold),
            AutoSize = true,
            Location = new Point(24, 22)
        };
        Label info = new Label
        {
            Text = "当前安装目录：" + dir,
            ForeColor = Color.FromArgb(100, 116, 139),
            Location = new Point(24, 58),
            Size = new Size(432, 36)
        };

        _cleanDataCheck.Text = "同时删除本机家长 PIN、配对信息和本地视频缓存";
        _cleanDataCheck.Checked = false;
        _cleanDataCheck.AutoSize = true;
        _cleanDataCheck.Location = new Point(24, 102);

        _progressBar.Location = new Point(24, 140);
        _progressBar.Size = new Size(432, 20);
        _progressBar.Visible = false;

        _statusLabel.Location = new Point(24, 168);
        _statusLabel.Size = new Size(432, 22);
        _statusLabel.ForeColor = Color.FromArgb(100, 116, 139);

        _cancelBtn.Text = "取消";
        _cancelBtn.Size = new Size(92, 34);
        _cancelBtn.Location = new Point(256, 204);
        _cancelBtn.FlatStyle = FlatStyle.System;
        _cancelBtn.Click += (s, e) => Close();

        _uninstallBtn.Text = "确认卸载";
        _uninstallBtn.Size = new Size(100, 34);
        _uninstallBtn.Location = new Point(356, 204);
        _uninstallBtn.BackColor = Color.FromArgb(220, 38, 38);
        _uninstallBtn.ForeColor = Color.White;
        _uninstallBtn.FlatStyle = FlatStyle.Flat;
        _uninstallBtn.FlatAppearance.BorderSize = 0;
        _uninstallBtn.Click += async (s, e) =>
        {
            if (_running) return;
            _running = true;
            _uninstallBtn.Enabled = false;
            _cancelBtn.Enabled = false;
            _cleanDataCheck.Enabled = false;
            _progressBar.Visible = true;
            bool cleanData = _cleanDataCheck.Checked;
            try
            {
                await Task.Run(() => Setup.PerformUninstall(dir, cleanData, false, (pct, msg) =>
                {
                    BeginInvoke((Action)(() =>
                    {
                        _progressBar.Value = Math.Min(100, Math.Max(0, pct));
                        _statusLabel.Text = msg;
                    }));
                }));
                MessageBox.Show(this, Setup.Name + " 已卸载完成。", Setup.Name, MessageBoxButtons.OK, MessageBoxIcon.Information);
                Close();
            }
            catch (Exception err)
            {
                _running = false;
                _uninstallBtn.Enabled = true;
                _cancelBtn.Enabled = true;
                _cleanDataCheck.Enabled = true;
                MessageBox.Show(this, err.Message, "卸载失败", MessageBoxButtons.OK, MessageBoxIcon.Error);
            }
        };

        Controls.AddRange(new Control[] { title, info, _cleanDataCheck, _progressBar, _statusLabel, _cancelBtn, _uninstallBtn });
    }
}
