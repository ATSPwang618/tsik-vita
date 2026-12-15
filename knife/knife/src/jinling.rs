//! Optional app0 font, shared by the story and UI without copying its bytes.

pub(crate) fn uses_jinling(language: usize) -> bool {
    language == 2
}

pub(crate) fn wait_row_language(row: usize, count: usize) -> usize {
    // The wait atlas has consecutive, equally sized JA and ZC blocks.
    if row < count / 2 { 0 } else { 2 }
}

#[cfg(all(target_os = "vita", feature = "tsukihime"))]
pub(crate) fn font() -> Option<ab_glyph::FontArc> {
    use std::io::Read;
    use std::sync::OnceLock;

    const PATH: &str = "app0:/fonts/jinling-bold.ttf";
    const MAX_BYTES: u64 = 24 * 1024 * 1024;
    static LOADED: OnceLock<Option<ab_glyph::FontArc>> = OnceLock::new();
    LOADED.get_or_init(|| {
        let file = match std::fs::File::open(PATH) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(error) => {
                tracing::warn!(%error, "optional Jinling font unavailable; using original fonts");
                return None;
            }
        };
        let result: anyhow::Result<_> = (|| {
            let len = file.metadata()?.len();
            anyhow::ensure!((1..=MAX_BYTES).contains(&len), "invalid font size: {len} bytes");
            let mut file = file;
            let mut bytes = Vec::new();
            bytes.try_reserve_exact(len as usize)?;
            bytes.resize(len as usize, 0);
            file.read_exact(&mut bytes)?;
            let font = ab_glyph::FontArc::try_from_vec(bytes)?;
            tracing::info!(len, "optional Jinling font ready for Simplified Chinese");
            Ok(font)
        })();
        result.map_err(|error| tracing::warn!(%error, "optional Jinling font rejected; using original fonts")).ok()
    }).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_is_only_preferred_for_simplified_chinese() {
        assert!(uses_jinling(2));
        for language in [0, 1, 3, usize::MAX] {
            assert!(!uses_jinling(language));
        }
    }

    #[test]
    fn only_wait_rows_in_the_chinese_half_use_jinling() {
        for row in 0..10 {
            assert_eq!(uses_jinling(wait_row_language(row, 10)), row >= 5);
        }
    }
}
