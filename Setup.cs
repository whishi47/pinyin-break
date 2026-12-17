using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Windows.Forms;
using Microsoft.Win32;

[assembly: AssemblyTitle("拼音休息站安装程序")]
[assembly: AssemblyProduct("拼音休息站")]
[assembly: AssemblyVersion("1.3.0.0")]

internal static class Setup
{
    private const string Name = "拼音休息站";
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
            if (arguments.Length == 2 && arguments[0] == "/cleanup")
            {
                FinishCleanup(int.Parse(arguments[1]));
            }
            else if (arguments.Length == 1 && arguments[0] == "/uninstall")
            {
                Uninstall();
            }
            else if (MessageBox.Show("将拼音休息站安装到当前 Windows 账户？\n\n安装后会打开家长设置。",
                Name, MessageBoxButtons.YesNo, MessageBoxIcon.Question) == DialogResult.Yes)
            {
                Install();
            }
        }
        catch (Exception error)
        {
            MessageBox.Show(error.Message, Name, MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
    }

    private static void Install()
    {
        using (RegistryKey framework = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full"))
        {
            int release = framework == null ? 0 : Convert.ToInt32(framework.GetValue("Release", 0));
            if (release < 461808) throw new InvalidOperationException("请先通过 Windows 更新安装 .NET Framework 4.7.2 或更高版本。");
        }
        if (!CanReplaceApplication()) return;
        InstallFiles(InstallDirectory);
        string app = Path.Combine(InstallDirectory, ExeName);
        string uninstaller = Path.Combine(InstallDirectory, SetupName);
        CreateShortcut(app);
        using (RegistryKey key = Registry.CurrentUser.CreateSubKey(UninstallKey))
        {
            key.SetValue("DisplayName", Name);
            key.SetValue("DisplayVersion", "1.3.0");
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
        using (Stream resource = Assembly.GetExecutingAssembly().GetManifestResourceStream(ExeName))
        {
            if (resource == null) throw new InvalidDataException("安装文件不完整，请重新获取安装包。");
            using (var destination = File.Create(app + ".new")) resource.CopyTo(destination);
        }
        if (File.Exists(app)) File.Replace(app + ".new", app, null);
        else File.Move(app + ".new", app);
        string uninstaller = Path.Combine(directory, SetupName);
        if (!string.Equals(Application.ExecutablePath, uninstaller, StringComparison.OrdinalIgnoreCase))
            File.Copy(Application.ExecutablePath, uninstaller, true);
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
    }

    private static bool CanReplaceApplication()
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
                MessageBox.Show("请先通过任务栏通知区域的“退出”关闭拼音休息站，再运行安装或卸载程序。", Name);
                return false;
            }
        }
        return true;
    }

    private static void Uninstall()
    {
        if (MessageBox.Show("卸载拼音休息站？家长设置和用时记录会保留。",
            Name, MessageBoxButtons.YesNo, MessageBoxIcon.Question) != DialogResult.Yes || !CanReplaceApplication())
            return;
        File.Delete(Path.Combine(InstallDirectory, ExeName));
        if (Directory.Exists(Path.GetDirectoryName(Shortcut))) File.Delete(Shortcut);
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
