use super::*;
use model::{Lines, UploadAsset, VideoTitle, SUBJECTS};
use std::{fs, path::Path};

/// 原始题库和导入文件只保存在授权窗口的草稿中，取消时销毁。
pub(super) struct Draft {
    bank: Lines,
    imported: bool,
    material_dir: String,
    videos: Vec<UploadAsset>,
    release: Option<cloud::ReleaseInfo>,
    busy: bool,
}

fn default_true() -> bool {
    true
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Form {
    game: String,
    #[serde(default)]
    extra_games: Vec<String>,
    title: String,
    minutes: u64,
    count: usize,
    #[serde(default)]
    face_grace: u32,
    enabled: bool,
    autorun: bool,
    mode: String,
    subject: String,
    tasks: Vec<String>,
    videos: Vec<String>,
    pin: String,
    confirm: String,
    #[serde(default = "default_true")]
    close: bool,
}

fn duration(file: &str) -> windows::core::Result<u64> {
    use windows::{
        core::{w, PCWSTR},
        Win32::{
            System::Com::StructuredStorage::PropVariantToUInt64, UI::Shell::PropertiesSystem::*,
        },
    };
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreFromParsingName(
            PCWSTR(native::wide(file).as_ptr()),
            None,
            GPS_DEFAULT,
        )?;
        let mut key = Default::default();
        PSGetPropertyKeyFromName(w!("System.Media.Duration"), &mut key)?;
        Ok(PropVariantToUInt64(&store.GetValue(&key)?)? / 10000)
    }
}

fn chapter(s: &Session, item: &UploadAsset) -> Value {
    let p = s.chapters.iter().find(|c| c.file == item.file);
    let pos = p.map_or(0, |c| c.position);
    let percent = if p.is_some_and(|c| c.completed) {
        Some(100)
    } else if pos == 0 {
        Some(0)
    } else {
        duration(&item.file)
            .ok()
            .filter(|d| *d > 0)
            .map(|d| (pos.saturating_mul(100) / d).min(99))
    };
    json!({"file":item.file,"name":item.name,"percent":percent,"seconds":pos/1000})
}

fn view(e: &mut Engine) -> Value {
    let c = &e.s.settings;
    let videos: Vec<_> = c
        .video_paths
        .files
        .iter()
        .map(|file| {
            let name = c
                .video_titles
                .iter()
                .find(|v| v.file == *file)
                .map(|v| v.name.clone())
                .unwrap_or_else(|| {
                    Path::new(file)
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                });
            UploadAsset {
                id: String::new(),
                file: file.clone(),
                name,
            }
        })
        .collect();
    let rows: Vec<_> = videos.iter().map(|v| chapter(&e.s, v)).collect();
    e.panel = Some(Draft {
        bank: c.question_bank.clone(),
        imported: false,
        material_dir: c.material_dir.clone(),
        videos,
        release: None,
        busy: false,
    });
    json!({"status":e.status(),"version":env!("CARGO_PKG_VERSION"),"hasPin":!c.pin_hash.is_empty(),
        "storage":c.material_root(&e.dir),"subjects":SUBJECTS,"rows":rows,"bank":c.question_bank.rows.len(),
        "form":{"game":c.game_path,"extraGames":c.extra_games,"title":c.title_keyword,"minutes":c.limit_minutes,"count":c.practice_length,
        "faceGrace":if c.face_grace_seconds >= 4 { 4 } else { 2 },"enabled":c.enabled,"autorun":c.start_with_windows,"mode":c.lesson_mode,"subject":c.subject,
        "tasks":c.selected_tasks,"pin":"","confirm":""}})
}

#[tauri::command]
pub fn auth(window: WebviewWindow, action: String, pin: String) -> Response {
    let app = window.app_handle();
    with_engine(app, |e| -> Result<Value> {
        ensure!(
            window.label() == "main" && !e.s.practice_required,
            "学习期间请使用紧急解锁"
        );
        if action == "close" {
            e.panel = None;
            window.hide()?;
            return Ok(Value::Null);
        }
        if !e.s.settings.pin_hash.is_empty() {
            if action == "open" {
                return Ok(json!({"locked":true,"quit":e.quitting}));
            }
            e.verify(&pin)?;
        }
        if e.quitting {
            e.persist()?;
            app.exit(0);
            return Ok(Value::Null);
        }
        Ok(view(e))
    })
    .map_err(|err| err.to_string())
}

