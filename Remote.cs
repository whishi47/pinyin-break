using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net;
using System.Reflection;
using System.Text;
using System.Runtime.Serialization.Json;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;

namespace PinyinBreak
{
    internal sealed class Pairing
    {
        private readonly Uri endpoint;
        private readonly string fingerprint;
        private readonly string token;
        private const long VideoLimit = 512L * 1024 * 1024;

        static Pairing()
        {
            ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls12;
        }

        public Pairing(string code)
            : this(code, false)
        {
        }

        private Pairing(string code, bool enrolling)
        {
            string[] fields = code.Trim().Split('|');
            Uri uri;
            if (fields.Length != 3 || !Uri.TryCreate(fields[0], UriKind.Absolute, out uri) ||
                uri.Scheme != Uri.UriSchemeHttps || uri.AbsolutePath != "/" || uri.Query.Length != 0 ||
                uri.Fragment.Length != 0 || uri.UserInfo.Length != 0 || !IsHash(fields[1]) ||
                fields[2].Length != (enrolling ? 0 : 43) ||
                fields[2].Any(character => !char.IsLetterOrDigit(character) && character != '-' && character != '_'))
            {
                throw new FormatException("请填写 8 位数字配对码，或粘贴完整配对码。");
            }
            endpoint = uri;
            fingerprint = fields[1];
            token = fields[2];
        }

        public static string ServerIdentity()
        {
            using (var reader = new StreamReader(Assembly.GetExecutingAssembly().GetManifestResourceStream("ServerIdentity")))
                return reader.ReadToEnd().Trim();
        }

        public static string Enroll(string server, string digits)
        {
            if (digits.Length != 8 || digits.Any(character => character < '0' || character > '9'))
                throw new FormatException("请填写 8 位数字配对码。");
            var client = new Pairing(server, true);
            HttpWebRequest request = client.Request("/pair");
            request.Method = "POST";
            request.ContentType = "text/plain";
            byte[] body = Encoding.ASCII.GetBytes(digits);
            request.ContentLength = body.Length;
            using (Stream output = request.GetRequestStream()) output.Write(body, 0, body.Length);
            using (WebResponse response = request.GetResponse())
            using (var reader = new StreamReader(response.GetResponseStream()))
            {
                string code = server + reader.ReadToEnd().Trim();
                new Pairing(code);
                return code;
            }
        }

        public RemoteEnvelope Sync(RemoteStatus status)
        {
            HttpWebRequest request = Request("/sync");
            request.Method = "POST";
            request.ContentType = "application/json";
            using (var body = new MemoryStream())
            {
                new DataContractJsonSerializer(typeof(RemoteStatus)).WriteObject(body, status);
                request.ContentLength = body.Length;
                body.Position = 0;
                using (Stream output = request.GetRequestStream()) body.CopyTo(output);
            }
            using (WebResponse response = request.GetResponse())
            using (Stream input = response.GetResponseStream())
            {
                return (RemoteEnvelope)new DataContractJsonSerializer(typeof(RemoteEnvelope)).ReadObject(input);
            }
        }

        public RemoteContent Fetch(RemotePolicy policy, string directory)
        {
            LessonMode mode;
            if (policy.Revision < 1 || policy.Minutes < 1 || policy.Minutes > 240 || policy.PracticeLength < 6 ||
                policy.PracticeLength > 96 || !Enum.TryParse(policy.Mode, out mode) || !Enum.IsDefined(typeof(LessonMode), mode) ||
                policy.Videos == null || policy.Videos.Length > 20 || (mode != LessonMode.Typing && policy.Videos.Length == 0))
                throw new InvalidDataException("家长后台的学习设置格式有误。");
            var bank = new List<PracticeLine>();
            var videos = new List<string>();
            if (!string.IsNullOrEmpty(policy.Bank))
                bank = Exercise.Import(Download(policy.Bank, "csv", directory, 2 * 1024 * 1024));
            foreach (string identity in policy.Videos)
                videos.Add(Download(identity, "mp4", directory, VideoLimit));
            return new RemoteContent { Policy = policy, Bank = bank, Videos = videos, Mode = mode };
        }

