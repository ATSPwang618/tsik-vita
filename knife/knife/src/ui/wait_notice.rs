//! Pre-baked waiting cards composited over the retained Tsukihime frame on Vita.

#[derive(Clone, Copy, Debug)]
pub(super) enum Message {
    Save,
    Load,
    ConfigPage,
    Page,
    Busy,
    Language,
}

const TEXT: [(&str, &str); 12] = [
    ("セーブ中", "ゲームを終了しないでください"),
    ("ロード中", "しばらくお待ちください"),
    ("設定画面の切り替え中", "しばらくお待ちください"),
    ("読み込み中", "しばらくお待ちください"),
    ("処理中", "しばらくお待ちください"),
    ("言語を切り替えています", "しばらくお待ちください"),
    ("正在保存存档", "请勿关闭游戏"),
    ("正在读取存档", "请耐心等待"),
    ("切换设置页面", "请耐心等待"),
    ("正在加载资源", "请耐心等待"),
    ("正在处理", "请耐心等待"),
    ("正在切换语言", "请耐心等待"),
];

impl Message {
    #[cfg(test)]
    const ALL: [Self; 5] = [
        Self::Save,
        Self::Load,
        Self::ConfigPage,
        Self::Page,
        Self::Busy,
        Self::Language,
    ];

    pub(super) fn for_config_write(switching_page: bool) -> Self {
        if switching_page {
            Self::ConfigPage
        } else {
            Self::Busy
        }
    }

    fn row(self, language: usize) -> usize {
        self as usize + if language == 0 { 0 } else { TEXT.len() / 2 }
    }
}

#[derive(Clone, Copy)]
#[cfg_attr(test, allow(dead_code))]
pub(super) enum Page {
    Menu,
    Saves,
    Loads,
    Config,
    Flowchart,
}

impl Page {
    pub(super) fn message(self) -> Message {
        match self {
            Self::Config => Message::ConfigPage,
            _ => Message::Page,
        }
    }
}

#[derive(Default)]
pub(super) struct Pages(u8);

impl Pages {
    pub(super) fn show_once(&mut self, page: Page, present: impl FnOnce() -> bool) {
        let bit = 1 << page as u8;
        if self.0 & bit == 0 && present() {
            self.0 |= bit;
        }
    }
}

/// `present` is a blocking scanout acknowledgement, not just an enqueue.
/// A missing optional notice must not prevent the underlying operation.
pub(super) fn before<S, T>(state: S, present: impl FnOnce(&S), work: impl FnOnce(S) -> T) -> T {
    present(&state);
    work(state)
}

#[cfg(all(target_os = "vita", feature = "tsukihime"))]
mod vita {
    use super::{Message, TEXT};
    use crate::text::FontAtlas;
    use knife_render::{Quad, RenderTarget, Renderer, VITA_WAIT_COLUMNS, VitaWaitScreen};

    const WHITE: [f32; 4] = [1.0; 4];
    const SECONDARY: [f32; 4] = [0.82, 0.85, 0.91, 1.0];

    pub(in crate::ui) struct Display(VitaWaitScreen);