fn save(e: &mut Engine, f: Form) -> Result<bool> {
    let d = e.panel.as_ref().unwrap();
    ensure!(!d.busy, "正在处理连接或更新，请稍后保存");
    ensure!(
        (1..=240).contains(&f.minutes) && (6..=96).contains(&f.count),
        "游戏时间 1–240 分钟，每轮练习 6–96 字或题"
    );
    let subject = |id: &str| SUBJECTS.iter().any(|(k, _)| *k == id);
    ensure!(
        subject(&f.subject) && matches!(f.mode.as_str(), "Typing" | "Video" | "Alternating"),
        "学习模式或科目无效"
    );
    ensure!(
        f.tasks.iter().all(|t| subject(t) || t == "Video")
            && f.tasks
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                == f.tasks.len(),
        "交替项目无效"
    );
    ensure!(
        f.mode != "Alternating" || f.tasks.len() >= 2,
        "交替练习至少勾选两项"
    );
    let video =
        f.mode == "Video" || f.mode == "Alternating" && f.tasks.iter().any(|t| t == "Video");
    ensure!(!video || !f.videos.is_empty(), "请先添加视频章节");
    ensure!(f.videos.len() <= 200, "最多添加 200 个视频章节");
    ensure!(f.confirm == f.pin, "两次 PIN 输入不一致");
    let mut next = e.s.clone();
    let c = &mut next.settings;
    if c.pin_hash.is_empty() || !f.pin.is_empty() {
        c.set_pin(&f.pin)?;
    }
    if c.game_path != f.game {
        c.game_path = if f.game.trim().is_empty() {
            String::new()
        } else {
            unsafe { native::resolve(&f.game)? }
        };
    }
    let mut extras = Vec::new();
    for item in f.extra_games {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        let resolved = if e
            .s
            .settings
            .extra_games
            .iter()
            .any(|old| old.eq_ignore_ascii_case(trimmed))
        {
            trimmed.to_string()
        } else {
            unsafe { native::resolve(trimmed)? }
        };
        if !resolved.eq_ignore_ascii_case(&c.game_path)
            && !extras
                .iter()
                .any(|x: &String| x.eq_ignore_ascii_case(&resolved))
        {
            ensure!(extras.len() < 20, "最多添加 20 个额外游戏程序");
            extras.push(resolved);
        }
    }
    c.extra_games = extras;
    c.enabled = f.enabled && !c.all_game_paths().is_empty();
    c.title_keyword = f.title.trim().into();
    c.start_with_windows = f.autorun;
    c.limit_minutes = f.minutes;
    c.practice_length = f.count;
    c.face_grace_seconds = if f.face_grace >= 4 { 4 } else { 2 };
    c.lesson_mode = f.mode;
    c.selected_tasks = f.tasks;
    c.subject = f.subject;
    c.question_bank = d.bank.clone();
    ensure!(
        c.subject != "WorkBuddy" || d.bank.rows.is_empty(),
        "AI 启蒙使用内置题库"
    );
    ensure!(
        d.bank
            .rows
            .iter()
            .all(|l| l.answer.is_empty() == (c.subject == "Pinyin")),
        "题库与科目不匹配"
    );
    c.video_paths.files.clear();
    c.video_titles.clear();
    let mut imports = vec![];
    for file in f.videos {
        let item = d
            .videos
            .iter()
            .find(|v| v.file == file)
            .context("章节来源无效")?;
        ensure!(!c.video_paths.files.contains(&file), "重复的视频章节");
        if !e.s.settings.video_paths.files.contains(&file) && item.id.is_empty() {
            imports.push(item.clone());
        }
        c.video_titles.push(VideoTitle {
            file: file.clone(),
            name: item.name.clone(),
        });
        c.video_paths.files.push(file);
    }
    c.material_dir.clone_from(&d.material_dir);
    let root = c.material_root(&e.dir);
    if c.material_dir != e.s.settings.material_dir {
        for folder in ["Remote", "Outbox"] {
            let dir = root.join(folder);
            fs::create_dir_all(&dir).context("无法创建素材目录")?;
            let path = dir.join(format!(".probe-{}", rand::random::<u64>()));
            fs::File::create_new(&path).context("素材目录不可写，请选择其他位置")?;
            fs::remove_file(path).context("素材目录缺少删除权限")?;
        }
    }
    next.queue_imports(&root, imports, d.imported)?;
    native::set_autorun(f.autorun).context("无法更新开机自启")?;
    if next.save(&e.dir).is_err() {
        native::set_autorun(e.s.settings.start_with_windows)?;
        anyhow::bail!("无法保存设置，请检查磁盘空间");
    }
    e.s = next;
    e.remote.next = Instant::now();
    if f.close {
        e.panel = None;
    }
    Ok(f.close)
}

