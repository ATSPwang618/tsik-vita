//! Pre-baked, asset-independent-at-use waiting notices for Tsukihime on Vita.

#[derive(Clone, Copy, Debug)]
pub(super) enum Message {
    Save,
    Load,
    Settings,
    Page,
}

const TEXT: [&str; 8] = [
    "セーブ中です。終了しないでください。",
    "セーブデータを読み込んでいます…",
    "設定を保存しています…",
    "読み込み中…",
    "正在保存，请勿关闭游戏…",
    "正在读取存档…",
    "正在保存设置…",
    "正在加载…",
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
    use knife_render::{Quad, RenderTarget, Renderer, VitaWaitOverlay};

    const WIDTH: u32 = 336;
    const ROW: u32 = 44;
    const BG: [f32; 4] = [0.046, 0.071, 0.12, 1.0];
    const BLUE: [f32; 4] = [0.47, 0.73, 0.94, 1.0];
    const WHITE: [f32; 4] = [0.90, 0.95, 1.0, 1.0];

    pub(in crate::ui) struct Display(VitaWaitOverlay);

    impl Display {
        pub(in crate::ui) fn new(r: &mut Renderer, font: &mut FontAtlas) -> anyhow::Result<Self> {
            let atlas =
                r.try_create_composite_target(WIDTH, ROW * TEXT.len() as u32, "wait notice strip")?;
            let mut quads = Vec::new();
            for (i, text) in TEXT.iter().enumerate() {
                let y = i as f32 * ROW as f32;
                let mut rect = |x, dy, w, h, color| {
                    quads.push(Quad::rect(r.white.clone(), [x, y + dy, w, h], color));
                };
                rect(0.0, 1.0, WIDTH as f32, 1.0, [0.22, 0.37, 0.54, 1.0]);
                rect(0.0, 1.0, 35.0, 1.0, BLUE);
                // Two offset discs form a crescent; one-pixel scanlines give the small icon a clean silhouette.
                for (cx, cy, radius, color) in
                    [(20.0_f32, 22.0_f32, 9.0_f32, BLUE), (23.6, 19.6, 8.0, BG)]
                {
                    for py in 10..34 {
                        let dy = py as f32 + 0.5 - cy;
                        if dy.abs() < radius {
                            let dx = (radius * radius - dy * dy).sqrt();
                            rect(cx - dx, py as f32, dx * 2.0, 1.0, color);
                        }
                    }
                }
                let size = [17.0, 20.0];
                let measured = font.measure_slot(text, size, 0.5);
                let scale = ((WIDTH as f32 - 58.0) / measured.max(1.0)).min(1.0);
                font.draw_str_slot(
                    r,
                    &mut quads,
                    text,
                    size.map(|v| v * scale),
                    0.5,
                    [42.0, y + 22.0 + 7.0 * scale],
                    WHITE,
                );
            }
            let mut encoder = r.encoder();
            r.try_draw(&mut encoder, &atlas, Some(BG), &quads)?;
            r.vita_submit_preview(encoder)?;
            Ok(Self(r.vita_wait_overlay(&atlas)?))
        }

        pub(in crate::ui) fn show(
            &self,
            canvas: &RenderTarget,
            message: Message,
            language: usize,
        ) -> bool {
            let row = message.row(language);
            let h = ROW as f32;
            let w = WIDTH as f32;
            let atlas_h = h * TEXT.len() as f32;
            let rect = [
                knife_render::CANVAS_W as f32 - w - 23.0,
                knife_render::CANVAS_H as f32 - h - 22.0,
                w,
                h,
            ];
            let uv = [
                0.0,
                row as f32 * h / atlas_h,
                1.0,
                (row + 1) as f32 * h / atlas_h,
            ];
            match self.0.show(canvas, rect, uv) {
                Ok(()) => {
                    if knife_perf::enabled() {
                        tracing::info!(?message, "Vita wait notice displayed");
                    }
                    true
                }
                Err(error) => {
                    tracing::warn!(%error, ?message, "Vita wait notice unavailable");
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
                assert!(!TEXT[index].is_empty());
                used.push(index);
            }
        }
        assert_eq!(used.len(), TEXT.len());
    }
}
