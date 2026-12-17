using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Xml.Serialization;
using Microsoft.VisualBasic.FileIO;

namespace PinyinBreak
{
    public sealed class Settings
    {
        public string GamePath = "";
        public string TitleKeyword = "";
        public int LimitMinutes = 30;
        public int PracticeLength = 24;
        public bool Enabled = true;
        public bool StartWithWindows = true;
        public string PinSalt = "";
        public string PinHash = "";
        public LessonMode LessonMode = LessonMode.Typing;
        public List<PracticeLine> QuestionBank = new List<PracticeLine>();
        public List<string> VideoPaths = new List<string>();
        public string PairingCode = "";
    }

    public enum LessonMode { Typing, Video, Alternating }
    public enum LessonKind { None, Typing, Video }

    public sealed class PracticeLine
    {
        public string Text;
        public string Pinyin;
    }

    public sealed class DayTotal
    {
        public DateTime Day;
        public int Milliseconds;
    }

    public sealed class Session
    {
        public Settings Settings = new Settings();
        public List<DayTotal> Days = new List<DayTotal>();
        public int RoundMilliseconds;
        public bool PracticeRequired;
        public int ExerciseNumber;
        public int CompletedSyllables;
        public LessonKind ActiveLesson;
        public List<PracticeLine> ActiveLines = new List<PracticeLine>();
        public int FinishedRounds;
        public int NextVideoIndex;
        public string ActiveVideo = "";
        public long VideoPositionMilliseconds;
        public int RemoteRevision;
        public int LastRemoteCommand;

        public int TodayMilliseconds(DateTime today)
        {
            DayTotal day = Days.Find(item => item.Day == today.Date);
            return day == null ? 0 : day.Milliseconds;
        }

        public void RecordPlay(DateTime start, int milliseconds)
        {
            // 跨午夜的计时分配到两个自然日，当前一轮的额度连续累计。
            int firstDay = (int)Math.Min(milliseconds, (start.Date.AddDays(1) - start).TotalMilliseconds);
            RecordDay(start.Date, firstDay);
            RecordDay(start.Date.AddDays(1), milliseconds - firstDay);
            RoundMilliseconds += milliseconds;
            RequirePracticeIfDue();
        }

        private void RecordDay(DateTime day, int milliseconds)
        {
            if (milliseconds == 0) return;
            DayTotal total = Days.Find(item => item.Day == day);
            if (total == null)
            {
                total = new DayTotal { Day = day };
                Days.Add(total);
            }
            total.Milliseconds += milliseconds;
        }

        public void RequirePracticeIfDue()
        {
            if (!PracticeRequired && Settings.Enabled && Pin.IsConfigured(Settings) &&
                RoundMilliseconds >= Settings.LimitMinutes * 60000)
            {
                StartLesson();
            }
        }

        public void StartLesson()
        {
            PracticeRequired = true;
            bool video = Settings.LessonMode == LessonMode.Video ||
                (Settings.LessonMode == LessonMode.Alternating && FinishedRounds % 2 == 1);
            ActiveLesson = video ? LessonKind.Video : LessonKind.Typing;
            if (video)
                ActiveVideo = Settings.VideoPaths[NextVideoIndex % Settings.VideoPaths.Count];
            else
                ActiveLines = Exercise.Draw(Settings.QuestionBank, Settings.PracticeLength);
        }

        public void EndPractice()
        {
            PracticeRequired = false;
            CompletedSyllables = 0;
            RoundMilliseconds = 0;
            ExerciseNumber = (ExerciseNumber + 1) % Exercise.Lines.Length;
            if (ActiveLesson == LessonKind.Video) NextVideoIndex++;
            FinishedRounds++;
            ActiveLesson = LessonKind.None;
            ActiveLines.Clear();
            ActiveVideo = "";
            VideoPositionMilliseconds = 0;
        }
    }

    internal sealed class SessionStore
    {
        private static readonly XmlSerializer Serializer = new XmlSerializer(typeof(Session));
        private readonly string path;

        public SessionStore(string directory)
        {
            path = Path.Combine(directory, "session.xml");
        }

        public string RemoteDirectory { get { return Path.Combine(Path.GetDirectoryName(path), "Remote"); } }

        public Session Load()
        {
            if (!File.Exists(path) && !File.Exists(path + ".bak")) return new Session();
            try
            {
                return Read(path);
            }
            catch (Exception error)
            {
                if (!(error is IOException) && !(error is InvalidOperationException)) throw;
                Session backup = Read(path + ".bak");
                // 保留上次有效备份，避免下一次写入用损坏的主文件覆盖备份。
                if (File.Exists(path)) File.Delete(path);
                return backup;
            }
        }