fn add(e: &mut Engine, items: Vec<UploadAsset>) -> Result<Value> {
    for v in &items {
        let size = fs::metadata(&v.file)?.len();
        ensure!(
            v.file.to_lowercase().ends_with(".mp4") && size > 0 && size <= 512 * 1024 * 1024,
            "请选择不超过 512 MB 的有效 MP4"
        );
    }
    let rows: Vec<_> = items.iter().map(|v| chapter(&e.s, v)).collect();
    let draft = e.panel.as_mut().unwrap();
    for item in items {
        if !draft.videos.iter().any(|v| v.file == item.file) {
            draft.videos.push(item);
        }
    }
    Ok(json!({"rows":rows}))
}

fn bank(e: &mut Engine, file: &str, imported: bool) -> Result<Value> {
    ensure!(
        fs::metadata(file)?.len() <= 2 * 1024 * 1024,
        "题库超过 2 MB"
    );
    let sep = if file.to_lowercase().ends_with(".tsv") {
        b'\t'
    } else {
        b','
    };
    let d = e.panel.as_mut().unwrap();
    d.bank = model::parse(&fs::read(file)?, sep)?;
    d.imported = imported;
    Ok(json!({"bank":d.bank.rows.len(),"pinyin":d.bank.rows[0].answer.is_empty()}))
}

#[tauri::command]
pub fn settings(window: WebviewWindow, action: String, data: Value) -> Response {
    with_engine(window.app_handle(), |e| -> Result<Value> {
        e.guard(&window)?;
        match action.as_str() {
            "save" => {
                let saved_release = e.panel.as_ref().and_then(|d| d.release.clone());
                let should_close = save(e, serde_json::from_value(data).context("请完整填写设置")?)?;
                if should_close {
                    window.hide()?;
                } else {
                    let fresh = view(e);
                    if let Some(d) = e.panel.as_mut() {
                        d.release = saved_release;
                    }
                    return Ok(fresh);
                }
            }
            "defaultStorage" => {
                e.panel.as_mut().unwrap().material_dir.clear();
                return Ok(json!(e.dir));
            }
            "reset" => {
                let draft = e.panel.as_mut().unwrap();
                draft.bank = Lines::default();
                draft.imported = false;
            }
            "resetTimer" => {
                match data.as_str() {
                    Some("today") => e.s.reset_today(),
                    Some("round") | None => e.s.reset_round(),
                    _ => anyhow::bail!("无效的重置方式"),
                }
                e.persist()?;
                e.remote.next = Instant::now();
                return Ok(e.status());
            }
            "windows" => {
                let mut list: Vec<(String, String)> = vec![];
                unsafe {
                    EnumWindows(Some(native::collect), &mut list as *mut _ as isize);
                }
                return Ok(json!(list));
            }
            "library" => {
                let items = e.s.library.iter().map(|v| {
                    json!({
                        "id": v.id, "kind": v.kind, "name": v.name,
                        "size": v.size, "cached": Path::new(&v.file).is_file()
                    })
                });
                return Ok(Value::Array(items.collect()));
            }
            "use" => {
                let v =
                    e.s.library
                        .iter()
                        .find(|v| data.as_str() == Some(&v.id))
                        .context("素材已变化")?
                        .clone();
                ensure!(Path::new(&v.file).is_file(), "素材仍在下载");
                if v.kind == "video" {
                    return add(
                        e,
                        vec![UploadAsset {
                            id: v.id,
                            file: v.file,
                            name: v.name,
                        }],
                    );
                }
                return bank(e, &v.file, false);
            }
            _ => anyhow::bail!("操作无效"),
        }
        Ok(Value::Null)
    })
    .map_err(|err| err.to_string())
}