    impl Display {
        pub(in crate::ui) fn new(
            r: &mut Renderer,
            japanese_font: &mut FontAtlas,
            mut chinese_font: Option<&mut FontAtlas>,
            [width, height]: [u32; 2],
            window: &Quad,
            backdrop: &[Quad],
        ) -> anyhow::Result<Self> {
            let count = TEXT.len() as u32;
            let rows = count.div_ceil(VITA_WAIT_COLUMNS);
            // Native-sized copies of the original dialog_win, including its alpha and frame art.
            let atlas = r.try_create_target(
                width * VITA_WAIT_COLUMNS,
                height * rows,
                "original wait dialogs",
            )?;
            let dim = r.try_create_target(480, 270, "original wait backdrop")?;
            let mut quads = Vec::new();
            for (i, &(heading, caption)) in TEXT.iter().enumerate() {
                let language = crate::jinling::wait_row_language(i, TEXT.len());
                let font = if crate::jinling::uses_jinling(language) {
                    chinese_font.as_deref_mut().unwrap_or(&mut *japanese_font)
                } else { &mut *japanese_font };
                let x = (i as u32 % VITA_WAIT_COLUMNS * width) as f32;
                let y = (i as u32 / VITA_WAIT_COLUMNS * height) as f32;
                let mut skin = window.clone();
                for p in &mut skin.pos {
                    p[0] += x;
                    p[1] += y;
                }
                quads.push(skin);
                for (text, size, spacing, baseline, color) in [
                    // Same font proportions as the confirmation dialog, at native scale.
                    (heading, [18.0, 21.0], 2.0, 77.0, WHITE),
                    (caption, [14.0, 16.0], 1.5, 133.0, SECONDARY),
                ] {
                    let measured = font.measure_slot(text, size, spacing);
                    anyhow::ensure!(
                        measured <= width as f32 - 32.0,
                        "wait caption too wide: {text}"
                    );
                    let start = quads.len();
                    font.draw_str_slot(
                        r,
                        &mut quads,
                        text,
                        size,
                        spacing,
                        [x + (width as f32 - measured) * 0.5, y + baseline],
                        color,
                    );
                    anyhow::ensure!(
                        quads.len() > start,
                        "wait screen line rendered no glyphs: {text}"
                    );
                }
            }
            r.vita_bake_wait_art(&dim, backdrop)?;
            r.vita_bake_wait_art(&atlas, &quads)?;
            Ok(Self(r.vita_wait_screen(&dim, &atlas, count)?))
        }

        pub(in crate::ui) fn show(
            &self,
            canvas: &RenderTarget,
            message: Message,
            language: usize,
        ) -> bool {
            match self.0.show(canvas, message.row(language) as u32) {
                Ok(()) => {
                    if knife_perf::enabled() {
                        tracing::info!(?message, "Vita centered wait displayed");
                    }
                    true
                }
                Err(error) => {
                    tracing::warn!(%error, ?message, "Vita centered wait unavailable");
                    false
                }
            }
        }
    }
}
#[cfg(all(target_os = "vita", feature = "tsukihime"))]
pub(super) use vita::Display;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_precede_work_even_without_a_display() {
        let events = std::cell::RefCell::new(Vec::new());
        let result = before(
            &events,
            |events| events.borrow_mut().push("scanout"),
            |events| {
                events.borrow_mut().push("work");
                Err::<(), _>("disk failure")
            },
        );
        assert_eq!(events.into_inner(), ["scanout", "work"]);
        assert_eq!(result, Err("disk failure"));
    }

    #[test]
    fn page_notice_is_once_per_page_but_can_retry_a_failed_present() {
        let mut pages = Pages::default();
        pages.show_once(Page::Config, || false);
        pages.show_once(Page::Config, || true);
        pages.show_once(Page::Config, || panic!("warm page"));
        pages.show_once(Page::Flowchart, || true);
        assert_eq!(pages.0.count_ones(), 2);
    }

    #[test]
    fn config_page_and_plain_write_use_distinct_notices() {
        let config = Page::Config.message();
        assert_eq!(TEXT[config.row(2)], ("切换设置页面", "请耐心等待"));
        assert_eq!(TEXT[Page::Saves.message().row(2)].0, "正在加载资源");
        assert_eq!(
            TEXT[Message::for_config_write(true).row(2)].0,
            "切换设置页面"
        );
        assert_eq!(TEXT[Message::for_config_write(false).row(2)].0, "正在处理");
    }

    #[test]
    fn localized_notice_rows_do_not_overlap() {
        let mut used = Vec::new();
        for language in [0, 2] {
            for message in Message::ALL {
                let index = message.row(language);
                assert!(index < TEXT.len() && !used.contains(&index));
                assert!(!TEXT[index].0.is_empty() && !TEXT[index].1.is_empty());
                used.push(index);
            }
        }
        assert_eq!(used.len(), TEXT.len());
    }
}
