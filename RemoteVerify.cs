using System;
using System.IO;
using System.Net;
using PinyinBreak;

internal static class RemoteVerify
{
    public static int Main(string[] args)
    {
        string code = Pairing.Enroll(Console.ReadLine(), Console.ReadLine());
        var parent = new Pairing(code);
        var status = new RemoteStatus { Today = 73, Round = 29, Lesson = "Typing", Game = "FixtureGame.exe", Timing = "idle" };
        RemoteEnvelope update = parent.Sync(status);
        Require(update.Policy != null && update.Policy.Minutes == 17 && update.Policy.Mode == "Alternating", "published settings");
        Require(update.Command != null && update.Command.Action == "start", "family action");
        RemoteContent content = parent.Fetch(update.Policy, args[0]);
        Require(content.Bank.Count == 5 && content.Videos.Count == 1 && File.Exists(content.Videos[0]), "verified learning assets");
        status.Revision = update.Policy.Revision;
        status.Command = update.Command.Id;
        Require(parent.Sync(status).Command == null, "command acknowledgement");
        char first = code.Split('|')[1][0];
        string brokenPin = code.Replace("|" + first, "|" + (first == 'a' ? 'b' : 'a'));
        bool rejected = false;
        try { new Pairing(brokenPin).Sync(status); }
        catch (WebException) { rejected = true; }
        Require(rejected, "unpaired TLS certificate rejected");
        return 0;
    }

    private static void Require(bool condition, string reason)
    {
        if (!condition) throw new Exception("Failed: " + reason);
        Console.WriteLine("Passed: " + reason);
    }
}
