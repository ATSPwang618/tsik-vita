//! Pre-baked fullscreen waiting captions for Tsukihime on Vita.

#[derive(Clone, Copy, Debug)]
pub(super) enum Message {
    Save,
    Load,
    Settings,
    Page,
}

const TEXT: [(&str, &str); 8] = [
    ("セーブ中", "ゲームを終了しないでください"),
    ("ロード中", "しばらくお待ちください"),
    ("設定を保存中", "ゲームを終了しないでください"),
    ("読み込み中", "しばらくお待ちください"),
    ("正在保存存档", "请勿关闭游戏"),
    ("正在读取存档", "请耐心等待"),
    ("正在保存设置", "请勿关闭游戏"),
    ("正在加载资源", "请耐心等待"),
];

impl Message {
    #[cfg(test)]
    const ALL: [Self; 4] = [Self::Save, Self::Load, Self::Settings, Self::Page];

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
    use knife_render::{Quad, Renderer, VitaWaitScreen};

    // One strip of 1:1 native pixels, not eight fullscreen textures.
    const WIDTH: u32 = 448;
    const ROW: u32 = 88;
    const BG: [f32; 4] = [8.0 / 255.0, 14.0 / 255.0, 25.0 / 255.0, 1.0];
    const WHITE: [f32; 4] = [0.95, 0.97, 1.0, 1.0];
    const BLUE: [f32; 4] = [0.68, 0.81, 0.95, 1.0];

    pub(in crate::ui) struct Display(VitaWaitScreen);

    impl Display {
        pub(in crate::ui) fn new(r: &mut Renderer, font: &mut FontAtlas) -> anyhow::Result<Self> {
            let rows = TEXT.len() as u32;
            let atlas = r.try_create_target(WIDTH, ROW * rows, "wait screen captions")?;
            let mut quads = Vec::new();
            for (i, &(heading, caption)) in TEXT.iter().enumerate() {
                let y = i as f32 * ROW as f32;
                // The cool-blue rule frames the message without competing with it.
                quads.push(Quad::rect(
                    r.white.clone(),
                    [WIDTH as f32 / 2.0 - 36.0, y + 4.0, 72.0, 1.0],
                    BLUE,
                ));
                for (text, size, spacing, baseline, color) in [
                    (heading, [37.0, 40.0], 1.0, 44.0, WHITE),
                    (caption, [19.0, 22.0], 1.0, 74.0, BLUE),
                ] {
                    let measured = font.measure_slot(text, size, spacing);
                    anyhow::ensure!(
                        measured <= WIDTH as f32 - 16.0,
                        "wait caption too wide: {text}"
                    );
                    let start = quads.len();
                    font.draw_str_slot(
                        r,
                        &mut quads,
                        text,
                        size,
                        spacing,
                        [(WIDTH as f32 - measured) * 0.5, y + baseline],
                        color,
                    );
                    anyhow::ensure!(
                        quads.len() > start,
                        "wait screen line rendered no glyphs: {text}"
                    );
                }
            }
            let mut encoder = r.encoder();
            r.try_draw(&mut encoder, &atlas, Some(BG), &quads)?;
            r.vita_submit_preview(encoder)?;
            Ok(Self(r.vita_wait_screen(&atlas, rows, BG)?))
        }

        pub(in crate::ui) fn show(&self, message: Message, language: usize) -> bool {
            match self.0.show(message.row(language) as u32) {
                Ok(()) => {
                    if knife_perf::enabled() {
                        tracing::info!(?message, "Vita fullscreen wait displayed");
                    }
                    true
                }
                Err(error) => {
                    tracing::warn!(%error, ?message, "Vita fullscreen wait unavailable");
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
