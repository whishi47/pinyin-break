using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Windows.Forms;
using Microsoft.Win32;

[assembly: AssemblyTitle("学习休息站安装程序")]
[assembly: AssemblyProduct("学习休息站")]
[assembly: AssemblyVersion("2.4.0.0")]

internal static class Setup
{
    private const string Name = "学习休息站";
    private const string Product = "PinyinBreak";
    private const string ExeName = "PinyinBreak.exe";
    private const string SetupName = "Uninstall.exe";
    private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private const string UninstallKey = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\PinyinBreak";
    private static readonly string InstallDirectory = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", Product);
    private static readonly string Shortcut = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.Programs), Name + ".lnk");

    [STAThread]
    private static void Main(string[] arguments)
    {
        Application.EnableVisualStyles();
        try
        {
            bool silent = Array.Exists(arguments, a => string.Equals(a, "/silent", StringComparison.OrdinalIgnoreCase)
                || string.Equals(a, "/S", StringComparison.OrdinalIgnoreCase));
            bool silentUninstall = Array.Exists(arguments, a => string.Equals(a, "/silent-uninstall", StringComparison.OrdinalIgnoreCase));
            if (arguments.Length == 2 && arguments[0] == "/cleanup")
            {
                FinishCleanup(int.Parse(arguments[1]));
            }
            else if (silentUninstall)
            {
                Uninstall(true);
            }
            else if ((arguments.Length == 1 && arguments[0] == "/uninstall") ||
                string.Equals(Application.ExecutablePath, Path.Combine(InstallDirectory, SetupName), StringComparison.OrdinalIgnoreCase))
            {
                Uninstall(false);
            }
            else if (silent)
            {
                Install(true);
            }
            else if (MessageBox.Show("将学习休息站安装到当前 Windows 账户？\n\n安装后会打开家长设置。",
                Name, MessageBoxButtons.YesNo, MessageBoxIcon.Question) == DialogResult.Yes)
            {
                Install(false);
            }
        }
        catch (Exception error)
        {
            if (Array.Exists(arguments, a => string.Equals(a, "/silent", StringComparison.OrdinalIgnoreCase)
                || string.Equals(a, "/S", StringComparison.OrdinalIgnoreCase)
                || string.Equals(a, "/silent-uninstall", StringComparison.OrdinalIgnoreCase)))
            {
                Console.Error.WriteLine(error.Message);
                Environment.ExitCode = 1;
            }
            else
            {
                MessageBox.Show(error.Message, Name, MessageBoxButtons.OK, MessageBoxIcon.Error);
            }
        }
    }

    private static void Install(bool silent)
    {
        using (RegistryKey framework = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full"))
        {
            int release = framework == null ? 0 : Convert.ToInt32(framework.GetValue("Release", 0));
            if (release < 461808) throw new InvalidOperationException("请先通过 Windows 更新安装 .NET Framework 4.7.2 或更高版本。");
        }
        if (!CanReplaceApplication(silent)) return;
        InstallFiles(InstallDirectory);
        string app = Path.Combine(InstallDirectory, ExeName);
        string uninstaller = Path.Combine(InstallDirectory, SetupName);
        CreateShortcut(app);
        using (RegistryKey key = Registry.CurrentUser.CreateSubKey(UninstallKey))
        {
            key.SetValue("DisplayName", Name);
            key.SetValue("DisplayVersion", "2.4.0");
            key.SetValue("InstallLocation", InstallDirectory);
            key.SetValue("DisplayIcon", app);
            key.SetValue("UninstallString", Quote(uninstaller) + " /uninstall");
            key.SetValue("NoModify", 1);
            key.SetValue("NoRepair", 1);
        }
        Process.Start(app, "/settings");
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
                if (resource == null) throw new InvalidDataException("安装文件不完整，请重新获取安装包。");
                using (var destination = new FileStream(nextApp, FileMode.CreateNew)) resource.CopyTo(destination);
            }
            target = uninstaller;
            using (Stream source = File.OpenRead(installer.Location))
            using (var destination = new FileStream(nextSetup, FileMode.CreateNew)) source.CopyTo(destination);

            // 旧卸载文件可能被占用，先确认可以替换，再更新孩子端。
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
            File.Delete(backup);
        }
        catch (Exception error)
        {
            if (!(error is IOException) && !(error is UnauthorizedAccessException)) throw;
            throw new IOException("无法更新 " + Path.GetFileName(target) + "。请退出托盘中的学习休息站，关闭其他安装和卸载窗口，"
                + "再用原 Windows 账户从下载目录运行安装包。\n\n" + error.Message, error);
        }
        finally
        {
            File.Delete(nextApp);
            File.Delete(nextSetup);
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
            throw new IOException("安装目标为链接，请检查安装目录。");
        // 旧版直接复制安装包，可能把来源文件的只读属性带到卸载程序。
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

    private static void CreateShortcut(string app)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(Shortcut));
        Type shellType = Type.GetTypeFromProgID("WScript.Shell");
        dynamic shell = Activator.CreateInstance(shellType);
        dynamic shortcut = shell.CreateShortcut(Shortcut);
        shortcut.TargetPath = app;
        shortcut.WorkingDirectory = InstallDirectory;
        shortcut.Description = Name;
        shortcut.IconLocation = app + ",0";
        shortcut.Save();
        File.Delete(Path.Combine(Path.GetDirectoryName(Shortcut), "拼音休息站.lnk"));
    }

    private static bool CanReplaceApplication(bool silent)
    {
        string app = Path.Combine(InstallDirectory, ExeName);
        foreach (Process process in Process.GetProcessesByName(Product))
        {
            using (process)
            {
                string executable;
                try { executable = process.MainModule.FileName; }
                catch (System.ComponentModel.Win32Exception) { continue; }
                catch (InvalidOperationException) { continue; }
                if (!string.Equals(executable, app, StringComparison.OrdinalIgnoreCase)) continue;
                if (silent)
                {
                    try
                    {
                        process.Kill();
                        process.WaitForExit(5000);
                    }
                    catch (Exception) { }
                    continue;
                }
                MessageBox.Show("请先通过任务栏通知区域的“退出”关闭学习休息站，再运行安装或卸载程序。", Name);
                return false;
            }
        }
        return true;
    }

    private static void Uninstall(bool silent)
    {
        if (!silent && MessageBox.Show("卸载学习休息站？家长设置和用时记录会保留。",
            Name, MessageBoxButtons.YesNo, MessageBoxIcon.Question) != DialogResult.Yes)
            return;
        if (!CanReplaceApplication(silent))
            return;
        File.Delete(Path.Combine(InstallDirectory, ExeName));
        if (Directory.Exists(Path.GetDirectoryName(Shortcut))) {
            File.Delete(Shortcut);
            File.Delete(Path.Combine(Path.GetDirectoryName(Shortcut),"拼音休息站.lnk"));
        }
        using (RegistryKey key = Registry.CurrentUser.OpenSubKey(RunKey, true))
        {
            if (key != null) key.DeleteValue(Product, false);
        }
        Registry.CurrentUser.DeleteSubKeyTree(UninstallKey, false);

        // Windows 会锁定正在执行的卸载程序，交由临时副本在本进程退出后清理安装目录。
        string helper = Path.Combine(Path.GetTempPath(), Product + "-" + Guid.NewGuid().ToString("N") + ".exe");
        File.Copy(Application.ExecutablePath, helper);
        using (Process current = Process.GetCurrentProcess())
        {
            Process.Start(new ProcessStartInfo(helper, "/cleanup " + current.Id) { UseShellExecute = false });
        }
    }

    private static void FinishCleanup(int parentId)
    {
        try
        {
            using (Process parent = Process.GetProcessById(parentId))
            {
                if (!parent.WaitForExit(10000)) return;
            }
        }
        catch (ArgumentException) { /* 卸载程序已经退出，可直接清理。 */ }
        if (Directory.Exists(InstallDirectory))
        {
            File.Delete(Path.Combine(InstallDirectory, SetupName));
            if (Directory.GetFileSystemEntries(InstallDirectory).Length == 0) Directory.Delete(InstallDirectory);
        }
    }

    private static string Quote(string path) { return "\"" + path + "\""; }
}
