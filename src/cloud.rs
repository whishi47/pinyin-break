use crate::model::*;
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream, ToSocketAddrs},
    path::Path,
    time::Duration,
};
use windows_sys::Win32::{
    Security::Cryptography::*,
    Storage::FileSystem::GetDiskFreeSpaceExW,
};

const DISK_RESERVE_BYTES: u64 = 300 * 1024 * 1024;

pub const SERVER: &str = include_str!("../server-public.txt");
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn request(code: &str, path: &str, body: &[u8], output: impl Write, limit: u64) -> Result<()> {
    let kind = if path == "/pair" {
        "text/plain"
    } else {
        "application/json"
    };
    request_stream(code, path, body, body.len() as u64, kind, output, limit)
}
fn request_stream(
    code: &str,
    path: &str,
    mut body: impl Read,
    length: u64,
    kind: &str,
    mut output: impl Write,
    limit: u64,
) -> Result<()> {
    let mut fields = code.trim().split('|');
    let address: SocketAddr = fields
        .next()
        .and_then(|x| x.strip_prefix("https://"))
        .context("地址无效")?
        .parse()?;
    let fingerprint = fields.next().context("证书无效")?;
    let token = fields.next().context("配对信息无效")?;
    let public_route = path == "/pair" || path == "/release" || path == "/download/setup";
    ensure!(
        fields.next().is_none()
            && (if public_route {
                token.is_empty()
            } else {
                token.len() == 43
            })
            && token
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'),
        "配对信息无效"
    );
    let timeout = Duration::from_secs(if path.starts_with("/files/") || path == "/download/setup" { 30 } else { 10 });
    let tcp = TcpStream::connect_timeout(&address, Duration::from_secs(10))
        .context("无法连接服务器，请检查孩子电脑的网络和 TCP 8766 端口")?;
    tcp.set_read_timeout(Some(timeout))?;
    tcp.set_write_timeout(Some(timeout))?;
    // 家庭服务器使用自签名证书，发送任何请求前必须比对已配对证书并检查有效期。
    let connector = native_tls::TlsConnector::builder()
        .danger_accept_invalid_certs(true)
        .danger_accept_invalid_hostnames(true)
        .use_sni(false)
        .min_protocol_version(Some(native_tls::Protocol::Tlsv12))
        .build()?;
    let mut stream = connector
        .connect(&address.ip().to_string(), tcp)
        .context("安全连接失败，请检查电脑时间和网络")?;
    let der = stream.peer_certificate()?.context("缺少证书")?.to_der()?;
    ensure!(digest(&der) == fingerprint, "服务器证书已变化");
    unsafe {
        let cert = CertCreateCertificateContext(X509_ASN_ENCODING, der.as_ptr(), der.len() as u32);
        ensure!(!cert.is_null(), "证书格式错误");
        let valid = CertVerifyTimeValidity(std::ptr::null(), (*cert).pCertInfo) == 0;
        CertFreeCertificateContext(cert);
        ensure!(valid, "证书不在有效期内，请检查电脑日期和时间");
    }
    let method = if length == 0 { "GET" } else { "POST" };
    write!(stream,"{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n",length)?;
    if !token.is_empty() {
        write!(stream, "Authorization: Bearer {token}\r\n")?;
    }
    stream.write_all(b"\r\n")?;
    ensure!(
        std::io::copy(&mut body.by_ref().take(length), &mut stream)? == length,
        "上传文件不完整"
    );
    stream.flush()?;
    let mut reader = BufReader::new(stream);
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        ensure!(
            reader.by_ref().take(16384).read_until(b'\n', &mut head)? > 0 && head.len() < 16384,
            "无效响应"
        );
    }
    let mut headers = [httparse::EMPTY_HEADER; 48];
    let mut response = httparse::Response::new(&mut headers);
    ensure!(response.parse(&head)?.is_complete(), "服务器响应不完整");
    match response.code {
        Some(200) => (),
        Some(301 | 302 | 303 | 307 | 308) if path.starts_with("/files/") || path == "/download/setup" => {
            let location = response
                .headers
                .iter()
                .find(|x| x.name.eq_ignore_ascii_case("Location"))
                .context("缺少重定向地址")?
                .value;
            let url = std::str::from_utf8(location)?.trim();
            return download_redirect_url(url, output, limit);
        }
        Some(403) if path == "/pair" => {
            anyhow::bail!("配对码不正确或已失效，请使用后台最新生成的 8 位码")
        }
        Some(401) => anyhow::bail!("设备授权已失效，请重新配对"),
        Some(404) => anyhow::bail!("服务器未找到请求的资源"),
        Some(status) => anyhow::bail!("服务器返回错误 {status}，请稍后重试"),
        None => anyhow::bail!("无法识别服务器响应"),
    }
    let size: u64 = std::str::from_utf8(
        response
            .headers
            .iter()
            .find(|x| x.name.eq_ignore_ascii_case("Content-Length"))
            .context("缺少长度")?
            .value,
    )?
    .parse()?;
    ensure!(size > 0 && size <= limit, "响应大小无效");
    ensure!(
        std::io::copy(&mut reader.take(size), &mut output)? == size,
        "下载不完整"
    );
    Ok(())
}
pub fn enroll(server: &str, digits: &str) -> Result<String> {
    use unicode_normalization::UnicodeNormalization;
    // 家长页每四位分组，复制时允许保留分隔空格和全角数字。
    let digits: String = digits
        .nfkc()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    ensure!(
        digits.len() == 8 && digits.bytes().all(|b| b.is_ascii_digit()),
        "请输入 8 位数字配对码"
    );
    let mut bytes = Vec::new();
    request(server.trim(), "/pair", digits.as_bytes(), &mut bytes, 43).map_err(|e| {
        if e.downcast_ref::<std::io::Error>().is_some() && e.chain().count() == 1 {
            anyhow::anyhow!("配对请求中断，请检查网络，重新生成配对码后再试")
        } else {
            e
        }
    })?;
    ensure!(
        bytes.len() == 43
            && bytes
                .iter()
                .all(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-'),
        "配对失败"
    );
    Ok(format!("{}{}", server.trim(), String::from_utf8(bytes)?))
}
pub fn connect(server: &str, value: &str) -> Result<String> {
    let value = value.trim();
    if value.starts_with("https://") {
        let token = value
            .strip_prefix(server.trim())
            .context("完整配对码与当前服务器不匹配")?;
        ensure!(
            token.len() == 43
                && token
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'),
            "完整配对码格式错误"
        );
        return Ok(value.into());
    }
    enroll(server, value)
}
fn correct(path: &Path, id: &str) -> bool {
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    let mut sha = Sha256::new();
    std::io::copy(&mut f, &mut sha).is_ok() && format!("{:x}", sha.finalize()) == id
}
fn parse_redirect_url(url: &str) -> Result<(bool, String, u16, String)> {
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        anyhow::bail!("不支持的下载地址协议");
    };
    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    ensure!(!authority.is_empty(), "下载地址主机无效");
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => {
            (h.to_string(), p.parse::<u16>()?)
        }
        _ => (authority.to_string(), if https { 443 } else { 80 }),
    };
    Ok((https, host, port, path_and_query.to_string()))
}

