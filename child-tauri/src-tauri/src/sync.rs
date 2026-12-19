use super::*;
use std::sync::mpsc::{channel, Receiver};

type Job = Receiver<(String, Result<cloud::Update>)>;

/// 心跳和素材分别限一个并发请求。切换设备后按原配对凭据丢弃延迟响应。
pub(super) struct Remote {
    pub next: Instant,
    beat: Option<Job>,
    assets: Option<Job>,
    failed: bool,
    online: bool,
    last_status: Value,
}
impl Remote {
    pub fn new() -> Self {
        Self {
            next: Instant::now(),
            beat: None,
            assets: None,
            failed: false,
            online: false,
            last_status: Value::Null,
        }
    }
}
impl Engine {
    pub fn status(&self) -> Value {
        let paired = !self.s.settings.pairing_code.is_empty();
        let r = &self.remote;
        let label = if !paired {
            "暂停"
        } else if r.beat.is_some() {
            "正在同步"
        } else if r.failed {
            "同步失败"
        } else if r.online {
            "在线"
        } else {
            "正在同步"
        };
        json!({"paired":paired,"sync":label,"transfer":self.s.transfer_error,"pending":self.s.pending_uploads.len(),
            "today":self.s.total()/1000,"round":self.s.round_milliseconds/1000,"playing":self.playing,"saveError":self.saving_failed})
    }

    pub fn sync(&mut self, app: &AppHandle) {
        let code = self.s.settings.pairing_code.clone();
        if let Some((key, result)) = self
            .remote
            .assets
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            self.remote.assets = None;
            if key == code {
                if let Ok(update) = result {
                    let changed = !update.paused && self.s.library != update.library;
                    self.dirty |= changed
                        || update.policy.is_some()
                        || !update.uploaded.is_empty()
                        || self.s.transfer_error != update.transfer_error;
                    self.s.apply_update(update, self.panel.is_some());
                    if changed {
                        let _ = app.emit_to("main", "library", ());
                    }
                } else {
                    self.s.transfer_error = "素材或计划同步失败，稍后重试".into();
                }
            }
        }
        if let Some((key, result)) = self.remote.beat.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.remote.beat = None;
            if key == code {
                self.remote.failed = result.is_err();
                self.remote.online = result.is_ok();
                if let Ok(mut update) = result {
                    let last = self.s.last_remote_command;
                    self.s.apply_command(update.command.take());
                    if self.s.last_remote_command != last {
                        let _ = self.persist();
                        self.remote.next = Instant::now();
                    }
                    if self.remote.assets.is_none() {
                        update.policy = update.policy.filter(|p| {
                            !self.s.practice_required
                                && self.panel.is_none()
                                && p.revision > self.s.remote_revision
                        });
                        let keep = self
                            .s
                            .settings
                            .video_paths
                            .files
                            .iter()
                            .chain([&self.s.active_video])
                            .filter_map(|file| {
                                std::path::Path::new(file)
                                    .file_stem()?
                                    .to_str()
                                    .map(str::to_owned)
                            })
                            .collect();
                        let dir = self.s.settings.material_root(&self.dir).join("Remote");
                        let pending = self.s.pending_uploads.clone();
                        let (tx, rx) = channel();
                        self.remote.assets = Some(rx);
                        std::thread::spawn(move || {
                            let result = cloud::transfer(&key, &dir, update, pending, keep);
                            let _ = tx.send((key, result));
                        });
                    }
                }
            }
        }
        if !code.is_empty() && self.remote.beat.is_none() && Instant::now() >= self.remote.next {
            let open_apps: Vec<(String, String, String)> = unsafe { native::list_open_apps() }
                .into_iter()
                .map(|a| (a.name, a.title, a.path))
                .collect();
            let fg_ref = self
                .fg_app
                .as_ref()
                .map(|a| (a.name.as_str(), a.title.as_str(), a.path.as_str()));
            let payload = cloud::status_with_apps(
                &self.s,
                self.playing,
                self.active_game.as_deref(),
                fg_ref,
                &open_apps,
            );
            let (tx, rx) = channel();
            self.remote.beat = Some(rx);
            self.remote.next = Instant::now() + Duration::from_secs(5);
            let key = code;
            std::thread::spawn(move || {
                let result = cloud::heartbeat(&key, &payload);
                let _ = tx.send((key, result));
            });
        }
        let status = self.status();
        if status != self.remote.last_status {
            if let Some(icon) = app.tray_by_id("child") {
                let _ = icon.set_tooltip(Some(format!(
                    "学习端 · 今日 {} 分钟 · 本轮 {} 分钟 · {}",
                    self.s.total() / 60000,
                    self.s.round_milliseconds / 60000,
                    status["sync"].as_str().unwrap()
                )));
            }
            let _ = app.emit_to("main", "status", &status);
            self.remote.last_status = status;
        }
    }
}