// 系统文件对话框会运行嵌套消息循环，等待期间不能持有会话锁。
#[tauri::command]
pub fn pick(window: WebviewWindow, kind: String) -> Response {
    fn select(w: &WebviewWindow, kind: &str) -> Result<Value> {
        let app = w.app_handle();
        with_engine(app, |e| e.guard(w))?;
        let owner = w.hwnd()?.0;
        let items = unsafe {
            match kind {
                "game" | "extraGame" => {
                    return native::browse(owner, "游戏程序或快捷方式\0*.exe;*.lnk\0")
                        .map(|p| native::resolve(&p))
                        .transpose()
                        .map(|p| json!(p))
                }
                "bank" => {
                    let Some(file) = native::browse(owner, "学习题库\0*.csv;*.tsv\0") else {
                        return Ok(Value::Null);
                    };
                    return with_engine(app, |e| {
                        e.guard(w)?;
                        bank(e, &file, true)
                    });
                }
                "storage" => {
                    let Some(folder) = native::choose_folder(owner)? else {
                        return Ok(Value::Null);
                    };
                    return with_engine(app, |e| {
                        e.guard(w)?;
                        // 缓存淘汰仅作用于专属子目录。
                        let path = folder.join("PinyinBreak-Materials");
                        e.panel.as_mut().unwrap().material_dir = path.to_string_lossy().into_owned();
                        Ok(json!(path))
                    });
                }
                "folder" => {
                    let Some(folder) = native::choose_folder(owner)? else {
                        return Ok(Value::Null);
                    };
                    native::folder_videos(&folder)?
                }
                "video" => native::browse_videos(owner)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|file| UploadAsset {
                        name: Path::new(&file)
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        file,
                        id: String::new(),
                    })
                    .collect(),
                _ => anyhow::bail!("不支持的导入类型"),
            }
        };
        with_engine(app, |e| {
            e.guard(w)?;
            add(e, items)
        })
    }
    select(&window, &kind).map_err(|err| err.to_string())
}

fn busy(w: &WebviewWindow) -> Result<Option<cloud::ReleaseInfo>, String> {
    with_engine(w.app_handle(), |e| -> Result<_> {
        e.guard(w)?;
        let d = e.panel.as_mut().unwrap();
        ensure!(!d.busy, "请等待当前操作完成");
        d.busy = true;
        Ok(d.release.clone())
    })
    .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn connection(window: WebviewWindow, digits: String) -> Response {
    busy(&window)?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        if digits.is_empty() {
            Ok(String::new())
        } else {
            cloud::enroll(cloud::SERVER, &digits)
        }
    })
    .await;
    with_engine(window.app_handle(), |e| -> Result<Value> {
        if let Some(d) = &mut e.panel {
            d.busy = false;
        }
        // 一次性码已被消费，设置窗口关闭后仍需独立落盘。
        let code = result??;
        let mut next = e.s.clone();
        if next.settings.pairing_code != code {
            next.settings.pairing_code = code;
            next.remote_revision = 0;
            next.last_remote_command = 0;
            next.library.clear();
            next.transfer_error.clear();
            next.save(&e.dir)
                .context("配对保存失败，请重新生成配对码")?;
            e.s = next;
            e.remote.next = Instant::now();
        }
        Ok(e.status())
    })
    .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn release(window: WebviewWindow, install: bool) -> Response {
    let checked = busy(&window)?;
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<_> {
        if install {
            let info = checked.context("请重新检查更新")?;
            ensure!(
                cloud::is_newer_version(&info.version, env!("CARGO_PKG_VERSION")),
                "已是最新版本"
            );
            let path = cloud::download_release(cloud::SERVER, &info)?;
            Ok((info, Some(path)))
        } else {
            Ok((cloud::check_release(cloud::SERVER)?, None))
        }
    })
    .await;
    let app = window.app_handle();
    with_engine(app, |e| -> Result<Value> {
        e.guard(&window)?;
        e.panel.as_mut().unwrap().busy = false;
        let (info, path) = result??;
        if let Some(exe) = path {
            e.persist()?;
            std::process::Command::new(exe)
                .args(["/S", "/R"])
                .spawn()
                .context("无法启动安装程序")?;
            app.exit(0);
        }
        let value = json!({"newer":cloud::is_newer_version(&info.version,env!("CARGO_PKG_VERSION")),
            "version":info.version,"notes":info.notes,"sha":info.sha256,"size":info.size});
        e.panel.as_mut().unwrap().release = Some(info);
        Ok(value)
    })
    .map_err(|err| err.to_string())
}

/// 打开家长设置后后台静默检测新版本，不占用保存锁，发现新版即展示「立即更新」按钮。
#[tauri::command]
pub async fn check_update(window: WebviewWindow) -> Response {
    with_engine(window.app_handle(), |e| e.guard(&window)).map_err(|err| err.to_string())?;
    let result = tauri::async_runtime::spawn_blocking(|| cloud::check_release(cloud::SERVER)).await;
    with_engine(window.app_handle(), |e| -> Result<Value> {
        e.guard(&window)?;
        let info = result??;
        let value = json!({
            "newer": cloud::is_newer_version(&info.version, env!("CARGO_PKG_VERSION")),
            "version": info.version,
            "notes": info.notes,
            "sha": info.sha256,
            "size": info.size,
        });
        if let Some(d) = e.panel.as_mut() {
            d.release = Some(info);
        }
        Ok(value)
    })
    .map_err(|err| err.to_string())
}