fn read_http_download(
    mut stream: impl Read + Write,
    host_header: &str,
    path_and_query: &str,
    mut output: impl Write,
    limit: u64,
) -> Result<()> {
    write!(
        stream,
        "GET {path_and_query} HTTP/1.1\r\nHost: {host_header}\r\nUser-Agent: PinyinBreak/2.3\r\nConnection: close\r\n\r\n"
    )?;
    stream.flush()?;
    let mut reader = BufReader::new(stream);
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        ensure!(
            reader.by_ref().take(16384).read_until(b'\n', &mut head)? > 0 && head.len() < 16384,
            "云端存储响应无效"
        );
    }
    let mut headers = [httparse::EMPTY_HEADER; 48];
    let mut response = httparse::Response::new(&mut headers);
    ensure!(response.parse(&head)?.is_complete(), "云端存储响应不完整");
    ensure!(response.code == Some(200), "云端存储下载失败");
    let expected_size = response
        .headers
        .iter()
        .find(|x| x.name.eq_ignore_ascii_case("Content-Length"))
        .and_then(|x| std::str::from_utf8(x.value).ok())
        .and_then(|s| s.trim().parse::<u64>().ok());
    if let Some(size) = expected_size {
        ensure!(size > 0 && size <= limit, "云端素材大小无效");
        ensure!(
            std::io::copy(&mut reader.take(size), &mut output)? == size,
            "云端素材下载不完整"
        );
    } else {
        let copied = std::io::copy(&mut reader.take(limit + 1), &mut output)?;
        ensure!(copied > 0 && copied <= limit, "云端素材大小超出限制");
    }
    Ok(())
}