        private static Session Read(string filename)
        {
            using (FileStream stream = File.OpenRead(filename))
            {
                return (Session)Serializer.Deserialize(stream);
            }
        }

        public void Save(Session session)
        {
            Directory.CreateDirectory(Path.GetDirectoryName(path));
            session.Days.RemoveAll(day => day.Day < DateTime.Today.AddDays(-30));
            using (FileStream stream = File.Create(path + ".tmp"))
            {
                Serializer.Serialize(stream, session);
                stream.Flush(true);
            }
            if (File.Exists(path)) File.Replace(path + ".tmp", path, path + ".bak");
            else File.Move(path + ".tmp", path);
        }
    }

    internal static class Pin
    {
        private const int Iterations = 150000;

        public static bool IsConfigured(Settings settings)
        {
            return !string.IsNullOrEmpty(settings.PinHash);
        }

        public static bool IsValid(string value)
        {
            return value.Length >= 6 && value.Length <= 12 &&
                value.All(character => character >= '0' && character <= '9');
        }

        public static void Set(Settings settings, string value)
        {
            byte[] salt = new byte[16];
            using (RandomNumberGenerator random = RandomNumberGenerator.Create()) random.GetBytes(salt);
            settings.PinSalt = Convert.ToBase64String(salt);
            settings.PinHash = Convert.ToBase64String(Hash(value, salt));
        }

        public static bool Verify(Settings settings, string value)
        {
            if (!IsConfigured(settings) || !IsValid(value)) return false;
            byte[] expected = Convert.FromBase64String(settings.PinHash);
            byte[] actual = Hash(value, Convert.FromBase64String(settings.PinSalt));
            if (expected.Length != actual.Length) return false;
            int difference = 0;
            for (int index = 0; index < actual.Length; index++) difference |= expected[index] ^ actual[index];
            return difference == 0;
        }

        private static byte[] Hash(string value, byte[] salt)
        {
            using (var derive = new Rfc2898DeriveBytes(value, salt, Iterations, HashAlgorithmName.SHA256))
            {
                return derive.GetBytes(32);
            }
        }
    }

    internal sealed class Syllable
    {
        public readonly char Character;
        public readonly string Pinyin;
        public readonly string Answer;

        public Syllable(char character, string pinyin)
        {
            Character = character;
            Pinyin = pinyin;
            var answer = new StringBuilder();
            foreach (char part in pinyin.Normalize(NormalizationForm.FormD))
            {
                if (part >= 'a' && part <= 'z') answer.Append(part);
                // 拼音输入法通常用 v 输入 ü，保留这个键位区别。
                if (part == '\u0308' && answer.Length > 0 && answer[answer.Length - 1] == 'u')
                    answer[answer.Length - 1] = 'v';
            }
            Answer = answer.ToString();
        }
    }

    internal static class Exercise
    {
        private static readonly Random Random = new Random();
        public static readonly Syllable[][] Lines =
        {
            Make("秋风吹过田野", "qiū fēng chuī guò tián yě"),
            Make("树叶轻轻落下", "shù yè qīng qīng luò xià"),
            Make("白云飘过山顶", "bái yún piāo guò shān dǐng"),
            Make("水面映着月光", "shuǐ miàn yìng zhe yuè guāng"),
            Make("春雨落在窗前", "chūn yǔ luò zài chuāng qián"),
            Make("小鸟飞上枝头", "xiǎo niǎo fēi shàng zhī tóu"),
            Make("清泉流过石桥", "qīng quán liú guò shí qiáo"),
            Make("微风吹绿柳枝", "wēi fēng chuī lǜ liǔ zhī"),
            Make("我们一起读书", "wǒ men yì qǐ dú shū"),
            Make("每天认真练习", "měi tiān rèn zhēn liàn xí"),
            Make("孩子认真写字", "hái zi rèn zhēn xiě zì"),
            Make("放学走过花园", "fàng xué zǒu guò huā yuán"),
            Make("太阳照亮原野", "tài yáng zhào liàng yuán yě"),
            Make("稻谷堆满粮仓", "dào gǔ duī mǎn liáng cāng"),
            Make("灯光照着书桌", "dēng guāng zhào zhe shū zhuō"),
            Make("窗外星星闪烁", "chuāng wài xīng xing shǎn shuò")
        };

        private static Syllable[] Make(string characters, string pinyin)
        {
            string[] sounds = pinyin.Split(' ');
            return characters.Select((character, index) => new Syllable(character, sounds[index])).ToArray();
        }

