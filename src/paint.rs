use super::*;
use windows_sys::Win32::Graphics::Gdi::*;
pub const NAVY: u32 = 0x193f40;
pub const MUTE: u32 = 0x547273;
pub const BLUE: u32 = 0x08796d;
pub const WHITE: u32 = 0xffffff;
pub const SKY: u32 = 0xf1f8f5;
pub const EDGE: u32 = 0xd5e6df;
const MINT: u32 = 0xd6f6e9;
const GREEN: u32 = 0x087963;
pub fn rgb(v: u32) -> u32 {
    (v & 255) << 16 | (v & 0xff00) | (v >> 16)
}
pub struct Art(Vec<u8>);
impl Art {
    pub fn load() -> Self {
        // 插画仅在设置或学习窗口打开时解码，平时计时不分配位图。
        let mut data = png::Decoder::new(&include_bytes!("valley.png")[..])
            .read_info()
            .unwrap();
        let mut pixels = vec![0; data.output_buffer_size()];
        let meta = data.next_frame(&mut pixels).unwrap();
        for p in pixels.chunks_exact_mut(4) {
            p.swap(0, 2)
        }

        assert_eq!(
            (meta.width, meta.height, meta.color_type),
            (2160, 480, png::ColorType::Rgba)
        );
        Self(pixels)
    }
}
pub struct Canvas {
    pub dc: HDC,
    pub scale: f32,
    pub x: i32,
    pub y: i32,
}
impl Canvas {
    pub fn new(w: i32, h: i32, width: i32, height: i32, dc: HDC) -> Self {
        let scale = (w as f32 / width as f32).min(h as f32 / height as f32);
        Self {
            scale,
            x: (w - (width as f32 * scale) as i32) / 2,
            y: (h - (height as f32 * scale) as i32) / 2,
            dc,
        }
    }
    pub fn n(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }
    pub fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.x + self.n(x),
            top: self.y + self.n(y),
            right: self.x + self.n(x + w),
            bottom: self.y + self.n(y + h),
        }
    }
    pub unsafe fn box_at(&self, x: i32, y: i32, w: i32, h: i32, r: i32, c: u32) {
        let b = CreateSolidBrush(rgb(c));
        let prev = SelectObject(self.dc, b);
        let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
        let a = self.rect(x, y, w, h);
        RoundRect(
            self.dc,
            a.left,
            a.top,
            a.right + 1,
            a.bottom + 1,
            self.n(2 * r),
            self.n(2 * r),
        );
        SelectObject(self.dc, prev);
        SelectObject(self.dc, pen);
        DeleteObject(b);
    }
    pub unsafe fn text(
        &self,
        s: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        size: i32,
        color: u32,
        bold: bool,
    ) {
        self.label(s, x, y, w, h, size, color, bold, DT_CENTER)
    }
    pub unsafe fn left(
        &self,
        s: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        size: i32,
        color: u32,
        bold: bool,
    ) {
        self.label(s, x, y, w, h, size, color, bold, DT_LEFT)
    }
    unsafe fn label(
        &self,
        s: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        size: i32,
        color: u32,
        bold: bool,
        align: u32,
    ) {
        let font = font(self.n(size), bold);
        let old = SelectObject(self.dc, font);
        SetBkMode(self.dc, TRANSPARENT as i32);
        SetTextColor(self.dc, rgb(color));
        DrawTextW(
            self.dc,
            wide(s).as_ptr(),
            -1,
            &mut self.rect(x, y, w, h),
            align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        SelectObject(self.dc, old);
        DeleteObject(font);
    }
    pub unsafe fn wrap(
        &self,
        s: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        size: i32,
        color: u32,
        bold: bool,
        align: u32,
    ) -> i32 {
        let font = font(self.n(size), bold);
        let old = SelectObject(self.dc, font);
        SetBkMode(self.dc, TRANSPARENT as i32);
        SetTextColor(self.dc, rgb(color));
        let mut r = self.rect(x, y, w, h);
        let drawn = DrawTextW(
            self.dc,
            wide(s).as_ptr(),
            -1,
            &mut r,
            align | DT_WORDBREAK | DT_NOPREFIX,
        );
        SelectObject(self.dc, old);
        DeleteObject(font);
        (drawn as f32 / self.scale.max(0.1)).ceil() as i32
    }
    pub unsafe fn field(&self, x: i32, y: i32, w: i32, h: i32) {
        self.box_at(x, y, w, h, 11, 0xb8d2ca);
        self.box_at(x + 1, y + 1, w - 2, h - 2, 10, WHITE)
    }
    pub unsafe fn logo(&self, x: i32, y: i32) {
        self.box_at(x, y, 41, 41, 14, BLUE);
        self.box_at(x + 8, y + 12, 11, 17, 3, WHITE);
        self.box_at(x + 22, y + 10, 11, 18, 3, WHITE);
        self.box_at(x + 29, y - 1, 11, 11, 6, 0xffbe58);
    }
    pub unsafe fn nav_icon(&self, id: usize, color: u32) {
        let pen = CreatePen(PS_SOLID, self.n(2), rgb(color));
        let prev = SelectObject(self.dc, pen);
        let brush = SelectObject(self.dc, GetStockObject(NULL_BRUSH));
        let line = |a, b, x, y| {
            MoveToEx(self.dc, self.n(a), self.n(b), null_mut());
            LineTo(self.dc, self.n(x), self.n(y));
        };
        let n = |v| self.n(v);
        match id {
            settings::DEVICE => {
                RoundRect(self.dc, n(19), n(15), n(40), n(29), n(4), n(4));
                line(29, 29, 29, 34);
                line(23, 34, 36, 34);
            }
            settings::TIME => {
                Ellipse(self.dc, n(19), n(14), n(39), n(34));
                line(29, 18, 29, 24);
                line(29, 24, 34, 27);
            }
            _ => {
                for x in [19, 29] {
                    RoundRect(self.dc, n(x), n(16), n(x + 10), n(32), n(3), n(3));
                }
                line(29, 18, 29, 34);
            }
        }
        SelectObject(self.dc, brush);
        SelectObject(self.dc, prev);
        DeleteObject(pen);
    }
    pub unsafe fn valley(&self, art: &Art, x: i32, y: i32, w: i32, h: i32, from: i32, span: i32) {
        let pixels = &art.0;
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = 40;
        info.bmiHeader.biWidth = 2160;
        info.bmiHeader.biHeight = -(480);
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let r = self.rect(x, y, w, h);
        SetStretchBltMode(self.dc, HALFTONE);
        SetBrushOrgEx(self.dc, 0, 0, null_mut());
        StretchDIBits(
            self.dc,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            from * 3 / 2,
            0,
            span * 3 / 2,
            480,
            pixels.as_ptr() as _,
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }
}
pub unsafe fn font(px: i32, bold: bool) -> HFONT {
    CreateFontW(
        -px,
        0,
        0,
        0,
        if bold { 700 } else { 400 },
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        wide("Microsoft YaHei UI").as_ptr(),
    )
}
pub unsafe fn draw(hwnd: HWND, canvas_size: (i32, i32), bg: u32, paint: impl FnOnce(&Canvas)) {
    let mut r = RECT::default();
    GetClientRect(hwnd, &mut r);
    if r.right <= 0 || r.bottom <= 0 {
        return;
    }
    let dc = GetDC(hwnd);
    let mem = CreateCompatibleDC(dc);
    let buf = CreateCompatibleBitmap(dc, r.right, r.bottom);
    let old = SelectObject(mem, buf);
    let brush = CreateSolidBrush(rgb(bg));
    FillRect(mem, &r, brush);
    DeleteObject(brush);
    let canvas = Canvas::new(r.right, r.bottom, canvas_size.0, canvas_size.1, mem);
    paint(&canvas);
    #[cfg(test)]
    if let Ok(snapshot) = std::env::var("PB_CAPTURE") {
        std::env::remove_var("PB_CAPTURE");
        let (width, height) = canvas_size;
        if width == 920 {
            let mut child = GetWindow(hwnd, GW_CHILD);
            while !child.is_null() {
                if GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE != 0 {
                    let mut rect = RECT::default();
                    GetWindowRect(child, &mut rect);
                    let mut pt = POINT { x: 0, y: 0 };
                    MapWindowPoints(child, hwnd, &mut pt, 1);

                    let saved = SaveDC(mem);
                    SetViewportOrgEx(mem, pt.x, pt.y, null_mut());
                    IntersectClipRect(mem, 0, 0, rect.right - rect.left, rect.bottom - rect.top);
                    SendMessageW(
                        child,
                        WM_PRINTCLIENT,
                        mem as usize,
                        (PRF_CLIENT | PRF_NONCLIENT | PRF_ERASEBKGND | PRF_CHILDREN) as isize,
                    );
                    RestoreDC(mem, saved);
                }
                child = GetWindow(child, GW_HWNDNEXT);
            }
        }
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = 40;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let dst = CreateCompatibleDC(dc);
        let mut bits = std::ptr::null_mut();
        let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let prev = SelectObject(dst, dib);
        SetStretchBltMode(dst, HALFTONE);
        SetBrushOrgEx(dst, 0, 0, std::ptr::null_mut());
        StretchBlt(
            dst,
            0,
            0,
            width,
            height,
            mem,
            canvas.x,
            canvas.y,
            canvas.n(width),
            canvas.n(height),
            SRCCOPY,
        );
        GdiFlush();
        std::fs::write(
            format!("target/{}.bgra", snapshot),
            std::slice::from_raw_parts(bits as *const u8, (width * height * 4) as usize),
        )
        .unwrap();
        SelectObject(dst, prev);
        DeleteObject(dib);
        DeleteDC(dst);
    }
    BitBlt(dc, 0, 0, r.right, r.bottom, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old);
    DeleteObject(buf);
    DeleteDC(mem);
    ReleaseDC(hwnd, dc);
}
pub fn clock(ms: u64) -> String {
    format!("{:02}:{:02}", ms / 60000, ms / 1000 % 60)
}
pub unsafe fn lesson(
    c: &Canvas,
    art: &Art,
    s: &Session,
    typed: &str,
    wrong: bool,
    hint: bool,
    choice_feedback: Option<model::ChoiceOutcome>,
    video: Option<&media::Video>,
    pin: bool,
) {
    let video_mode = s.active_lesson == "Video";
    let choice_mode = s.active_lesson == "Choice";
    let margin = (c.x as f32 / c.scale).ceil() as i32;
    let extra = (c.y as f32 / c.scale).ceil() as i32;
    c.valley(art, -margin, 440, 1200 + margin * 2, 320 + extra, 0, 1440);
    c.logo(59, 34);
    c.left("学习休息站", 115, 31, 165, 49, 24, NAVY, true);
    c.box_at(1010, 32, 144, 46, 23, WHITE);
    c.text("家长解锁", 1010, 32, 144, 46, 18, MUTE, true);
    if video_mode {
        let (label, len, playing) = video
            .map(|v| {
                (
                    if v.playing { "正在播放" } else { v.message },
                    v.duration,
                    v.playing,
                )
            })
            .unwrap_or(("视频打不开，请家长检查文件", 1, false));
        let chapter = s
            .settings
            .video_paths
            .files
            .iter()
            .position(|f| *f == s.active_video)
            .unwrap_or(0)
            + 1;
        let name = s.settings.video_name(&s.active_video);
        c.text(
            &format!(
                "第 {chapter}/{} 章 · {name}",
                s.settings.video_paths.files.len()
            ),
            290,
            26,
            710,
            52,
            22,
            NAVY,
            true,
        );
        c.box_at(87, 93, 1026, 584, 22, NAVY);
        c.box_at(100, 693, 1000, 8, 4, EDGE);
        c.box_at(
            100,
            693,
            (1000 * s.video_position_milliseconds / len.max(1)).min(1000) as i32,
            8,
            4,
            BLUE,
        );
        c.box_at(55, 704, 1090, 52, 19, WHITE);
        c.text(
            label,
            65,
            708,
            485,
            44,
            19,
            if playing { GREEN } else { NAVY },
            true,
        );
        for (i, rate) in [100, 125, 150].iter().enumerate() {
            let x = 590 + i as i32 * 90;
            let selected = video.is_some_and(|v| v.rate_percent == *rate);
            c.box_at(x, 708, 80, 44, 12, if selected { BLUE } else { SKY });
            c.text(
                &format!("{:.2}×", *rate as f32 / 100.0),
                x,
                708,
                80,
                44,
                16,
                if selected { WHITE } else { NAVY },
                true,
            );
        }
        c.text(
            &format!(
                "{}  /  {}",
                clock(s.video_position_milliseconds),
                clock(len)
            ),
            865,
            708,
            265,
            44,
            19,
            MUTE,
            true,
        );
    } else if choice_mode {
        if let Some((lesson_no, lesson_total, article)) = s.current_article() {
            if s.reading_article {
                c.box_at(380, 32, 440, 46, 23, WHITE);
                c.text(
                    &format!("AI 启蒙小课堂 · 第 {lesson_no}/{lesson_total} 课"),
                    380,
                    32,
                    440,
                    46,
                    18,
                    BLUE,
                    true,
                );
                c.text(&article.title, 80, 92, 1040, 52, 28, NAVY, true);
                c.box_at(93, 154, 1014, 476, 26, EDGE);
                c.box_at(95, 156, 1010, 472, 24, WHITE);
                let mut cursor_y = 186;
                for para in article.article.split("\n\n") {
                    let h = c.wrap(
                        para,
                        138,
                        cursor_y,
                        924,
                        608 - cursor_y,
                        21,
                        NAVY,
                        false,
                        DT_LEFT,
                    );
                    cursor_y += h + 16;
                    if cursor_y >= 604 {
                        break;
                    }
                }
                c.box_at(420, 650, 360, 58, 18, BLUE);
                c.text(
                    if s.completed_syllables == 0 && s.wrong_attempts == 0 {
                        "读完了，开始答题"
                    } else {
                        "看明白了，继续答题"
                    },
                    420,
                    650,
                    360,
                    58,
                    22,
                    WHITE,
                    true,
                );
                c.text(
                    "按回车或空格也可以开始   ·   答题时随时可回顾文章",
                    250,
                    714,
                    700,
                    30,
                    16,
                    NAVY,
                    true,
                );
            } else if let Some(q) = s.current_choice() {
                let done = s.completed_syllables;
                let total = s.choice_target.max(1);
                c.box_at(316, 49, 236, 12, 6, EDGE);
                c.box_at(316, 49, ((done * 236) / total).min(236) as i32, 12, 6, BLUE);
                c.text(
                    &format!("{done} / {total} 题"),
                    560,
                    31,
                    118,
                    46,
                    19,
                    BLUE,
                    true,
                );
                let mistake_bg = if s.wrong_attempts > 0 {
                    0xffefec
                } else {
                    WHITE
                };
                let mistake_fg = if s.wrong_attempts > 0 { 0xc64d36 } else { MUTE };
                let mistake_text = if s.penalty_added > 0 {
                    format!("错 {} · 加{}题", s.wrong_attempts, s.penalty_added)
                } else {
                    format!("错题 {}/3", s.wrong_attempts % 3)
                };
                c.box_at(686, 34, 162, 42, 21, mistake_bg);
                c.text(&mistake_text, 686, 34, 162, 42, 16, mistake_fg, true);
                c.box_at(864, 32, 134, 46, 23, MINT);
                c.text("回顾文章", 864, 32, 134, 46, 17, BLUE, true);

                let short_title = article
                    .title
                    .split_once(" · ")
                    .map(|(_, rest)| rest)
                    .unwrap_or(&article.title);
                c.text(
                    &format!("AI 启蒙 · 第 {lesson_no}/{lesson_total} 课 · {short_title}"),
                    100,
                    92,
                    1000,
                    34,
                    17,
                    MUTE,
                    false,
                );
                c.box_at(98, 134, 1004, 132, 24, EDGE);
                c.box_at(100, 136, 1000, 128, 22, WHITE);
                c.wrap(&q.prompt, 136, 168, 928, 84, 24, NAVY, true, DT_LEFT);

                let labels = ["A", "B", "C", "D"];
                for (i, option) in q.options.iter().take(4).enumerate() {
                    let y = 284 + i as i32 * 86;
                    c.box_at(98, y - 2, 1004, 76, 19, EDGE);
                    c.box_at(100, y, 1000, 72, 17, WHITE);
                    c.box_at(120, y + 16, 40, 40, 12, SKY);
                    c.text(labels[i], 120, y + 16, 40, 40, 20, BLUE, true);
                    let text_y = if option.chars().count() > 36 {
                        y + 11
                    } else {
                        y + 23
                    };
                    c.wrap(option, 178, text_y, 898, 52, 20, NAVY, false, DT_LEFT);
                }

                let (bar_bg, bar_fg, bar_msg) = match choice_feedback {
                    Some(model::ChoiceOutcome::Correct) => (
                        MINT,
                        GREEN,
                        "回答正确！继续下一题".to_string(),
                    ),
                    Some(model::ChoiceOutcome::WrongRequeued) => (
                        0xffefec,
                        0xc64d36,
                        format!(
                            "上一题答错了，已加入错题稍后重考（再错 {} 次将新增 1 题）",
                            3 - (s.wrong_attempts % 3)
                        ),
                    ),
                    Some(model::ChoiceOutcome::WrongPenaltyAdded) => (
                        0xffe2dc,
                        0xb0301c,
                        format!(
                            "累计答错 {} 次，已新增 1 道题（本轮目标 {} 题）！点右上角「回顾文章」再读一遍吧",
                            s.wrong_attempts, total
                        ),
                    ),
                    _ => (
                        WHITE,
                        MUTE,
                        "点击选项或按 A / B / C / D 键作答   ·   答错会稍后重考，每错 3 次新增 1 题"
                            .to_string(),
                    ),
                };
                c.box_at(100, 642, 1000, 56, 16, bar_bg);
                c.text(&bar_msg, 118, 642, 964, 56, 17, bar_fg, true);
                c.text(
                    "完成本轮所有题目后自动返回   ·   按 R 键可随时回顾文章",
                    250,
                    710,
                    700,
                    32,
                    16,
                    NAVY,
                    true,
                );
            }
        }
    } else if let Some((line, _)) = s.current().filter(|(l, _)| !l.answer.is_empty()) {
        let done = s.completed_syllables;
        let total = s.settings.practice_length;
        c.box_at(408, 49, 286, 12, 6, EDGE);
        c.box_at(408, 49, (done * 286 / total) as i32, 12, 6, BLUE);
        c.text(
            &format!("{done} / {total} 题"),
            698,
            29,
            116,
            49,
            19,
            BLUE,
            true,
        );
        c.text("想一想，再输入答案", 200, 110, 800, 60, 30, NAVY, true);
        c.box_at(150, 196, 900, 170, 28, WHITE);
        let f = font(c.n(30), true);
        let old = SelectObject(c.dc, f);
        SetTextColor(c.dc, rgb(NAVY));
        DrawTextW(
            c.dc,
            wide(&line.text).as_ptr(),
            -1,
            &mut c.rect(185, 222, 830, 130),
            DT_CENTER | DT_WORDBREAK | DT_NOPREFIX,
        );
        SelectObject(c.dc, old);
        DeleteObject(f);
        c.box_at(248, 397, 704, 76, 17, if wrong { 0xc64d36 } else { BLUE });
        c.box_at(250, 399, 700, 72, 15, WHITE);
        c.text(&format!("{typed}│"), 270, 402, 660, 64, 28, NAVY, false);
        c.box_at(330, 505, 540, 80, 20, WHITE);
        c.text(
            if wrong {
                "答案有误，再检查一下"
            } else {
                "按回车提交   ·   支持中文、英文和数字"
            },
            345,
            521,
            510,
            45,
            18,
            if wrong { 0xc64d36 } else { MUTE },
            false,
        );
        c.text("完成本轮题目后自动返回", 350, 609, 500, 40, 17, NAVY, true);
    } else if let Some((line, index)) = s.current() {
        let total = s.settings.practice_length;
        let done = s.completed_syllables;
        let show = done * 2 < total || hint;
        c.box_at(408, 49, 286, 12, 6, EDGE);
        c.box_at(408, 49, (done * 286 / total) as i32, 12, 6, BLUE);
        c.text(
            &format!("{done} / {total} 字"),
            698,
            29,
            116,
            49,
            19,
            BLUE,
            true,
        );
        c.text(
            if done * 2 < total {
                "跟着拼音打字"
            } else {
                "看汉字，想拼音"
            },
            120,
            93,
            960,
            60,
            30,
            NAVY,
            true,
        );
        c.box_at(275, 484, 650, 260, 34, 0x83ad96);
        c.box_at(275, 480, 650, 260, 34, 0xe3f0e9);
        let count = line.text.chars().count().min(total - done + index);
        for (i, (ch, py)) in line
            .text
            .chars()
            .zip(line.pinyin.split_whitespace())
            .take(count)
            .enumerate()
        {
            let x = 600 - 76 * count as i32 + 152 * i as i32 + 6;
            let (bg, fg) = if i == index {
                (BLUE, WHITE)
            } else if i < index {
                (MINT, GREEN)
            } else {
                (WHITE, NAVY)
            };
            let y = if i == index { 175 } else { 185 };
            c.box_at(
                x,
                y + 6,
                140,
                153,
                22,
                if i == index { 0x075b51 } else { 0xdceae4 },
            );
            c.box_at(x, y, 140, 153, 22, bg);
            c.text(
                if show || i < index { py } else { "· · ·" },
                x,
                y + 12,
                140,
                45,
                26,
                if i > index { MUTE } else { fg },
                true,
            );
            c.text(&ch.to_string(), x, y + 53, 140, 83, 58, fg, true);
        }
        let answer = s.answer();
        let next = if show {
            answer.strip_prefix(typed).and_then(|x| x.chars().next())
        } else {
            None
        };
        let color = if wrong { 0xc64d36 } else { BLUE };
        c.box_at(397, 372, 406, 70, 18, color);
        c.box_at(400, 375, 400, 64, 16, WHITE);
        c.text(&format!("{typed}│"), 406, 373, 388, 68, 34, color, true);
        if done * 2 >= total {
            c.text(
                if hint { "隐藏拼音" } else { "查看拼音" },
                817,
                377,
                140,
                58,
                19,
                BLUE,
                true,
            )
        }
        c.text(
            if wrong {
                "再试一次，先检查刚才输入的拼音"
            } else {
                "空格或回车确认      ·      ü 用 v 输入"
            },
            125,
            439,
            950,
            43,
            18,
            if wrong { color } else { MUTE },
            false,
        );
        for (r, keys) in ["qwertyuiop", "asdfghjkl", "zxcvbnm"].iter().enumerate() {
            let y = 504 + r as i32 * 57;
            for (i, key) in keys.chars().enumerate() {
                let x = 600 - 30 * keys.len() as i32 + i as i32 * 60 + 4;
                let hot = next == Some(key);
                c.box_at(x, y + 3, 52, 46, 11, if hot { 0xe29412 } else { 0xb9cfc8 });
                c.box_at(x, y, 52, 46, 11, if hot { 0xffcd57 } else { WHITE });
                c.text(
                    &key.to_ascii_uppercase().to_string(),
                    x,
                    y,
                    52,
                    46,
                    21,
                    NAVY,
                    true,
                );
            }
        }
        let ready = typed == answer;
        c.box_at(439, 678, 322, 45, 12, if ready { BLUE } else { WHITE });
        c.text(
            "空 格 确 认",
            439,
            678,
            322,
            45,
            17,
            if ready { WHITE } else { MUTE },
            true,
        );
    }
    if pin {
        c.box_at(335, 221, 530, 326, 32, NAVY);
        c.text("家长解锁", 355, 253, 490, 58, 30, WHITE, true);
        c.text(
            "输入家长 PIN 后按回车",
            360,
            318,
            480,
            43,
            19,
            0xb1e5db,
            false,
        );
        c.box_at(400, 375, 400, 64, 14, WHITE);
        c.text(&"●".repeat(typed.len()), 402, 375, 396, 64, 20, NAVY, true);
        c.text(
            if wrong {
                "PIN 有误，请重试"
            } else {
                "按 Esc 返回学习"
            },
            363,
            458,
            474,
            49,
            18,
            if wrong { 0xffbc81 } else { WHITE },
            false,
        )
    }
}