fn download_redirect_url(url: &str, output: impl Write, limit: u64) -> Result<()> {
    let (https, host, port, path_and_query) = parse_redirect_url(url)?;
    let timeout = Duration::from_secs(20);
    let addr = (host.as_str(), port)
        .to_socket_addrs()?
        .next()
        .context("无法解析云端存储地址")?;
    let tcp = TcpStream::connect_timeout(&addr, timeout).context("无法连接云端 OSS/CDN")?;
    tcp.set_read_timeout(Some(timeout))?;
    tcp.set_write_timeout(Some(timeout))?;
    let default_port = if https { 443 } else { 80 };
    let host_header = if port == default_port {
        host.clone()
    } else {
        format!("{host}:{port}")
    };
    if https {
        let connector = native_tls::TlsConnector::builder()
            .min_protocol_version(Some(native_tls::Protocol::Tlsv12))
            .build()?;
        let stream = connector
            .connect(&host, tcp)
            .context("连接云端 OSS/CDN 安全通道失败")?;
        read_http_download(stream, &host_header, &path_and_query, output, limit)
    } else {
        read_http_download(tcp, &host_header, &path_and_query, output, limit)
    }
}

fn free_disk_bytes(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free_available = 0u64;
    let mut total = 0u64;
    let mut total_free = 0u64;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_available,
            &mut total,
            &mut total_free,
        )
    };
    if ok != 0 {
        Some(free_available)
    } else {
        None
    }
}

fn evict_unused_cache(dir: &Path, keep_ids: &[String], needed_bytes: u64) {
    let target_free = needed_bytes.saturating_add(DISK_RESERVE_BYTES);
    if free_disk_bytes(dir).is_some_and(|free| free >= target_free) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut candidates: Vec<(std::time::SystemTime, std::path::PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let path = e.path();
            let ext = path.extension()?.to_str()?;
            if ext != "mp4" && ext != "csv" {
                return None;
            }
            let stem = path.file_stem()?.to_str()?;
            if stem.len() != 64 || !stem.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            if keep_ids.iter().any(|k| k == stem) {
                return None;
            }
            let modified = e
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .unwrap_or(std::time::UNIX_EPOCH);
            Some((modified, path))
        })
        .collect();
    candidates.sort_by_key(|(modified, _)| *modified);
    for (_, path) in candidates {
        let _ = fs::remove_file(&path);
        if free_disk_bytes(dir).is_some_and(|free| free >= target_free) {
            break;
        }
    }
}