        public static Syllable[] CurrentLine(Session session)
        {
            if (session.ActiveLines.Count > 0)
            {
                int remaining = session.CompletedSyllables;
                foreach (PracticeLine line in session.ActiveLines)
                {
                    if (remaining < line.Text.Length) return Make(line.Text, line.Pinyin);
                    remaining -= line.Text.Length;
                }
            }
            // 旧版正在进行的练习保留原来的题目及位置。
            return Lines[(session.ExerciseNumber + session.CompletedSyllables / Lines[0].Length) % Lines.Length];
        }

        public static int CurrentIndex(Session session)
        {
            if (session.ActiveLines.Count > 0)
            {
                int remaining = session.CompletedSyllables;
                foreach (PracticeLine line in session.ActiveLines)
                {
                    if (remaining < line.Text.Length) return remaining;
                    remaining -= line.Text.Length;
                }
            }
            return session.CompletedSyllables % Lines[0].Length;
        }

        public static List<PracticeLine> Draw(List<PracticeLine> uploaded, int count)
        {
            PracticeLine[] bank = uploaded.Count > 0 ? uploaded.ToArray() : Lines.Select(syllables => new PracticeLine
            {
                Text = new string(syllables.Select(item => item.Character).ToArray()),
                Pinyin = string.Join(" ", syllables.Select(item => item.Pinyin))
            }).ToArray();
            var result = new List<PracticeLine>();
            int selected = 0;
            PracticeLine last = null;
            while (selected < count)
            {
                for (int index = bank.Length - 1; index > 0; index--)
                {
                    int swap = Random.Next(index + 1);
                    PracticeLine next = bank[index];
                    bank[index] = bank[swap];
                    bank[swap] = next;
                }
                // 题量超过一轮题库时重新洗牌，避免两轮边界连续出现同一句。
                if (bank.Length > 1 && bank[0] == last)
                {
                    bank[0] = bank[1];
                    bank[1] = last;
                }
                foreach (PracticeLine line in bank)
                {
                    result.Add(line);
                    selected += line.Text.Length;
                    last = line;
                    if (selected >= count) break;
                }
            }
            return result;
        }

        public static List<PracticeLine> Import(string file)
        {
            if (new FileInfo(file).Length > 2 * 1024 * 1024)
                throw new FormatException("题库文件需小于 2 MB。");
            string delimiter = string.Equals(Path.GetExtension(file), ".csv", StringComparison.OrdinalIgnoreCase) ? "," : "\t";
            var result = new List<PracticeLine>();
            var added = new HashSet<string>(StringComparer.Ordinal);
            using (var parser = new TextFieldParser(file, new UTF8Encoding(false, true), true))
            {
                parser.SetDelimiters(delimiter);
                parser.HasFieldsEnclosedInQuotes = true;
                while (!parser.EndOfData)
                {
                    long row = parser.LineNumber;
                    string[] fields = parser.ReadFields();
                    if (fields == null) break;
                    if (row == 1 && fields.Length == 2 && fields[0] == "汉字" && fields[1] == "拼音") continue;
                    if (fields.Length != 2) throw new FormatException("第 " + row + " 行需要两列：汉字、拼音。");
                    string text = fields[0].Trim();
                    string[] sounds = fields[1].Trim().ToLowerInvariant().Split((char[])null, StringSplitOptions.RemoveEmptyEntries);
                    if (text.Length < 1 || text.Length > 6 || text.Any(character => character < '\u4e00' || character > '\u9fff'))
                        throw new FormatException("第 " + row + " 行需填写 1–6 个汉字，去掉空格和标点。");
                    if (sounds.Length != text.Length || sounds.Any(sound => !ValidPinyin(sound)))
                        throw new FormatException("第 " + row + " 行的拼音须与汉字一一对应，音节之间用空格分隔。");
                    string pinyin = string.Join(" ", sounds);
                    if (added.Add(text + "\n" + pinyin)) result.Add(new PracticeLine { Text = text, Pinyin = pinyin });
                    if (result.Count > 5000) throw new FormatException("题库最多可导入 5000 条。");
                }
            }
            if (result.Count == 0) throw new FormatException("题库中没有可用的练习。");
            return result;
        }

        private static bool ValidPinyin(string pinyin)
        {
            const string accents = "\u0300\u0301\u0304\u0308\u030c";
            string normalized = pinyin.Normalize(NormalizationForm.FormD);
            int letters = normalized.Count(value => value >= 'a' && value <= 'z');
            return letters >= 1 && letters <= 6 &&
                normalized.All(value => (value >= 'a' && value <= 'z') || accents.Contains(value));
        }
    }
}
