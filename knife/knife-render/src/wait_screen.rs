//! Scanout geometry uses native display pixels, never the script canvas coordinates.
use super::{RENDER_H, RENDER_W};

pub(super) fn region(
    [width, height]: [u32; 2],
    row: u32,
    rows: u32,
) -> Option<([f32; 4], [f32; 4])> {
    if row >= rows || width == 0 || width > RENDER_W || height == 0 || height % rows != 0 {
        return None;
    }
    // Grow both axes by 25% without allocating a larger atlas. Do the
    // viewport check after scaling so the native blit cannot clip the card.
    let width = width + width / 4;
    let row_height = height / rows;
    if row_height > RENDER_H {
        return None;
    }
    let row_height = row_height + row_height / 4;
    if width > RENDER_W || row_height > RENDER_H {
        return None;
    }
    // Keep the copy on whole pixels, including with odd-sized inputs.
    Some((
        [
            ((RENDER_W - width) / 2) as f32,
            ((RENDER_H - row_height) / 2) as f32,
            width as f32,
            row_height as f32,
        ],
        [
            0.0,
            row as f32 / rows as f32,
            1.0,
            (row + 1) as f32 / rows as f32,
        ],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_screen_copy_is_centered_on_the_native_display_not_the_script_canvas() {
        for row in 0..8 {
            let (rect, uv) = region([448, 704], row, 8).unwrap();
            assert_eq!(rect, [200.0, 215.0, 560.0, 110.0]);
            assert_eq!(uv, [0.0, row as f32 / 8.0, 1.0, (row + 1) as f32 / 8.0]);
        }
    }

    #[test]
    fn wait_screen_rejects_unusable_atlas_geometry() {
        for (size, row, rows) in [
            ([0, 704], 0, 8),
            ([448, 704], 0, 0),
            ([448, 704], 8, 8),
            ([448, 705], 0, 8),
            ([448, 704], 0, 1),
            ([1920, 704], 0, 8),
            ([800, 704], 0, 8),
            ([448, 4000], 0, 8),
        ] {
            assert!(region(size, row, rows).is_none());
        }
    }
}
