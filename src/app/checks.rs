use super::*;
use std::{
    fs,
    sync::{atomic::AtomicBool, Arc},
};

#[link(name = "user32")]
extern "system" {
    fn CreateDesktopW(
        name: *const u16,
        device: *const u16,
        mode: *const u8,
        flags: u32,
        access: u32,
        attrs: *const u8,
    ) -> HANDLE;
    fn SetThreadDesktop(h: HANDLE) -> i32;
}
unsafe fn pump(app: &mut App, ms: u64) {
    let start = Instant::now();
    loop {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        while let Some(event) = QUEUE.with(|q| q.borrow_mut().pop_front()) {
            app.handle(event)
        }
        if start.elapsed().as_millis() >= ms as u128 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
unsafe fn key(app: &mut App, k: u16) {
    let h = app.lesson.as_ref().unwrap().covers[0];
    SendMessageW(h, WM_KEYDOWN, k as usize, 0);
    pump(app, 0)
}
unsafe fn locked(app: &mut App) {
    let h = app.lesson.as_ref().unwrap().covers[0];
    SendMessageW(h, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
    SendMessageW(h, WM_SYSCOMMAND, SC_CLOSE as usize, 0);
    SendMessageW(h, WM_SYSKEYDOWN, VK_F4 as usize, 1 << 29);
    SendMessageW(h, WM_CLOSE, 0, 0);
    pump(app, 60);
    assert!(IsWindowVisible(h) != 0 && IsIconic(h) == 0 && app.s.practice_required);
    assert!(GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0);
    let mut bounds = RECT::default();
    GetWindowRect(h, &mut bounds);
    assert_eq!(
        (bounds.right - bounds.left, bounds.bottom - bounds.top),
        (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
    );
}
#[test]
fn isolated_desktop() -> Result<()> {
    unsafe {
        let name = wide(&format!("PinyinTest{}", rand::random::<u64>()));
        let desktop = CreateDesktopW(name.as_ptr(), null(), null(), 0, 0x1ff, null());
        assert!(!desktop.is_null() && SetThreadDesktop(desktop) != 0);
        let icon = init()?;
        let dir = std::env::current_dir()?
            .join("target")
            .join(format!("test-{}", rand::random::<u64>()));
        let mut app = App::new(dir.clone(), icon)?;
        fs::create_dir_all(&dir)?;
        let shortcut = dir.join("JJ斗地主.lnk");
        {
            use windows::{
                core::{Interface, PCWSTR},
                Win32::{System::Com::*, UI::Shell::IShellLinkW},
            };
            let link: IShellLinkW = CoCreateInstance(
                &windows::Win32::UI::Shell::ShellLink,
                None,
                CLSCTX_INPROC_SERVER,
            )?;
            link.SetPath(PCWSTR(
                wide(&std::env::current_exe()?.to_string_lossy()).as_ptr(),
            ))?;
            let file: IPersistFile = link.cast()?;
            file.Save(PCWSTR(wide(&shortcut.to_string_lossy()).as_ptr()), true)?;
        }
        app.panel(false);
        pump(&mut app, 200);
        for (tab, file) in [(TIME, "timer"), (LESSON, "lesson"), (DEVICE, "device")] {
            let p = app.panel.as_ref().unwrap();
            SendMessageW(p.item(tab), BM_CLICK, 0, 0);
            pump(&mut app, 110);
            let p = app.panel.as_ref().unwrap();
            assert_eq!(p.page, tab);
            if tab == LESSON {
                for (i, (subject, _)) in model::SUBJECTS.iter().enumerate() {
                    let p = app.panel.as_ref().unwrap();
                    SendMessageW(p.item(SUBJECT_FIRST + i), BM_CLICK, 0, 0);
                    pump(&mut app, 30);
                    assert_eq!(&app.panel.as_ref().unwrap().draft.subject, subject);
                }
                SendMessageW(
                    app.panel.as_ref().unwrap().item(SUBJECT_FIRST),
                    BM_CLICK,
                    0,
                    0,
                );
                pump(&mut app, 30);
                for (button, mode) in [
                    (WATCH, "Video"),
                    (MIXED_TASK, "Alternating"),
                    (TYPE_ONLY, "Typing"),
                ] {
                    SendMessageW(app.panel.as_ref().unwrap().item(button), BM_CLICK, 0, 0);
                    pump(&mut app, 30);
                    assert_eq!(app.panel.as_ref().unwrap().draft.lesson_mode, mode);
                }
            }
            let p = app.panel.as_ref().unwrap();
            std::env::set_var("PB_CAPTURE", file);
            p.paint();
        }
        let panel = app.panel.as_ref().unwrap();
        panel.set(PAIR, "1 234");
        SendMessageW(panel.item(CONNECT), BM_CLICK, 0, 0);
        pump(&mut app, 550);
        let panel = app.panel.as_ref().unwrap();
        assert!(panel.get(ERROR).contains("8 位"), "{}", panel.get(ERROR));
        panel.set(PAIR, "");
        panel.set(ERROR, "");
        println!("PASS native settings navigation and pairing validation");
        panel.set(GAME, &format!("\"{}\"", shortcut.display()));
        panel.set(PIN, "963841");
        panel.set(CHECK, "963841");
        panel.set(COUNT, "6");
        // 原生表单允许仅选择数学和英语交替，不强制配置视频。
        SendMessageW(panel.item(TASK_FIRST + 1), BM_SETCHECK, 1, 0);
        SendMessageW(panel.item(TASK_FIRST + 2), BM_SETCHECK, 1, 0);
        SendMessageW(panel.item(TASK_FIRST), BM_SETCHECK, 0, 0);
        SendMessageW(panel.item(TASK_LAST), BM_SETCHECK, 0, 0);
        app.panel.as_mut().unwrap().action(MIXED_TASK)?;
        std::env::set_var("PB_CAPTURE", "alternating");
        app.panel.as_ref().unwrap().paint();
        let alternating = app.panel.as_ref().unwrap().read()?;
        assert_eq!(alternating.selected_tasks, ["Math", "English"]);
        {
            let p = app.panel.as_mut().unwrap();
            p.draft.video_paths.files = vec!["chapter-a.mp4".into(), "chapter-b.mp4".into()];
            p.action(CHAPTERS)?;
            p.action(CHAPTER_DOWN)?;
            assert_eq!(
                p.draft.video_paths.files,
                ["chapter-b.mp4", "chapter-a.mp4"]
            );
            p.action(CHAPTER_UP)?;
            assert_eq!(
                p.draft.video_paths.files,
                ["chapter-a.mp4", "chapter-b.mp4"]
            );
            std::env::set_var("PB_CAPTURE", "chapters");
            p.paint();
            p.action(CHAPTER_REMOVE)?;
            assert_eq!(p.draft.video_paths.files, ["chapter-b.mp4"]);
            p.action(CLEAR)?;
            p.action(TYPE_ONLY)?;
        }
        std::env::remove_var("PB_CAPTURE");
        app.s.settings = app.panel.as_ref().unwrap().read()?;
        app.panel.take();
        fs::remove_file(shortcut)?;
        println!("PASS public desktop shortcut with quotes");
        assert!(app.s.settings.valid("963841"));
        app.s.settings.limit_minutes = 1;
        let game = window(0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, 10, 10, 500, 340);
        SetForegroundWindow(game);
        pump(&mut app, 100);
        assert!(matches_game(game, &app.s.settings));
        app.s.round_milliseconds = 59950;
        app.playing = true;
        app.last = Instant::now() - Duration::from_millis(150);
        app.tick();
        locked(&mut app);
        assert!(app.s.total() >= 150);
        key(&mut app, 0x58);
        key(&mut app, VK_SPACE);
        assert_eq!(app.s.completed_syllables, 0);
        for n in 0..6 {
            let a = app.s.answer();
            for b in a.to_ascii_uppercase().bytes() {
                key(&mut app, b as u16)
            }
            key(&mut app, VK_RETURN);
            if n == 1 {
                std::env::set_var("PB_CAPTURE", "practice");
                app.lesson.as_ref().unwrap().paint(&app.s);
                std::env::remove_var("PB_CAPTURE");
                let restored = Session::load(&dir)?;
                assert!(
                    restored.settings.valid("963841")
                        && restored.completed_syllables == 2
                        && restored.answer() == app.s.answer()
                );
            }
            if n < 5 {
                assert!(app.lesson.is_some())
            }
        }
        assert!(app.lesson.is_none() && !app.s.practice_required);
        println!("PASS full screen, close, minimize, wrong answer, restore, six correct answers");
        app.s.start();
        app.transition();
        app.lesson.as_mut().unwrap().toggle();
        for b in b"111111" {
            key(&mut app, *b as u16)
        }
        key(&mut app, VK_RETURN);
        locked(&mut app);
        for b in b"963841" {
            key(&mut app, *b as u16)
        }
        key(&mut app, VK_RETURN);
        assert!(app.lesson.is_none());
        println!("PASS wrong and valid parent PIN");
        for (subject, prompt, answer, file) in [
            ("Math", "12 + 3 = ?", "15", "math"),
            ("English", "把谢谢你翻译成英文", "thank you", "english"),
            ("General", "中国的首都在哪里？", "北京", "general"),
        ] {
            app.s.settings.subject = subject.into();
            app.s.settings.question_bank =
                model::parse_questions(format!("题目,答案\n{prompt},{answer}\n").as_bytes(), b',')?;
            app.s.start();
            app.transition();
            locked(&mut app);
            for n in 0..6 {
                let h = app.lesson.as_ref().unwrap().covers[0];
                if n == 0 {
                    std::env::set_var("PB_CAPTURE", file);
                    app.lesson.as_ref().unwrap().paint(&app.s);
                    SendMessageW(h, WM_CHAR, 'x' as usize, 0);
                    key(&mut app, VK_RETURN);
                    assert_eq!(app.s.completed_syllables, 0);
                    assert!(app.lesson.as_ref().unwrap().wrong);
                }
                for c in answer.chars() {
                    SendMessageW(h, WM_CHAR, c as usize, 0);
                }
                pump(&mut app, 10);
                assert_eq!(app.lesson.as_ref().unwrap().typed, answer);
                if n == 2 {
                    app.persist();
                    let state = Session::load(&dir)?;
                    assert_eq!(state.answer(), model::answer_key(answer));
                    assert_eq!(state.settings.subject, subject);
                }
                key(&mut app, VK_RETURN);
                if n < 5 {
                    assert!(app.lesson.is_some());
                }
            }
            assert!(!app.s.practice_required && app.lesson.is_none());
            println!("PASS {subject} native unicode input, spaces, incorrect answer, restore, six questions and auto close");
        }
        app.s.settings.subject = "WorkBuddy".into();
        app.s.settings.question_bank.rows.clear();
        app.s.start();
        app.transition();
        locked(&mut app);
        assert_eq!(app.s.active_lesson, "Choice");
        assert!(app.s.reading_article);
        std::env::set_var("PB_CAPTURE", "workbuddy_article");
        app.lesson.as_ref().unwrap().paint(&app.s);
        std::env::remove_var("PB_CAPTURE");
        key(&mut app, VK_RETURN);
        assert!(!app.s.reading_article);
        std::env::set_var("PB_CAPTURE", "workbuddy_choice");
        app.lesson.as_ref().unwrap().paint(&app.s);
        std::env::remove_var("PB_CAPTURE");
        let first_prompt = app.s.current_choice().unwrap().prompt.clone();
        let wrong_idx = (app.s.current_choice().unwrap().correct + 1) % 4;
        key(&mut app, 0x41 + wrong_idx as u16);
        assert_eq!(app.s.completed_syllables, 0);
        assert_eq!(app.s.wrong_attempts, 1);
        assert_ne!(app.s.current_choice().unwrap().prompt, first_prompt);
        key(&mut app, 0x52);
        assert!(app.s.reading_article);
        key(&mut app, VK_SPACE);
        assert!(!app.s.reading_article);
        while app.s.practice_required {
            let correct_idx = app.s.current_choice().unwrap().correct;
            key(&mut app, 0x41 + correct_idx as u16);
        }
        assert!(app.lesson.is_none());
        assert!(app.s.completed_articles.iter().any(|id| id == "wb-01"));
        println!("PASS WorkBuddy native article reading, choice quiz, wrong jump/requeue, review toggle and completion");
        app.s.settings.subject = "Pinyin".into();
        app.s.settings.question_bank.rows.clear();
        let file = std::env::current_dir()?
            .join("fixture-lesson.mp4")
            .to_string_lossy()
            .into_owned();
        app.s.settings.video_paths.files.push(file.clone());
        app.s.settings.lesson_mode = "Video".into();
        app.s.start();
        app.transition();
        locked(&mut app);
        let (tx, rx) = mpsc::channel();
        let l = app.lesson.as_mut().unwrap();
        let v = media::Video::open(
            windows::Win32::Foundation::HWND(l.screen),
            &file,
            0,
            rx,
            Arc::new(AtomicBool::new(false)),
        )?;
        l.video = Some(v);
        for _ in 0..30 {
            pump(&mut app, 100);
            if app
                .lesson
                .as_ref()
                .unwrap()
                .video
                .as_ref()
                .unwrap()
                .duration
                != 0
            {
                break;
            }
        }
        assert_eq!(
            app.lesson
                .as_ref()
                .unwrap()
                .video
                .as_ref()
                .unwrap()
                .duration,
            4000
        );
        assert!(app
            .lesson
            .as_mut()
            .unwrap()
            .video
            .as_mut()
            .unwrap()
            .set_rate(200)
            .is_err());
        for rate in [100, 125, 150] {
            app.s.video_rate_percent = rate;
            app.lesson
                .as_mut()
                .unwrap()
                .video
                .as_mut()
                .unwrap()
                .set_rate(rate)?;
            pump(&mut app, 250);
            let actual = app
                .lesson
                .as_ref()
                .unwrap()
                .video
                .as_ref()
                .unwrap()
                .player
                .GetRate()?;
            assert!(
                (actual - rate as f32 / 100.0).abs() < 0.01,
                "requested {rate}, actual {actual}"
            );
        }
        app.s.video_rate_percent = 150;
        std::env::set_var("PB_CAPTURE", "video");
        app.lesson.as_ref().unwrap().paint(&app.s);
        std::env::remove_var("PB_CAPTURE");
        for _ in 0..5 {
            tx.send((Instant::now(), Some(true)))?;
            pump(&mut app, 215)
        }
        tx.send((Instant::now(), Some(false)))?;
        pump(&mut app, 425);
        let paused = app.s.video_position_milliseconds;
        assert!(paused > 0 && paused < 3900, "position {paused}");
        pump(&mut app, 3200);
        assert_eq!(paused, app.s.video_position_milliseconds);
        let lesson = app.lesson.as_ref().unwrap();
        let point = lesson.canvas().rect(900, 696, 1, 1);
        SendMessageW(
            lesson.covers[0],
            WM_LBUTTONDOWN,
            0,
            ((point.top << 16) | point.left) as isize,
        );
        pump(&mut app, 30);
        key(&mut app, VK_RIGHT);
        key(&mut app, VK_END);
        assert_eq!(paused, app.s.video_position_milliseconds);
        locked(&mut app);
        // 播放器销毁后从真实保存记录重建，确认断点只由续播入口恢复。
        app.persist();
        let restored = Session::load(&dir)?;
        assert_eq!(restored.chapters[0].position, paused);
        assert!(!restored.chapters[0].completed);
        let (tx, rx) = mpsc::channel();
        let l = app.lesson.as_mut().unwrap();
        l.video.take();
        l.video = Some(media::Video::open(
            windows::Win32::Foundation::HWND(l.screen),
            &file,
            restored.video_position_milliseconds,
            rx,
            Arc::new(AtomicBool::new(false)),
        )?);
        pump(&mut app, 500);
        assert_eq!(app.s.video_position_milliseconds, paused);
        for _ in 0..32 {
            tx.send((Instant::now(), Some(true)))?;
            pump(&mut app, 205);
            if app.lesson.is_none() {
                break;
            }
        }
        assert!(app.lesson.is_none() && !app.s.practice_required);
        assert!(app.s.chapters[0].completed);
        println!("PASS native chapter ordering, task selection, actual 1/1.25/1.5 rates, rejecting 2x, pause at {paused} ms, persisted resume and natural end");
        DestroyWindow(game);
        drop(app);
        for file in ["session.xml", "session.xml.bak"] {
            fs::remove_file(dir.join(file))?
        }
        fs::remove_dir(dir)?;
        Ok(())
    }
}
#[test]
#[ignore]
fn cloud_roundtrip() -> Result<()> {
    let mut server = String::new();
    let mut digits = String::new();
    std::io::stdin().read_line(&mut server)?;
    std::io::stdin().read_line(&mut digits)?;
    let grouped = format!("{} {}", &digits[..4], digits[4..].trim());
    let dir = PathBuf::from(std::env::var("PB_FIXTURE_DIR")?);
    let code = unsafe {
        let name = wide(&format!("PairTest{}", rand::random::<u64>()));
        let desktop = CreateDesktopW(name.as_ptr(), null(), null(), 0, 0x1ff, null());
        ensure!(
            !desktop.is_null() && SetThreadDesktop(desktop) != 0,
            "无法创建测试桌面"
        );
        let mut app = App::new(dir.clone(), init()?)?;
        app.server = server.trim().into();
        app.panel(false);
        let panel = app.panel.as_ref().unwrap();
        panel.set(GAME, "missing.exe");
        panel.set(PAIR, &grouped);
        SendMessageW(panel.item(CONNECT), BM_CLICK, 0, 0);
        for _ in 0..70 {
            pump(&mut app, 100);
            if app.panel.as_ref().unwrap().pending.is_none() {
                break;
            }
        }
        ensure!(
            !app.s.settings.pairing_code.is_empty(),
            "配对失败 {}",
            app.panel.as_ref().unwrap().get(ERROR)
        );
        let saved = Session::load(&dir)?;
        ensure!(
            saved.settings.pairing_code == app.s.settings.pairing_code,
            "配对未保存"
        );
        for _ in 0..50 {
            if app.remote.is_none() {
                break;
            }
            pump(&mut app, 100);
        }
        ensure!(!app.failed && app.remote.is_none(), "配对后未完成同步");
        println!("PASS grouped code via native connect button, invalid game path, no PIN, persistence and initial HTTPS sync");
        saved.settings.pairing_code
    };
    ensure!(
        cloud::connect(&server, &grouped)
            .err()
            .unwrap()
            .to_string()
            .contains("失效"),
        "重复配对提示错误"
    );
    let mut s = Session::default();
    s.settings.game_path = "FixtureGame.exe".into();
    s.record(73000);
    let update = cloud::sync(&code, &cloud::status(&s, false), &dir, 0, false)?;
    let p = update.policy.unwrap();
    let cmd = update.command.unwrap();
    assert_eq!(
        (
            p.minutes,
            p.practice_length,
            p.questions.rows.len(),
            p.videos.len()
        ),
        (17, 15, 5, 1)
    );
    assert_eq!(cmd.action, "start");
    assert_eq!(fs::read(&p.videos[0])?, fs::read("fixture-lesson.mp4")?);
    s.last_remote_command = cmd.id;
    s.remote_revision = p.revision;
    assert!(
        cloud::sync(&code, &cloud::status(&s, false), &dir, p.revision, false)?
            .command
            .is_none()
    );
    let mut bad = code.clone();
    let offset = code.find('|').unwrap() + 1;
    bad.replace_range(
        offset..offset + 1,
        if code.as_bytes()[offset] == b'0' {
            "1"
        } else {
            "0"
        },
    );
    assert!(cloud::sync(&bad, &cloud::status(&s, false), &dir, p.revision, false).is_err());
    Ok(())
}
#[test]
fn old_session() -> Result<()> {
    let old = r#"<?xml version="1.0" encoding="utf-8"?>
<Session xmlns:xsd="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><Settings><TitleKeyword /><Enabled>true</Enabled><VideoPaths><string>a.mp4</string></VideoPaths><QuestionBank /></Settings><Days /><PracticeRequired>true</PracticeRequired><ActiveLesson>Typing</ActiveLesson><ActiveLines><PracticeLine><Text>绿色</Text><Pinyin>lǜ sè</Pinyin></PracticeLine></ActiveLines></Session>"#;
    let s: Session = quick_xml::de::from_str(old)?;
    assert_eq!(s.answer(), "lv");
    assert_eq!(s.settings.video_paths.files, ["a.mp4"]);
    Ok(())
}

#[test]
#[ignore = "仅在主动检查公网配对时从标准输入接收临时码"]
fn live_pair() -> Result<()> {
    let mut digits = String::new();
    let mut expected = String::new();
    std::io::stdin().read_line(&mut digits)?;
    std::io::stdin().read_line(&mut expected)?;
    let paired = cloud::connect(cloud::SERVER, &digits)?;
    ensure!(
        paired == expected.trim(),
        "服务器返回的设备凭据与后台不匹配"
    );
    Ok(())
}

#[test]
fn question_banks() -> Result<()> {
    let pinyin = model::builtin("Pinyin");
    assert!(
        pinyin.rows.len() >= 500,
        "拼音内置题库应包含 500+ 道题，当前 {}",
        pinyin.rows.len()
    );
    for (id, _) in model::SUBJECTS {
        if id == "WorkBuddy" {
            let lessons = model::workbuddy_lessons();
            assert_eq!(lessons.len(), 15);
            for lesson in &lessons {
                assert!(!lesson.title.is_empty() && !lesson.article.is_empty());
                assert_eq!(lesson.questions.len(), 10);
                for q in &lesson.questions {
                    assert_eq!(q.options.len(), 4);
                    assert!(q.correct < 4);
                }
            }
            continue;
        }
        let bank = model::builtin(id);
        assert!(!bank.rows.is_empty());
        assert!(bank
            .rows
            .iter()
            .all(|l| l.answer.is_empty() == (id == "Pinyin")));
    }
    assert!(model::parse_questions("题目,答案\n问题,\n".as_bytes(), b',').is_err());
    assert!(model::parse_questions("题目,答案\n问题,答案,多一列\n".as_bytes(), b',').is_err());
    assert_eq!(model::answer_key("  ＴＨＡＮＫ   ＹＯＵ "), "thank you");
    assert_eq!(model::answer_key("-2.5"), "-2.5");
    let legacy: Session = quick_xml::de::from_str("<Session><Settings/></Session>")?;
    assert_eq!(legacy.settings.subject, "Pinyin");
    Ok(())
}

#[test]
fn workbuddy_choice_and_penalty() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("WorkBuddyTest-{}", rand::random::<u64>()));
    let mut s = Session::default();
    s.settings.set_pin("963841")?;
    s.settings.subject = "WorkBuddy".into();
    s.start();
    assert_eq!(s.active_lesson, "Choice");
    assert_eq!(s.active_article_id, "wb-01");
    assert!(s.reading_article);
    assert_eq!(s.choice_target, 6);
    assert_eq!(s.choice_queue.items.len(), 6);
    assert_eq!(s.choice_reserve.items.len(), 4);
    s.reading_article = false;

    // 连续答错 3 次：每次立刻跳到下一题且错题留在队列中；第 3 次触发 +1 新题。
    let p1 = s.current_choice().unwrap().prompt.clone();
    let wrong1 = (s.current_choice().unwrap().correct + 1) % 4;
    assert_eq!(
        s.submit_choice(wrong1),
        Some(model::ChoiceOutcome::WrongRequeued)
    );
    assert_eq!(s.completed_syllables, 0);
    assert_eq!(s.wrong_attempts, 1);
    assert_eq!(s.choice_target, 6);
    assert_ne!(s.current_choice().unwrap().prompt, p1);
    assert_eq!(s.choice_queue.items.last().unwrap().prompt, p1);

    let wrong2 = (s.current_choice().unwrap().correct + 1) % 4;
    assert_eq!(
        s.submit_choice(wrong2),
        Some(model::ChoiceOutcome::WrongRequeued)
    );
    assert_eq!(s.wrong_attempts, 2);
    assert_eq!(s.choice_target, 6);

    let wrong3 = (s.current_choice().unwrap().correct + 1) % 4;
    assert_eq!(
        s.submit_choice(wrong3),
        Some(model::ChoiceOutcome::WrongPenaltyAdded)
    );
    assert_eq!(s.wrong_attempts, 3);
    assert_eq!(s.penalty_added, 1);
    assert_eq!(s.choice_target, 7);
    assert_eq!(s.choice_queue.items.len(), 7);

    // 持久化恢复后进度、队列和错题罚题计数全部保留。
    s.save(&dir)?;
    let mut s = Session::load(&dir)?;
    assert_eq!(s.active_lesson, "Choice");
    assert_eq!(s.wrong_attempts, 3);
    assert_eq!(s.penalty_added, 1);
    assert_eq!(s.choice_target, 7);
    assert_eq!(s.choice_queue.items.len(), 7);

    // 模拟持续乱点超过本课备用题库（再错 12 次 -> 再加 4 题，共加 5 题，目标 11 题），验证题库无穷补题。
    for _ in 0..12 {
        let w = (s.current_choice().unwrap().correct + 1) % 4;
        assert!(s.submit_choice(w).is_some());
    }
    assert_eq!(s.wrong_attempts, 15);
    assert_eq!(s.penalty_added, 5);
    assert_eq!(s.choice_target, 11);
    assert_eq!(s.choice_queue.items.len(), 11);

    // 认真答对全部剩余 11 题，任务完成并记录 wb-01 已完成。
    for i in 0..11 {
        let ok = s.current_choice().unwrap().correct;
        let out = s.submit_choice(ok);
        if i < 10 {
            assert_eq!(out, Some(model::ChoiceOutcome::Correct));
            assert!(s.practice_required);
        } else {
            assert_eq!(out, Some(model::ChoiceOutcome::Completed));
            assert!(!s.practice_required);
        }
    }
    assert_eq!(s.completed_articles, ["wb-01"]);

    // 下一轮自动进入第 2 课 wb-02。
    s.start();
    assert_eq!(s.active_article_id, "wb-02");
    assert!(s.reading_article);
    assert_eq!(s.choice_target, 6);
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
#[ignore]
fn generic_cloud() -> Result<()> {
    let mut code = String::new();
    let mut subject = String::new();
    std::io::stdin().read_line(&mut code)?;
    std::io::stdin().read_line(&mut subject)?;
    let dir = PathBuf::from(std::env::var("PB_FIXTURE_DIR")?);
    let mut s = Session::default();
    let policy = cloud::sync(code.trim(), &cloud::status(&s, false), &dir, 0, false)?
        .policy
        .unwrap();
    assert_eq!(policy.subject, subject.trim());
    assert!(!policy.questions.rows.is_empty());
    assert!(policy.questions.rows.iter().all(|l| !l.answer.is_empty()));
    s.settings.subject = policy.subject;
    s.settings.question_bank = policy.questions;
    s.settings.practice_length = 6;
    s.settings.set_pin("963841")?;
    s.start();
    for _ in 0..6 {
        assert!(s.submit(&s.answer()));
    }
    assert!(!s.practice_required);
    Ok(())
}

#[test]
fn chapter_rotation_and_persistence() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("LearningChapters-{}", rand::random::<u64>()));
    let mut s = Session::default();
    s.settings.set_pin("963841")?;
    s.settings.subject = "Math".into();
    s.settings.lesson_mode = "Alternating".into();
    s.settings.selected_tasks = vec!["Pinyin".into(), "Video".into()];
    s.settings.video_paths.files = vec!["a.mp4".into(), "b.mp4".into()];
    s.start();
    assert_eq!(s.active_subject, "Pinyin");
    assert!(s.current().unwrap().0.answer.is_empty());
    s.finish();
    s.start();
    assert_eq!(s.active_video, "a.mp4");
    s.video_position_milliseconds = 12000;
    s.video_rate_percent = 150;
    s.save(&dir)?;
    let mut s = Session::load(&dir)?;
    assert_eq!(s.video_position_milliseconds, 12000);
    assert_eq!(s.video_rate_percent, 150);
    assert_eq!(s.settings.selected_tasks, ["Pinyin", "Video"]);
    s.finish();
    assert!(!s.chapters[0].completed);
    s.start();
    s.finish();
    s.start();
    assert_eq!(s.active_video, "a.mp4");
    assert_eq!(s.video_position_milliseconds, 12000);
    s.video_ended();
    assert!(s.chapters[0].completed);
    s.start();
    s.finish();
    s.start();
    assert_eq!(s.active_video, "b.mp4");
    s.video_ended();
    s.start();
    s.finish();
    s.start();
    assert_eq!(s.active_video, "a.mp4");
    s.video_position_milliseconds = 4000;
    s.finish();
    s.start();
    s.finish();
    s.start();
    assert_eq!(s.video_position_milliseconds, 4000);
    s.settings.video_paths.files.reverse();
    s.save(&dir)?;
    let restored = Session::load(&dir)?;
    assert_eq!(
        restored
            .chapters
            .iter()
            .find(|p| p.file == "a.mp4")
            .unwrap()
            .position,
        4000
    );
    fs::remove_dir_all(dir)?;
    println!("PASS selected tasks, persistent chapter/position/rate, early unlock, natural completion and course review");
    Ok(())
}

#[test]
#[ignore]
fn task_cloud() -> Result<()> {
    let mut code = String::new();
    let mut expected = String::new();
    std::io::stdin().read_line(&mut code)?;
    std::io::stdin().read_line(&mut expected)?;
    let dir = PathBuf::from(std::env::var("PB_FIXTURE_DIR")?);
    let mut s = Session::default();
    let update = cloud::sync(code.trim(), &cloud::status(&s, false), &dir, 0, false)?;
    let p = update.policy.unwrap();
    assert_eq!(p.tasks.join(","), expected.trim());
    assert_eq!(p.video_names.len(), p.videos.len());
    if !p.videos.is_empty() {
        assert_eq!(p.video_names, ["chapter-two.mp4", "fixture.mp4"]);
        assert_ne!(p.videos[0], p.videos[1]);
    }
    s.settings.lesson_mode = p.mode;
    s.settings.selected_tasks = p.tasks.clone();
    s.settings.subject = p.subject;
    s.settings.video_paths.files = p.videos;
    s.settings.video_titles = s
        .settings
        .video_paths
        .files
        .iter()
        .zip(p.video_names)
        .map(|(file, name)| model::VideoTitle {
            file: file.clone(),
            name,
        })
        .collect();
    s.settings.set_pin("963841")?;
    for task in p.tasks {
        s.start();
        assert_eq!(s.active_subject, task);
        if task == "Video" {
            assert_eq!(s.settings.video_name(&s.active_video), "chapter-two");
        }
        s.finish();
    }
    s.save(&dir)?;
    let restored = Session::load(&dir)?;
    assert_eq!(restored.settings.selected_tasks, s.settings.selected_tasks);
    assert_eq!(
        restored.settings.video_titles.len(),
        s.settings.video_titles.len()
    );
    println!(
        "PASS selected tasks, ordered chapter download, names and saved configuration via HTTPS"
    );
    Ok(())
}

#[test]
#[ignore]
fn library_exchange() -> Result<()> {
    let mut code = String::new();
    std::io::stdin().read_line(&mut code)?;
    let root = PathBuf::from(std::env::var("PB_FIXTURE_DIR")?).join("library-exchange");
    let folder = root.join("local-folder");
    fs::create_dir_all(folder.join("unit"))?;
    let first = folder.join("01.mp4");
    let second = folder.join("unit/02.mp4");
    fs::write(&first, fs::read("fixture-lesson.mp4")?)?;
    let mut video = fs::read("fixture-lesson.mp4")?;
    video.extend_from_slice(b"child-library-upload");
    fs::write(&second, &video)?;
    fs::write(folder.join("cover.txt"), "ignored")?;
    let mut pending = folder_videos(&folder)?;
    assert_eq!(
        pending
            .iter()
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>(),
        ["01.mp4", "unit/02.mp4"]
    );
    let bank = folder.join("questions.csv");
    fs::write(&bank, "题目,答案\n2+2,4\n")?;
    pending.push(model::UploadAsset {
        id: String::new(),
        file: bank.to_string_lossy().into_owned(),
        name: "学习端题库.csv".into(),
    });
    pending.push(model::UploadAsset {
        id: String::new(),
        file: folder.join("missing.mp4").to_string_lossy().into_owned(),
        name: "missing.mp4".into(),
    });
    let dir = root.join("cache");
    let mut s = Session::default();
    s.settings.video_paths.files = vec![second.to_string_lossy().into_owned()];
    s.chapters.push(model::ChapterProgress {
        file: second.to_string_lossy().into_owned(),
        position: 1800,
        completed: false,
    });
    s.practice_required = true;
    s.active_lesson = "Video".into();
    s.active_video = second.to_string_lossy().into_owned();
    s.video_position_milliseconds = 1800;
    s.pending_uploads = pending.clone();
    let update = cloud::exchange(
        code.trim(),
        &cloud::status(&s, false),
        &dir,
        u64::MAX,
        false,
        pending.clone(),
    )?;
    assert_eq!(update.uploaded.len(), 3);
    assert!(update.transfer_error.contains("missing.mp4"));
    let uploaded = update
        .library
        .iter()
        .find(|item| item.name == "unit/02.mp4")
        .unwrap();
    assert_eq!(fs::read(&uploaded.file)?, video);
    assert!(update
        .library
        .iter()
        .all(|item| std::path::Path::new(&item.file).is_file()));
    let repeat = cloud::exchange(
        code.trim(),
        &cloud::status(&s, false),
        &dir,
        u64::MAX,
        false,
        pending[..3].to_vec(),
    )?;
    assert_eq!(repeat.library.len(), update.library.len());
    assert!(repeat.transfer_error.is_empty());
    unsafe {
        let name = wide(&format!("LibrarySync{}", rand::random::<u64>()));
        let desktop = CreateDesktopW(name.as_ptr(), null(), null(), 0, 0x1ff, null());
        assert!(!desktop.is_null() && SetThreadDesktop(desktop) != 0);
        let mut app = App::new(root.join("managed"), init()?)?;
        app.s = s;
        app.apply(update);
        assert_eq!(app.s.pending_uploads.len(), 1);
        assert_eq!(app.s.chapters[0].position, 1800);
        assert_eq!(app.s.chapters[0].file, app.s.settings.video_paths.files[0]);
        assert_eq!(app.s.active_video, app.s.settings.video_paths.files[0]);
        app.s.save(&root.join("managed"))?;
        let saved = Session::load(&root.join("managed"))?;
        assert_eq!(saved.pending_uploads.len(), 1);
        assert_eq!(saved.library.len(), app.s.library.len());
        assert_eq!(
            saved
                .settings
                .video_name(&saved.settings.video_paths.files[0]),
            "02"
        );
    }
    println!("PASS recursive folders, child-to-parent stream upload, parent-to-child download, deduplication, failed-file isolation, offline queue and chapter mapping");
    Ok(())
}
