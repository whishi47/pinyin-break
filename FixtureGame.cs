using System;
using System.Windows.Forms;

internal static class FixtureGame
{
    [STAThread]
    private static void Main()
    {
        Application.Run(new Form { Text = "斗地主 — 本地测试窗口" });
    }
}
