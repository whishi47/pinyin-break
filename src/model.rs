use anyhow::{ensure, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chrono::{FixedOffset, Timelike};
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::{fs, io::Write, path::Path};
use subtle::ConstantTimeEq;
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Line {
    pub text: String,
    pub pinyin: String,
    pub answer: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Lines {
    #[serde(rename = "PracticeLine", default)]
    pub rows: Vec<Line>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Videos {
    #[serde(rename = "string", default)]
    pub files: Vec<String>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Days {
    #[serde(rename = "DayTotal", default)]
    pub totals: Vec<Day>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Day {
    day: String,
    milliseconds: u64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct VideoTitle {
    pub file: String,
    pub name: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Settings {
    pub material_dir: String,
    pub selected_tasks: Vec<String>,
    pub video_titles: Vec<VideoTitle>,
    pub subject: String,
    pub game_path: String,
    pub extra_games: Vec<String>,
    pub title_keyword: String,
    pub limit_minutes: u64,
    pub practice_length: usize,
    pub face_grace_seconds: u32,
    pub enabled: bool,
    pub start_with_windows: bool,
    pub pin_salt: String,
    pub pin_hash: String,
    pub lesson_mode: String,
    pub question_bank: Lines,
    pub video_paths: Videos,
    pub pairing_code: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            material_dir: String::new(),
            selected_tasks: vec![],
            video_titles: vec![],
            subject: "Pinyin".into(),
            game_path: String::new(),
            extra_games: vec![],
            title_keyword: String::new(),
            limit_minutes: 30,
            practice_length: 24,
            face_grace_seconds: 2,
            enabled: true,
            start_with_windows: true,
            pin_salt: String::new(),
            pin_hash: String::new(),
            lesson_mode: "Typing".into(),
            question_bank: Lines::default(),
            video_paths: Videos::default(),
            pairing_code: String::new(),
        }
    }
}
impl Settings {
    /// 返回人脸检测防抖宽容时间（毫秒）：标准 2.2 秒，宽松 4 秒。
    pub fn face_grace_ms(&self) -> u64 {
        if self.face_grace_seconds >= 4 {
            4000
        } else {
            2200
        }
    }

    /// 返回所有已配置的游戏可执行文件路径（主目标 + 额外游戏/子游戏）。
    pub fn all_game_paths(&self) -> Vec<&str> {
        let mut out = Vec::new();
        if !self.game_path.trim().is_empty() {
            out.push(self.game_path.trim());
        }
        for path in &self.extra_games {
            let trimmed = path.trim();
            if !trimmed.is_empty() && !out.iter().any(|p| p.eq_ignore_ascii_case(trimmed)) {
                out.push(trimmed);
            }
        }
        out
    }

    /// 旧记录缺省时沿用原缓存位置，账号和学习记录始终留在本机数据目录。
    pub fn material_root(&self, data: &Path) -> std::path::PathBuf {
        if self.material_dir.is_empty() {
            data.to_owned()
        } else {
            self.material_dir.clone().into()
        }
    }

    /// 云端视频保留上传名称，本机视频使用原文件名显示。
    pub fn video_name(&self, file: &str) -> String {
        let name = self
            .video_titles
            .iter()
            .find(|title| title.file == file)
            .map(|title| title.name.as_str())
            .unwrap_or(file);
        Path::new(name)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
    fn derive(pin: &str, salt: &[u8]) -> [u8; 32] {
        let mut bytes = [0; 32];
        pbkdf2::pbkdf2_hmac::<Sha256>(pin.as_bytes(), salt, 150000, &mut bytes);
        bytes
    }
    pub fn set_pin(&mut self, pin: &str) -> Result<()> {
        ensure!(
            (6..=12).contains(&pin.len()) && pin.bytes().all(|x| x.is_ascii_digit()),
            "家长 PIN 需要 6–12 位数字"
        );
        let salt = rand::random::<[u8; 16]>();
        self.pin_salt = B64.encode(salt);
        self.pin_hash = B64.encode(Self::derive(pin, &salt));
        Ok(())
    }
    pub fn valid(&self, pin: &str) -> bool {
        let (Ok(salt), Ok(hash)) = (B64.decode(&self.pin_salt), B64.decode(&self.pin_hash)) else {
            return false;
        };
        hash.len() == 32 && bool::from(Self::derive(pin, &salt).as_slice().ct_eq(&hash))
    }
}
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct UploadAsset {
    pub id: String,
    pub file: String,
    pub name: String,
}
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SharedAsset {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub size: u64,
    pub file: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct ChoiceQuestion {
    pub prompt: String,
    #[serde(rename = "Option", default)]
    pub options: Vec<String>,
    pub correct: usize,
    pub lesson_id: String,
}
impl ChoiceQuestion {
    /// 每次出题或错题重排时随机打乱选项顺序，避免记住位置盲选。
    pub fn shuffled(&self) -> Self {
        let mut order: Vec<usize> = (0..self.options.len()).collect();
        order.shuffle(&mut rand::thread_rng());
        let mut options = Vec::with_capacity(self.options.len());
        let mut correct = 0;
        for (new_idx, old_idx) in order.into_iter().enumerate() {
            if old_idx == self.correct {
                correct = new_idx;
            }
            options.push(self.options[old_idx].clone());
        }
        Self {
            prompt: self.prompt.clone(),
            options,
            correct,
            lesson_id: self.lesson_id.clone(),
        }
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct ChoiceQueue {
    #[serde(rename = "ChoiceQuestion", default)]
    pub items: Vec<ChoiceQuestion>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct WorkBuddyLesson {
    pub id: String,
    pub title: String,
    pub article: String,
    pub questions: Vec<ChoiceQuestion>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceOutcome {
    Correct,
    WrongRequeued,
    WrongPenaltyAdded,
    Completed,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct ChapterProgress {
    pub file: String,
    pub position: u64,
    pub completed: bool,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Session {
    pub pending_uploads: Vec<UploadAsset>,
    pub transfer_error: String,
    pub library: Vec<SharedAsset>,
    pub settings: Settings,
    pub chapters: Vec<ChapterProgress>,
    pub active_subject: String,
    pub video_rate_percent: u32,
    pub video_volume_percent: u32,
    days: Days,
    pub round_milliseconds: u64,
    pub practice_required: bool,
    exercise_number: usize,
    pub completed_syllables: usize,
    pub active_lesson: String,
    pub active_lines: Lines,
    pub completed_articles: Vec<String>,
    pub active_article_id: String,
    pub reading_article: bool,
    pub choice_queue: ChoiceQueue,
    pub choice_reserve: ChoiceQueue,
    pub choice_target: usize,
    pub wrong_attempts: usize,
    pub penalty_added: usize,
    finished_rounds: usize,
    next_video_index: usize,
    pub active_video: String,
    pub video_position_milliseconds: u64,
    pub remote_revision: u64,
    pub last_remote_command: u64,
    pub timer_reset_seq: u64,
}
pub fn today() -> chrono::DateTime<FixedOffset> {
    chrono::Utc::now().with_timezone(&FixedOffset::east_opt(8 * 3600).unwrap())
}
impl Session {
    pub fn load(dir: &Path) -> Result<Self> {
        let mut present = false;
        for name in ["session.xml", "session.xml.bak"] {
            let path = dir.join(name);
            if !path.exists() {
                continue;
            }
            present = true;
            let xml = fs::read_to_string(&path)?;
            if let Ok(mut state) =
                quick_xml::de::from_str::<Session>(xml.trim_start_matches('\u{feff}'))
            {
                if state.practice_required {
                    if state.active_lesson == "Choice" && state.choice_queue.items.is_empty() {
                        state.start_choice_lesson();
                    } else if state.active_lesson != "Video"
                        && state.active_lesson != "Choice"
                        && state.current().is_none()
                    {
                        state.draw();
                    }
                }
                if name.ends_with(".bak") {
                    fs::copy(path, dir.join("session.xml"))?;
                }
                return Ok(state);
            }
        }
        ensure!(!present, "无法读取学习记录，请检查 session.xml 和备份。");
        Ok(Self::default())
    }
    pub fn save(&mut self, dir: &Path) -> Result<()> {
        self.checkpoint_video();
        fs::create_dir_all(dir)?;
        let cutoff = (today().date_naive() - chrono::Days::new(30)).to_string();
        self.days.totals.retain(|d| d.day >= cutoff);
        let file = dir.join("session.xml");
        let tmp = dir.join("session.xml.tmp");
        let mut out = fs::File::create(&tmp)?;
        out.write_all(quick_xml::se::to_string(self)?.as_bytes())?;
        out.sync_all()?;
        drop(out);
        if file.exists() {
            fs::copy(&file, dir.join("session.xml.bak"))?;
        }
        fs::rename(tmp, file)?;
        Ok(())
    }
    /// 将导入的题库转换为云端约定的 CSV，原始视频只记录路径等待后台补传。
    pub fn queue_imports(
        &mut self,
        dir: &Path,
        mut imports: Vec<UploadAsset>,
        bank_imported: bool,
    ) -> Result<()> {
        let next = &self.settings;
        if bank_imported {
            let folder = dir.join("Outbox");
            std::fs::create_dir_all(&folder)?;
            let file = folder.join(format!("bank-{}.csv", rand::random::<u64>()));
            let mut writer = csv::Writer::from_path(&file)?;
            let pinyin = next.subject == "Pinyin";
            writer.write_record(if pinyin {
                ["汉字", "拼音"]
            } else {
                ["题目", "答案"]
            })?;
            for line in &next.question_bank.rows {
                writer
                    .write_record([&line.text, if pinyin { &line.pinyin } else { &line.answer }])?;
            }
            writer.flush()?;
            imports.push(UploadAsset {
                id: String::new(),
                file: file.to_string_lossy().into_owned(),
                name: format!(
                    "{}题库.csv",
                    SUBJECTS
                        .iter()
                        .find(|(id, _)| *id == next.subject)
                        .ok_or_else(|| anyhow::anyhow!("学习科目无效"))?
                        .1
                ),
            });
        }
        for item in imports {
            if !self
                .pending_uploads
                .iter()
                .any(|p| p.file == item.file && p.name == item.name)
            {
                self.pending_uploads.push(item);
            }
        }
        Ok(())
    }
    pub fn total(&self) -> u64 {
        self.total_on(today().date_naive())
    }
    pub fn total_on(&self, date: chrono::NaiveDate) -> u64 {
        let date = date.to_string();
        self.days
            .totals
            .iter()
            .filter(|x| x.day.starts_with(&date))
            .map(|x| x.milliseconds)
            .sum()
    }
    pub fn record(&mut self, ms: u64) {
        self.record_at(ms, today());
    }
    /// 添加一个监测游戏路径（用于家长远程调控子游戏进程），返回是否产生变更。
    pub fn add_watched_game(&mut self, path: &str) -> bool {
        let clean = path.trim();
        let lower = clean.to_lowercase();
        if clean.is_empty()
            || clean.len() > 260
            || !lower.ends_with(".exe")
            || lower.ends_with("\\pinyinbreak.exe")
            || lower == "pinyinbreak.exe"
        {
            return false;
        }
        let mut changed = false;
        if self.settings.game_path.trim().is_empty() {
            self.settings.game_path = clean.to_string();
            changed = true;
        } else if !self.settings.game_path.eq_ignore_ascii_case(clean)
            && !self
                .settings
                .extra_games
                .iter()
                .any(|x| x.eq_ignore_ascii_case(clean))
            && self.settings.extra_games.len() < 20
        {
            self.settings.extra_games.push(clean.to_string());
            changed = true;
        }
        if !self.settings.enabled {
            self.settings.enabled = true;
            changed = true;
        }
        changed
    }
    /// 从监测列表移除一个游戏路径，若主目标被移除则自动将额外列表第一项补位为主目标。
    pub fn remove_watched_game(&mut self, path: &str) -> bool {
        let clean = path.trim();
        if clean.is_empty() {
            return false;
        }
        let mut changed = false;
        let before_extra = self.settings.extra_games.len();
        self.settings
            .extra_games
            .retain(|x| !x.eq_ignore_ascii_case(clean));
        if self.settings.extra_games.len() != before_extra {
            changed = true;
        }
        if self.settings.game_path.eq_ignore_ascii_case(clean) {
            self.settings.game_path = if self.settings.extra_games.is_empty() {
                String::new()
            } else {
                self.settings.extra_games.remove(0)
            };
            changed = true;
        }
        if self.settings.all_game_paths().is_empty() && self.settings.enabled {
            self.settings.enabled = false;
            changed = true;
        }
        changed
    }
    /// 仅清零本轮已用游戏计时，保留今日累计时长。
    pub fn reset_round(&mut self) {
        self.round_milliseconds = 0;
    }
    /// 清零今日累计游戏时长与本轮计时，并递增重置序号以便云端同步归零。
    pub fn reset_today(&mut self) {
        self.reset_today_on(today().date_naive());
    }
    pub fn reset_today_on(&mut self, date: chrono::NaiveDate) {
        self.round_milliseconds = 0;
        let prefix = date.to_string();
        self.days.totals.retain(|x| !x.day.starts_with(&prefix));
        self.timer_reset_seq = self.timer_reset_seq.saturating_add(1);
    }
    pub fn record_at(&mut self, ms: u64, now: chrono::DateTime<FixedOffset>) {
        self.round_milliseconds += ms;
        let current = ms.min(
            now.num_seconds_from_midnight() as u64 * 1000 + now.timestamp_subsec_millis() as u64,
        );
        for (date, amount) in [
            (now.date_naive(), current),
            (now.date_naive() - chrono::Days::new(1), ms - current),
        ] {
            if amount == 0 {
                continue;
            }
            let date = date.to_string();
            if let Some(day) = self
                .days
                .totals
                .iter_mut()
                .find(|x| x.day.starts_with(&date))
            {
                day.milliseconds += amount
            } else {
                self.days.totals.push(Day {
                    day: format!("{date}T00:00:00+08:00"),
                    milliseconds: amount,
                })
            }
        }
    }
    pub fn due(&self) -> bool {
        self.settings.enabled
            && !self.settings.pin_hash.is_empty()
            && self.round_milliseconds >= self.settings.limit_minutes * 60000
    }
    fn draw(&mut self) {
        let subject = if self.active_subject.is_empty() {
            &self.settings.subject
        } else {
            &self.active_subject
        };
        let mut bank = if *subject == self.settings.subject {
            self.settings.question_bank.rows.clone()
        } else {
            vec![]
        };
        if bank.is_empty() {
            bank = builtin(subject).rows;
        }
        let mut count = 0;
        self.active_lines.rows.clear();
        while count < self.settings.practice_length {
            bank.shuffle(&mut rand::thread_rng());
            if bank.len() > 1
                && self
                    .active_lines
                    .rows
                    .last()
                    .is_some_and(|l| l.text == bank[0].text)
            {
                bank.swap(0, 1)
            }
            for line in &bank {
                count += if line.answer.is_empty() {
                    line.text.chars().count()
                } else {
                    1
                };
                self.active_lines.rows.push(line.clone());
                if count >= self.settings.practice_length {
                    break;
                }
            }
        }
    }
    pub fn start(&mut self) {
        if self.practice_required || self.settings.pin_hash.is_empty() {
            return;
        }
        self.practice_required = true;
        let videos = &self.settings.video_paths.files;
        let mode = &self.settings.lesson_mode;
        let chosen = if mode == "Alternating" && !self.settings.selected_tasks.is_empty() {
            self.settings.selected_tasks[self.finished_rounds % self.settings.selected_tasks.len()]
                .as_str()
        } else if mode == "Video" || mode == "Alternating" && self.finished_rounds % 2 == 1 {
            "Video"
        } else {
            self.settings.subject.as_str()
        };
        self.active_subject = chosen.into();
        if chosen == "Video" && !videos.is_empty() {
            let index = videos
                .iter()
                .position(|file| !self.chapters.iter().any(|p| p.file == *file && p.completed))
                .unwrap_or(self.next_video_index % videos.len());
            self.active_video = videos[index].clone();
            // 全部章节看完后开始新一轮复习，复习期间同样保存续播位置。
            if self
                .chapters
                .iter()
                .filter(|p| videos.contains(&p.file))
                .filter(|p| p.completed)
                .count()
                == videos.len()
            {
                self.chapters.retain(|p| !videos.contains(&p.file));
            }
            self.video_position_milliseconds = self
                .chapters
                .iter()
                .find(|p| p.file == self.active_video && !p.completed)
                .map(|p| p.position)
                .unwrap_or(0);
            self.active_lesson = "Video".into();
        } else if chosen == "WorkBuddy" {
            self.active_lesson = "Choice".into();
            self.start_choice_lesson();
        } else {
            self.active_lesson = "Typing".into();
            self.draw()
        }
    }
    fn start_choice_lesson(&mut self) {
        let lessons = workbuddy_lessons();
        if lessons.is_empty() {
            return;
        }
        let lesson = match lessons
            .iter()
            .find(|l| !self.completed_articles.contains(&l.id))
        {
            Some(l) => l.clone(),
            None => {
                self.completed_articles.clear();
                lessons[0].clone()
            }
        };
        self.active_article_id = lesson.id.clone();
        self.reading_article = true;
        self.completed_syllables = 0;
        self.wrong_attempts = 0;
        self.penalty_added = 0;
        let core_count = lesson.questions.len().min(6);
        self.choice_queue.items = lesson.questions[..core_count]
            .iter()
            .map(ChoiceQuestion::shuffled)
            .collect();
        self.choice_reserve.items = lesson.questions[core_count..]
            .iter()
            .map(ChoiceQuestion::shuffled)
            .collect();
        self.choice_target = self.choice_queue.items.len();
    }
    pub fn current_choice(&self) -> Option<&ChoiceQuestion> {
        self.choice_queue.items.first()
    }
    pub fn current_article(&self) -> Option<(usize, usize, WorkBuddyLesson)> {
        let lessons = workbuddy_lessons();
        let total = lessons.len();
        if total == 0 {
            return None;
        }
        let pos = lessons
            .iter()
            .position(|l| l.id == self.active_article_id)
            .unwrap_or(0);
        Some((pos + 1, total, lessons[pos].clone()))
    }
    fn next_penalty_question(&mut self) -> ChoiceQuestion {
        if !self.choice_reserve.items.is_empty() {
            return self.choice_reserve.items.remove(0).shuffled();
        }
        let mut pool: Vec<ChoiceQuestion> = workbuddy_lessons()
            .into_iter()
            .flat_map(|l| l.questions)
            .collect();
        pool.shuffle(&mut rand::thread_rng());
        // 优先补充当前队列中尚未出现的题目，避免立刻重复。
        let mut fresh: Vec<ChoiceQuestion> = pool
            .iter()
            .filter(|q| !self.choice_queue.items.iter().any(|c| c.prompt == q.prompt))
            .cloned()
            .collect();
        if fresh.is_empty() {
            fresh = pool;
        }
        self.choice_reserve.items = fresh.into_iter().map(|q| q.shuffled()).collect();
        self.choice_reserve.items.remove(0).shuffled()
    }
    pub fn submit_choice(&mut self, index: usize) -> Option<ChoiceOutcome> {
        if self.active_lesson != "Choice"
            || self.reading_article
            || self.choice_queue.items.is_empty()
        {
            return None;
        }
        let q = self.choice_queue.items.remove(0);
        if index == q.correct {
            self.completed_syllables += 1;
            if self.completed_syllables >= self.choice_target || self.choice_queue.items.is_empty()
            {
                if !self.active_article_id.is_empty()
                    && !self.completed_articles.contains(&self.active_article_id)
                {
                    self.completed_articles.push(self.active_article_id.clone());
                }
                self.finish();
                return Some(ChoiceOutcome::Completed);
            }
            return Some(ChoiceOutcome::Correct);
        }
        // 答错不计进度：打乱选项后放回队列末尾，立即切到下一题；每错 3 次追加 1 道新题。
        self.wrong_attempts += 1;
        self.choice_queue.items.push(q.shuffled());
        if self.wrong_attempts % 3 == 0 {
            self.penalty_added += 1;
            self.choice_target += 1;
            let extra = self.next_penalty_question();
            if self.choice_queue.items.len() == 1 {
                self.choice_queue.items.insert(0, extra);
            } else {
                self.choice_queue.items.push(extra);
            }
            return Some(ChoiceOutcome::WrongPenaltyAdded);
        }
        Some(ChoiceOutcome::WrongRequeued)
    }
    pub fn finish(&mut self) {
        self.checkpoint_video();
        self.finished_rounds += 1;
        self.active_lesson = "None".into();
        self.active_video.clear();
        self.active_lines.rows.clear();
        self.active_article_id.clear();
        self.reading_article = false;
        self.choice_queue.items.clear();
        self.choice_reserve.items.clear();
        self.choice_target = 0;
        self.wrong_attempts = 0;
        self.penalty_added = 0;
        self.completed_syllables = 0;
        self.practice_required = false;
        self.video_position_milliseconds = 0;
        self.round_milliseconds = 0;
    }
    pub fn checkpoint_video(&mut self) {
        if self.active_lesson != "Video" || self.active_video.is_empty() {
            return;
        }
        if let Some(p) = self
            .chapters
            .iter_mut()
            .find(|p| p.file == self.active_video)
        {
            if !p.completed {
                p.position = self.video_position_milliseconds
            }
        } else {
            self.chapters.push(ChapterProgress {
                file: self.active_video.clone(),
                position: self.video_position_milliseconds,
                completed: false,
            });
        }
    }
    pub fn video_ended(&mut self) {
        self.checkpoint_video();
        if let Some(p) = self
            .chapters
            .iter_mut()
            .find(|p| p.file == self.active_video)
        {
            p.completed = true;
        }
        self.next_video_index = self
            .settings
            .video_paths
            .files
            .iter()
            .position(|f| *f == self.active_video)
            .unwrap_or(0)
            + 1;
        self.finish();
    }
    pub fn current(&self) -> Option<(&Line, usize)> {
        let mut n = self.completed_syllables;
        for line in &self.active_lines.rows {
            let len = if line.answer.is_empty() {
                line.text.chars().count()
            } else {
                1
            };
            if n < len {
                return Some((line, n));
            }
            n -= len;
        }
        None
    }
    pub fn answer(&self) -> String {
        self.current()
            .map(|(l, i)| {
                if l.answer.is_empty() {
                    normalize(l.pinyin.split_whitespace().nth(i).unwrap_or(""))
                } else {
                    answer_key(&l.answer)
                }
            })
            .unwrap_or_default()
    }
    pub fn submit(&mut self, typed: &str) -> bool {
        if typed.is_empty() || answer_key(typed) != self.answer() {
            return false;
        }
        self.completed_syllables += 1;
        if self.completed_syllables >= self.settings.practice_length {
            self.finish()
        }
        true
    }
}
pub fn normalize(s: &str) -> String {
    let mut out = String::new();
    for c in s.nfd() {
        if c.is_ascii_lowercase() {
            out.push(c)
        }
        if c == '\u{308}' && out.ends_with('u') {
            out.pop();
            out.push('v')
        }
    }
    out
}
pub fn parse(data: &[u8], sep: u8) -> Result<Lines> {
    ensure!(data.len() <= 2 * 1024 * 1024, "题库超过 2 MB");
    let mut rows = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (i, row) in csv::ReaderBuilder::new()
        .has_headers(false)
        .delimiter(sep)
        .from_reader(data)
        .records()
        .enumerate()
    {
        let r = row?;
        ensure!(r.len() == 2, "第 {} 行需要两列", i + 1);
        if i == 0 && &r[0] == "汉字" && &r[1] == "拼音" {
            continue;
        }
        if i == 0 && &r[0] == "题目" && &r[1] == "答案" {
            return parse_questions(data, sep);
        }
        let text = r[0].trim().to_owned();
        let pinyin = r[1].trim().to_lowercase();
        let count = text.chars().count();
        ensure!(
            (1..=6).contains(&count)
                && text.chars().all(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
                && pinyin.split_whitespace().count() == count
                && pinyin
                    .split_whitespace()
                    .all(|s| (1..=6).contains(&normalize(s).len())
                        && s.nfd().all(|x| x.is_ascii_lowercase()
                            || "\u{300}\u{301}\u{304}\u{308}\u{30c}".contains(x))),
            "第 {} 行请按汉字逐字填写拼音",
            i + 1
        );
        if seen.insert((text.clone(), pinyin.clone())) {
            rows.push(Line {
                text,
                pinyin,
                answer: String::new(),
            })
        }
        ensure!(rows.len() <= 5000, "最多导入 5000 行");
    }
    ensure!(!rows.is_empty(), "题库为空");
    Ok(Lines { rows })
}

/// 通用问答忽略大小写、全角形式和多余空格，保留标点和数学符号的差异。
pub fn answer_key(value: &str) -> String {
    value
        .nfkc()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
/// 题目与答案各占一列，答案允许空格，用于词组和简短自由作答。
pub fn parse_questions(data: &[u8], sep: u8) -> Result<Lines> {
    ensure!(data.len() <= 2 * 1024 * 1024, "题库超过 2 MB");
    let mut rows = Vec::new();
    for (i, row) in csv::ReaderBuilder::new()
        .has_headers(false)
        .delimiter(sep)
        .from_reader(data)
        .records()
        .enumerate()
    {
        let row = row?;
        ensure!(row.len() == 2, "第 {} 行需要题目、答案两列", i + 1);
        if i == 0 {
            ensure!(
                &row[0] == "题目" && &row[1] == "答案",
                "通用题库表头必须为题目、答案"
            );
            continue;
        }
        let text = row[0].trim().to_string();
        let answer = row[1].trim().to_string();
        ensure!(
            !text.is_empty()
                && text.chars().count() <= 100
                && !answer.is_empty()
                && answer.chars().count() <= 60,
            "第 {} 行题目最多 100 字，答案最多 60 字，均不可为空",
            i + 1
        );
        ensure!(
            !text.chars().any(char::is_control) && !answer.chars().any(char::is_control),
            "第 {} 行不支持控制字符",
            i + 1
        );
        rows.push(Line {
            text,
            answer,
            pinyin: String::new(),
        });
        ensure!(rows.len() <= 5000, "最多导入 5000 行");
    }
    ensure!(!rows.is_empty(), "题库为空");
    Ok(Lines { rows })
}
pub const SUBJECTS: [(&str, &str); 5] = [
    ("Pinyin", "中文拼音"),
    ("Math", "数学"),
    ("English", "英语"),
    ("General", "通用问答"),
    ("WorkBuddy", "AI 启蒙"),
];
/// 内置 WorkBuddy 0→1 AI 启蒙阅读与选择题课程。
pub fn workbuddy_lessons() -> Vec<WorkBuddyLesson> {
    let mut lessons: Vec<WorkBuddyLesson> =
        serde_json::from_str(include_str!("workbuddy.json")).expect("内置 AI 启蒙课程格式有效");
    for lesson in &mut lessons {
        for q in &mut lesson.questions {
            q.lesson_id = lesson.id.clone();
        }
    }
    lessons
}
/// 本地示例仅用于体验，正式练习可由家长导入同格式题库。
pub fn builtin(subject: &str) -> Lines {
    let data = match subject {
        "Math" => include_bytes!("math.csv").as_slice(),
        "English" => include_bytes!("english.csv").as_slice(),
        "General" => include_bytes!("general.csv").as_slice(),
        _ => include_bytes!("builtin.csv").as_slice(),
    };
    parse(data, b',').expect("内置题库格式有效")
}

#[test]
fn material_location_survives_restart_without_relocating_session() {
    let data = std::env::temp_dir().join(format!("pb-{}", rand::random::<u64>()));
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("session.xml"), "<Session><Settings><GamePath>old.exe</GamePath></Settings></Session>").unwrap();
    let mut s = Session::load(&data).unwrap();
    assert_eq!(s.settings.material_root(&data), data);
    let cache = data.join("素材 & 视频");
    s.settings.material_dir = cache.to_string_lossy().into_owned();
    s.save(&data).unwrap();
    let loaded = Session::load(&data).unwrap();
    assert_eq!(loaded.settings.material_root(&data), cache);
    assert_eq!(loaded.settings.game_path, "old.exe");
    fs::remove_dir_all(data).unwrap();
}

#[test]
fn face_grace_defaults_to_standard_and_supports_relaxed() {
    let mut cfg = Settings::default();
    assert_eq!(cfg.face_grace_ms(), 2200);
    cfg.face_grace_seconds = 0;
    assert_eq!(cfg.face_grace_ms(), 2200);
    cfg.face_grace_seconds = 4;
    assert_eq!(cfg.face_grace_ms(), 4000);
}