        private string Download(string identity, string extension, string directory, long limit)
        {
            if (!IsHash(identity)) throw new InvalidDataException("素材编号有误。");
            Directory.CreateDirectory(directory);
            string path = Path.Combine(directory, identity + "." + extension);
            if (File.Exists(path) && HashFile(path) == identity) return path;
            string temporary = path + "." + Guid.NewGuid().ToString("N") + ".part";
            try
            {
                using (WebResponse response = Request("/files/" + identity).GetResponse())
                using (Stream input = response.GetResponseStream())
                using (Stream output = File.Create(temporary))
                {
                    if (response.ContentLength < 1 || response.ContentLength > limit)
                        throw new InvalidDataException("后台素材的长度无效。");
                    var buffer = new byte[128 * 1024];
                    long written = 0;
                    int length;
                    while ((length = input.Read(buffer, 0, buffer.Length)) > 0)
                    {
                        written += length;
                        if (written > limit) throw new InvalidDataException("后台素材超出大小限制。");
                        output.Write(buffer, 0, length);
                    }
                    if (written != response.ContentLength) throw new IOException("素材未完整下载。");
                }
                if (HashFile(temporary) != identity) throw new InvalidDataException("素材完整性校验失败。");
                if (File.Exists(path)) File.Replace(temporary, path, null);
                else File.Move(temporary, path);
                return path;
            }
            finally
            {
                if (File.Exists(temporary)) File.Delete(temporary);
            }
        }

        private HttpWebRequest Request(string path)
        {
            var request = (HttpWebRequest)WebRequest.Create(new Uri(endpoint, path));
            request.AllowAutoRedirect = false;
            request.Proxy = null;
            request.KeepAlive = false;
            request.Timeout = 8000;
            request.ReadWriteTimeout = 10000;
            if (token.Length > 0) request.Headers[HttpRequestHeader.Authorization] = "Bearer " + token;
            // 只信任配对码中的家长端证书，避免把家庭服务器证书加入系统信任列表。
            request.ServerCertificateValidationCallback = (sender, certificate, chain, errors) =>
            {
                if (certificate == null) return false;
                using (var peer = new X509Certificate2(certificate))
                using (SHA256 sha = SHA256.Create())
                    return peer.NotBefore <= DateTime.Now && peer.NotAfter >= DateTime.Now &&
                        Hex(sha.ComputeHash(peer.RawData)) == fingerprint;
            };
            return request;
        }

        private static string HashFile(string path)
        {
            using (Stream stream = File.OpenRead(path))
            using (SHA256 sha = SHA256.Create()) return Hex(sha.ComputeHash(stream));
        }

        private static string Hex(byte[] bytes)
        {
            return BitConverter.ToString(bytes).Replace("-", "").ToLowerInvariant();
        }

        private static bool IsHash(string text)
        {
            return text.Length == 64 && text.All(character => "0123456789abcdef".Contains(character));
        }
    }

    public sealed class RemoteEnvelope
    {
        public RemotePolicy Policy;
        public RemoteCommand Command;
    }

    public sealed class RemotePolicy
    {
        public int Revision;
        public int Minutes;
        public int PracticeLength;
        public string Mode;
        public string Bank;
        public string[] Videos;
    }

    public sealed class RemoteCommand
    {
        public int Id;
        public string Action;
        public double Expires;
    }

    public sealed class RemoteStatus
    {
        public string Game;
        public string Timing;
        public int Today;
        public int Round;
        public string Lesson;
        public int Revision;
        public int Command;
    }

    internal sealed class RemoteContent
    {
        public RemotePolicy Policy;
        public List<PracticeLine> Bank;
        public List<string> Videos;
        public LessonMode Mode;
    }
}