fn asset(code: &str, dir: &Path, id: &str, ext: &str, keep: &[String]) -> Result<String> {
    ensure!(
        id.len() == 64 && id.bytes().all(|x| x.is_ascii_hexdigit()),
        "素材编号无效"
    );
    let path = dir.join(format!("{id}.{ext}"));
    if !correct(&path, id) {
        let limit = if ext == "csv" { 2 } else { 512 };
        evict_unused_cache(dir, keep, if ext == "csv" { 2 * 1024 * 1024 } else { 64 * 1024 * 1024 });
        let tmp = path.with_extension("part");
        let result = request(
            code,
            &format!("/files/{id}"),
            &[],
            fs::File::create(&tmp)?,
            limit * 1024 * 1024,
        );
        if result.is_err() || !correct(&tmp, id) {
            let _ = fs::remove_file(tmp);
            anyhow::bail!("素材下载或校验失败")
        }
        fs::rename(tmp, &path)?;
    }
    Ok(path.to_string_lossy().into_owned())
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Command {
    pub id: u64,
    pub action: String,
    pub expires: f64,
    #[serde(default)]
    pub target: String,
}
fn default_subject() -> String {
    "Pinyin".into()
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Policy {
    pub revision: u64,
    pub minutes: u64,
    pub practice_length: usize,
    pub mode: String,
    #[serde(default)]
    pub tasks: Vec<String>,
    #[serde(default = "default_subject")]
    pub subject: String,
    bank: String,
    pub videos: Vec<String>,
    #[serde(default)]
    pub video_names: Vec<String>,
    #[serde(skip)]
    pub questions: Lines,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Update {
    #[serde(skip)]
    pub library: Vec<SharedAsset>,
    #[serde(skip)]
    pub uploaded: Vec<UploadAsset>,
    #[serde(skip)]
    pub transfer_error: String,
    #[serde(skip)]
    pub paused: bool,
    pub policy: Option<Policy>,
    pub command: Option<Command>,
}
impl Session {
    /// 延续旧版的计划版本与命令去重规则，编辑期间推迟覆盖本机配置。
    pub fn apply_update(&mut self, update: Update, editing: bool) {
        for uploaded in &update.uploaded {
            if let Some(shared) = update.library.iter().find(|asset| asset.id == uploaded.id) {
                // 低磁盘或并发清理导致缓存缺失时保留原始文件。
                if shared.file.is_empty() || !Path::new(&shared.file).is_file() {
                    continue;
                }
                for file in &mut self.settings.video_paths.files {
                    if *file == uploaded.file {
                        *file = shared.file.clone();
                    }
                }
                for chapter in &mut self.chapters {
                    if chapter.file == uploaded.file {
                        chapter.file = shared.file.clone();
                    }
                }
                if self.active_video == uploaded.file {
                    self.active_video = shared.file.clone();
                }
                self
                    .settings
                    .video_titles
                    .retain(|title| title.file != uploaded.file);
                if shared.kind == "video" {
                    self.settings.video_titles.push(VideoTitle {
                        file: shared.file.clone(),
                        name: shared.name.clone(),
                    });
                }
            }
        }
        self.pending_uploads.retain(|p| {
            !update
                .uploaded
                .iter()
                .any(|done| done.file == p.file && done.name == p.name)
        });
        if !update.paused {
            self.library = update.library;
        }
        self.transfer_error = update.transfer_error;
        if let Some(policy) = update.policy.filter(|p| {
            !self.practice_required && !editing && p.revision > self.remote_revision
        }) {
            let settings = &mut self.settings;
            settings.limit_minutes = policy.minutes;
            settings.practice_length = policy.practice_length;
            settings.lesson_mode = policy.mode;
            settings.subject = policy.subject;
            settings.selected_tasks = policy.tasks;
            settings.question_bank = policy.questions;
            settings.video_titles = policy
                .videos
                .iter()
                .zip(policy.video_names.iter())
                .map(|(file, name)| VideoTitle {
                    file: file.clone(),
                    name: name.clone(),
                })
                .collect();
            settings.video_paths.files = policy.videos;
            self.remote_revision = policy.revision;
        }
        self.apply_command(update.command);
    }

    /// 远程解锁不能等待视频下载，命令按服务端序号只执行一次。
    pub fn apply_command(&mut self, command: Option<Command>) {
        if let Some(cmd) = command.filter(|c| {
            c.id > self.last_remote_command
                && c.expires > chrono::Utc::now().timestamp() as f64
                && (c.action != "start" || !self.settings.pin_hash.is_empty())
        }) {
            self.last_remote_command = cmd.id;
            match cmd.action.as_str() {
                "release" if self.practice_required => self.finish(),
                "start" => self.start(),
                "reset_round" => self.reset_round(),
                "reset_today" => self.reset_today(),
                "add_game" => {
                    self.add_watched_game(&cmd.target);
                }
                "remove_game" => {
                    self.remove_watched_game(&cmd.target);
                }
                _ => {}
            }
        }
    }
}

pub fn status(s: &Session, playing: bool) -> Vec<u8> {
    status_with_game(s, playing, None)
}

pub fn status_with_game(s: &Session, playing: bool, active_game: Option<&str>) -> Vec<u8> {
    status_with_apps(s, playing, active_game, None, &[])
}

pub fn status_with_apps(
    s: &Session,
    playing: bool,
    active_game: Option<&str>,
    fg_app: Option<(&str, &str, &str)>,
    open_apps: &[(String, String, String)],
) -> Vec<u8> {
    let game_file = active_game
        .filter(|g| !g.trim().is_empty())
        .or_else(|| {
            if !s.settings.game_path.trim().is_empty() {
                Some(s.settings.game_path.as_str())
            } else {
                s.settings.extra_games.first().map(String::as_str)
            }
        })
        .unwrap_or("");
    let watched: Vec<&str> = s.settings.all_game_paths();
    let apps_json: Vec<serde_json::Value> = open_apps
        .iter()
        .take(15)
        .map(|(name, title, path)| json!({"Name": name, "Title": title, "Path": path}))
        .collect();
    let (active_app, active_title, active_path) = fg_app.unwrap_or(("", "", ""));
    json!({
        "Today": s.total() / 1000,
        "Round": s.round_milliseconds / 1000,
        "Date": today().date_naive().to_string(),
        "Game": Path::new(game_file).file_name().unwrap_or_default().to_string_lossy(),
        "Timing": if !s.settings.enabled { "disabled" } else if playing { "playing" } else { "idle" },
        "Lesson": if s.practice_required { s.active_lesson.as_str() } else { "None" },
        "Revision": s.remote_revision,
        "Command": s.last_remote_command,
        "TimerReset": s.timer_reset_seq,
        "ActiveApp": active_app,
        "ActiveTitle": active_title,
        "ActivePath": active_path,
        "WatchedGames": watched,
        "OpenApps": apps_json,
    })
    .to_string()
    .into_bytes()
}
/// 心跳独立于素材传输，下载较大文件时仍能接收家长指令。
pub fn heartbeat(code: &str, payload: &[u8]) -> Result<Update> {
    let mut bytes = Vec::new();
    request(code, "/sync", payload, &mut bytes, 65536)?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn sync(
    code: &str,
    payload: &[u8],
    dir: &Path,
    revision: u64,
    studying: bool,
) -> Result<Update> {
    prepare_policy(heartbeat(code, payload)?, code, dir, revision, studying, &[])
}

fn prepare_policy(mut update: Update, code: &str, dir: &Path, revision: u64, studying: bool, keep: &[String]) -> Result<Update> {
    update.policy = update.policy.filter(|p| !studying && p.revision > revision);
    if let Some(p) = &mut update.policy {
        ensure!(
            (1..=240).contains(&p.minutes)
                && (6..=96).contains(&p.practice_length)
                && p.videos.len() <= 200
                && (p.mode == "Typing"
                    || (p.mode == "Video" && !p.videos.is_empty())
                    || p.mode == "Alternating"),
            "学习规则不完整"
        );
        ensure!(
            p.tasks.len() <= SUBJECTS.len() + 1
                && p.tasks
                    .iter()
                    .all(|t| *t == "Video" || SUBJECTS.iter().any(|(id, _)| id == t)),
            "交替任务无效"
        );
        let needs_video = p.mode == "Video"
            || p.mode == "Alternating"
                && (p.tasks.is_empty() || p.tasks.iter().any(|t| t == "Video"));
        ensure!(!needs_video || !p.videos.is_empty(), "请为视频任务添加章节");
        ensure!(
            p.mode != "Alternating" || p.tasks.is_empty() || p.tasks.len() >= 2,
            "交替练习至少勾选两项"
        );
        ensure!(
            SUBJECTS.iter().any(|(id, _)| *id == p.subject),
            "学习科目无效"
        );
        fs::create_dir_all(dir)?;
        // 本轮分批下载时同时保护正在使用的章节和新计划已下载的部分。
        let mut protected = keep.to_vec();
        protected.extend(p.videos.iter().cloned());
        protected.push(p.bank.clone());
        if !p.bank.is_empty() {
            ensure!(
                p.subject != "WorkBuddy",
                "AI 启蒙使用内置阅读选择题课程，不能指定 CSV 题库"
            );
            p.questions = parse(&fs::read(asset(code, dir, &p.bank, "csv", &protected)?)?, b',')?;
            ensure!(
                p.questions
                    .rows
                    .iter()
                    .all(|l| l.answer.is_empty() == (p.subject == "Pinyin")),
                "服务器题库与科目不匹配"
            );
        }
        ensure!(
            p.video_names.is_empty() || p.video_names.len() == p.videos.len(),
            "视频章节名称不完整"
        );
        ensure!(
            p.video_names.iter().all(|name| name.chars().count() <= 260),
            "视频章节名称过长"
        );
        for file in &mut p.videos {
            *file = asset(code, dir, file, "mp4", &protected)?;
        }
    }
    Ok(update)
}

/// 旧版单线程同步入口，沿用相同的心跳、学习计划和素材传输逻辑。
pub fn exchange(
    code: &str,
    payload: &[u8],
    dir: &Path,
    revision: u64,
    studying: bool,
    pending: Vec<UploadAsset>,
) -> Result<Update> {
    let mut update = heartbeat(code, payload)?;
    update.policy = update.policy.filter(|p| !studying && p.revision > revision);
    transfer(code, dir, update, pending, Vec::new())
}

/// 仅允许一个素材任务运行，防止多个下载任务竞争同一缓存临时文件。
pub fn transfer(code: &str, dir: &Path, mut update: Update, pending: Vec<UploadAsset>, mut keep_ids: Vec<String>) -> Result<Update> {
    update = prepare_policy(update, code, dir, 0, false, &keep_ids)?;
    let mut pending = pending;
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    #[derive(Deserialize)]
    struct Catalog {
        #[serde(rename = "Assets")]
        assets: Vec<SharedAsset>,
        #[serde(rename = "Paused", default)]
        paused: bool,
    }
    fs::create_dir_all(dir)?;
    let mut bytes = Vec::new();
    request(code, "/library", &[], &mut bytes, 1024 * 1024)?;
    let mut catalog: Catalog = serde_json::from_slice(&bytes)?;
    if catalog.paused {
        update.paused = true;
        update.transfer_error = "家长已暂停素材同步".into();
        return Ok(update);
    }
    let mut uploaded = vec![];
    let mut transfer_error = String::new();
    for item in &mut pending {
        let result = (|| -> Result<()> {
            let path = Path::new(&item.file);
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            ensure!(ext == "csv" || ext == "mp4", "待同步素材格式无效");
            let size = fs::metadata(path)?.len();
            ensure!(
                size > 0
                    && size
                        <= if ext == "csv" {
                            2 * 1024 * 1024
                        } else {
                            512 * 1024 * 1024
                        },
                "待同步素材大小无效"
            );
            let mut hash = Sha256::new();
            std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
            let id = format!("{:x}", hash.finalize());
            item.id = id.clone();
            if !catalog.assets.iter().any(|asset| asset.id == id) {
                let route = format!(
                    "/upload/{id}/{}",
                    URL_SAFE_NO_PAD.encode(item.name.as_bytes())
                );
                let mut response = Vec::new();
                request_stream(
                    code,
                    &route,
                    fs::File::open(path)?,
                    size,
                    "application/octet-stream",
                    &mut response,
                    4096,
                )?;
                let result: serde_json::Value = serde_json::from_slice(&response)?;
                ensure!(result["Id"].as_str() == Some(&id), "素材上传结果无效");
                catalog.assets.push(SharedAsset {
                    id: id.clone(),
                    name: item.name.clone(),
                    kind: if ext == "csv" { "bank" } else { "video" }.into(),
                    size,
                    file: String::new(),
                });
            }
            let cached = dir.join(format!("{id}.{ext}"));
            if !correct(&cached, &id) {
                let tmp = cached.with_extension("part");
                fs::copy(path, &tmp)?;
                if !correct(&tmp, &id) {
                    let _ = fs::remove_file(tmp);
                    anyhow::bail!("上传期间素材发生变化");
                }
                fs::rename(tmp, &cached)?;
            }
            keep_ids.push(id);
            Ok(())
        })();
        if result.is_ok() {
            uploaded.push(item.clone());
        } else {
            transfer_error = format!("{} 上传失败，请检查文件或网络", item.name);
        }
    }

    if let Some(p) = &update.policy {
        if !p.bank.is_empty() {
            keep_ids.push(p.bank.clone());
        }
        for v in &p.videos {
            if let Some(stem) = Path::new(v).file_stem().and_then(|s| s.to_str()) {
                keep_ids.push(stem.to_string());
            }
        }
    }
    let mut bg_downloads = 0usize;
    for item in &mut catalog.assets {
        ensure!(
            item.id.len() == 64 && item.id.bytes().all(|b| b.is_ascii_hexdigit()),
            "云端素材编号无效"
        );
        ensure!(
            item.size > 0
                && item.size
                    <= if item.kind == "bank" {
                        2 * 1024 * 1024
                    } else {
                        512 * 1024 * 1024
                    },
            "云端素材大小无效"
        );
        ensure!(
            item.kind == "video" || item.kind == "bank",
            "云端素材类型无效"
        );
        ensure!(item.name.chars().count() <= 260, "云端素材名称过长");
        let ext = if item.kind == "video" { "mp4" } else { "csv" };
        let cached = dir.join(format!("{}.{ext}", item.id));
        let present = fs::metadata(&cached).is_ok_and(|m| m.len() == item.size);
        if present {
            item.file = cached.to_string_lossy().into_owned();
            continue;
        }
        // 本地磁盘优先：空间充足时提前把素材拖到本地硬盘永久复用；每次同步最多后台预下 1 个大视频，避免阻塞远程指令与心跳。
        let in_policy = keep_ids.iter().any(|k| k == &item.id);
        if !in_policy && item.kind == "video" && bg_downloads >= 1 {
            item.file = String::new();
            continue;
        }
        evict_unused_cache(dir, &keep_ids, item.size);
        let low_disk = free_disk_bytes(dir)
            .is_some_and(|free| free < item.size.saturating_add(DISK_RESERVE_BYTES));
        if low_disk && !in_policy {
            item.file = String::new();
            continue;
        }
        if !in_policy && item.kind == "video" {
            bg_downloads += 1;
        }
        item.file = match asset(code, dir, &item.id, ext, &keep_ids) {
            Ok(file) => file,
            Err(_) => {
                transfer_error = format!("{} 下载失败，将自动重试", item.name);
                String::new()
            }
        };
    }
    update.library = catalog.assets;
    update.uploaded = uploaded;
    update.transfer_error = transfer_error;
    Ok(update)
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ReleaseInfo {
    pub version: String,
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub download_path: String,
}

pub fn parse_version(v: &str) -> Vec<u32> {
    v.trim()
        .trim_start_matches(['v', 'V'])
        .split('.')
        .map(|part| {
            part.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse::<u32>()
                .unwrap_or(0)
        })
        .collect()
}

pub fn is_newer_version(remote: &str, local: &str) -> bool {
    let r = parse_version(remote);
    let l = parse_version(local);
    let len = r.len().max(l.len());
    for i in 0..len {
        let rv = *r.get(i).unwrap_or(&0);
        let lv = *l.get(i).unwrap_or(&0);
        if rv != lv {
            return rv > lv;
        }
    }
    false
}

pub fn check_release(server: &str) -> Result<ReleaseInfo> {
    let mut bytes = Vec::new();
    request(server.trim(), "/release", &[], &mut bytes, 32768)?;
    let info: ReleaseInfo = serde_json::from_slice(&bytes).context("版本清单格式无效")?;
    ensure!(!info.version.trim().is_empty(), "服务器未返回有效版本号");
    ensure!(
        info.sha256.len() == 64 && info.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
        "服务器未返回有效的安装包安全校验码"
    );
    Ok(info)
}

pub fn download_release(server: &str, info: &ReleaseInfo) -> Result<std::path::PathBuf> {
    ensure!(
        info.download_path.is_empty() || info.download_path == "/download/setup",
        "版本清单下载路径无效"
    );
    let route = "/download/setup";
    let clean_ver: String = info
        .version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
        .collect();
    let base = std::env::temp_dir().join(format!(
        "PinyinBreak-Update-{}-{:016x}.exe",
        if clean_ver.is_empty() { "latest" } else { &clean_ver },
        rand::random::<u64>()
    ));
    let part = base.with_extension("exe.part");
    let _ = fs::remove_file(&part);
    let result = request(
        server.trim(),
        route,
        &[],
        fs::File::create(&part)?,
        64 * 1024 * 1024,
    );
    if let Err(err) = result {
        let _ = fs::remove_file(&part);
        return Err(err);
    }
    if !correct(&part, &info.sha256.to_ascii_lowercase()) {
        let _ = fs::remove_file(&part);
        anyhow::bail!("安装包 SHA-256 校验失败，已中止更新以保障电脑安全");
    }
    let _ = fs::remove_file(&base);
    fs::rename(&part, &base)?;
    Ok(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_reject_expired_and_replayed_ids() {
        let mut s = Session::default();
        let command = |id, action: &str, expires| Some(Command {
            id,
            action: action.to_owned(),
            expires,
            target: String::new(),
        });
        let future = chrono::Utc::now().timestamp() as f64 + 60.0;
        s.apply_command(command(1, "start", future));
        assert!(!s.practice_required);
        s.settings.pin_hash = "test".into();
        s.apply_command(command(1, "start", future));
        assert!(s.practice_required);
        s.apply_command(command(2, "release", 0.0));
        s.apply_command(command(1, "release", future));
        assert!(s.practice_required);
        s.apply_command(command(2, "release", future));
        assert!(!s.practice_required);
        assert_eq!(s.last_remote_command, 2);
        let report: serde_json::Value = serde_json::from_slice(&status(&s, false)).unwrap();
        assert_eq!(report["Lesson"], "None");
        assert_eq!(report["Command"], 2);
        assert_eq!(report["Date"].as_str().unwrap().len(), 10);
        assert_eq!(report["TimerReset"], 0);
        assert_eq!(report.as_object().unwrap().len(), 14);

        // Remote add_game and remove_game commands
        s.apply_command(Some(Command {
            id: 5,
            action: "add_game".into(),
            expires: future,
            target: r"D:\QQGame\LordGame.exe".into(),
        }));
        assert_eq!(s.settings.game_path, r"D:\QQGame\LordGame.exe");
        assert!(s.settings.enabled);
        s.apply_command(Some(Command {
            id: 6,
            action: "add_game".into(),
            expires: future,
            target: r"D:\QQGame\MJ.exe".into(),
        }));
        assert_eq!(s.settings.extra_games, vec![r"D:\QQGame\MJ.exe"]);
        s.apply_command(Some(Command {
            id: 7,
            action: "remove_game".into(),
            expires: future,
            target: r"D:\QQGame\LordGame.exe".into(),
        }));
        assert_eq!(s.settings.game_path, r"D:\QQGame\MJ.exe");
        assert!(s.settings.extra_games.is_empty());

        // Remote reset_round and reset_today commands
        s.record(180_000);
        assert_eq!(s.round_milliseconds, 180_000);
        assert_eq!(s.total(), 180_000);
        s.apply_command(command(8, "reset_round", future));
        assert_eq!(s.round_milliseconds, 0);
        assert_eq!(s.total(), 180_000);
        assert_eq!(s.timer_reset_seq, 0);

        s.record(60_000);
        s.apply_command(command(9, "reset_today", future));
        assert_eq!(s.round_milliseconds, 0);
        assert_eq!(s.total(), 0);
        assert_eq!(s.timer_reset_seq, 1);

        let open = vec![(
            "LordGame.exe".into(),
            "欢乐斗地主".into(),
            r"D:\QQGame\LordGame.exe".into(),
        )];
        let sub_report: serde_json::Value = serde_json::from_slice(&status_with_apps(
            &s,
            true,
            Some(r"D:\QQGame\LordGame.exe"),
            Some(("LordGame.exe", "欢乐斗地主", r"D:\QQGame\LordGame.exe")),
            &open,
        ))
        .unwrap();
        assert_eq!(sub_report["Game"], "LordGame.exe");
        assert_eq!(sub_report["ActiveApp"], "LordGame.exe");
        assert_eq!(sub_report["ActiveTitle"], "欢乐斗地主");
        assert_eq!(sub_report["OpenApps"].as_array().unwrap().len(), 1);
        assert_eq!(sub_report["TimerReset"], 1);
    }

    #[test]
    fn editing_defers_policy_until_next_sync() -> Result<()> {
        let mut s = Session::default();
        let policy = json!({"Policy":{"Revision":2,"Minutes":20,"PracticeLength":6,
            "Subject":"Math","Mode":"Typing","Bank":"","Videos":[]}});
        s.apply_update(serde_json::from_value(policy.clone())?, true);
        assert_eq!(s.remote_revision, 0);
        s.apply_update(serde_json::from_value(policy)?, false);
        assert_eq!(s.remote_revision, 2);
        assert_eq!(s.settings.subject, "Math");

        // Pausing sync must preserve previously cached shared library items
        s.library.push(SharedAsset {
            id: "a".repeat(64),
            name: "demo.mp4".into(),
            kind: "video".into(),
            size: 1024,
            file: "cached.mp4".into(),
        });
        let paused_update = Update {
            library: vec![],
            uploaded: vec![],
            transfer_error: "家长已暂停素材同步".into(),
            paused: true,
            policy: None,
            command: None,
        };
        s.apply_update(paused_update, false);
        assert_eq!(s.library.len(), 1);
        assert_eq!(s.transfer_error, "家长已暂停素材同步");
        Ok(())
    }

    #[test]
    fn compares_semver_versions_correctly() {
        assert!(is_newer_version("2.4.1", "2.4.0"));
        assert!(is_newer_version("v2.10.0", "2.4.9"));
        assert!(is_newer_version("3.0.0", "2.9.9"));
        assert!(!is_newer_version("2.4.0", "2.4.0"));
        assert!(!is_newer_version("2.3.9", "2.4.0"));
    }

    #[test]
    fn continues_counting_across_midnight_rollover() {
        use chrono::{FixedOffset, NaiveDate, TimeZone};
        let tz = FixedOffset::east_opt(8 * 3600).unwrap();
        let mut s = Session::default();
        let dec17 = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();
        let dec18 = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();

        let t1 = tz.from_local_datetime(&dec17.and_hms_milli_opt(23, 59, 59, 900).unwrap()).unwrap();
        s.record_at(500, t1);
        assert_eq!(s.total_on(dec17), 500);
        assert_eq!(s.total_on(dec18), 0);

        // Cross midnight: 100ms belongs to Dec 17, 100ms belongs to Dec 18
        let t2 = tz.from_local_datetime(&dec18.and_hms_milli_opt(0, 0, 0, 100).unwrap()).unwrap();
        s.record_at(200, t2);
        assert_eq!(s.total_on(dec17), 600);
        assert_eq!(s.total_on(dec18), 100);
        assert_eq!(s.round_milliseconds, 700);

        // Continue playing at 00:05:00
        let t3 = tz.from_local_datetime(&dec18.and_hms_milli_opt(0, 5, 0, 0).unwrap()).unwrap();
        s.record_at(1000, t3);
        assert_eq!(s.total_on(dec18), 1100);
        assert_eq!(s.round_milliseconds, 1700);
    }

    #[test]
    fn parses_oss_cdn_redirect_urls() {
        let (https, host, port, pq) =
            parse_redirect_url("https://cdn.example.com/blobs/abc123?auth_key=1-2-0-deadbeef").unwrap();
        assert!(https);
        assert_eq!(host, "cdn.example.com");
        assert_eq!(port, 443);
        assert_eq!(pq, "/blobs/abc123?auth_key=1-2-0-deadbeef");

        let (https2, host2, port2, pq2) =
            parse_redirect_url("http://127.0.0.1:9000/test.mp4").unwrap();
        assert!(!https2);
        assert_eq!(host2, "127.0.0.1");
        assert_eq!(port2, 9000);
        assert_eq!(pq2, "/test.mp4");
    }

    #[test]
    fn evict_preserves_keep_ids_when_space_tight() {
        let dir = std::env::temp_dir().join(format!("pb-cache-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let keep_id = "a".repeat(64);
        let drop_id = "b".repeat(64);
        let keep_file = dir.join(format!("{keep_id}.mp4"));
        let drop_file = dir.join(format!("{drop_id}.mp4"));
        fs::write(&keep_file, b"keep").unwrap();
        fs::write(&drop_file, b"drop").unwrap();

        // Request an impossibly huge needed_bytes so eviction triggers deterministically.
        evict_unused_cache(&dir, &[keep_id.clone()], u64::MAX / 2);
        assert!(keep_file.is_file());
        assert!(!drop_file.is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}
