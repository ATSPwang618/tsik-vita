//! Scanout geometry in native display pixels, never script coordinates.
use super::{RENDER_H, RENDER_W};

pub(super) const COLUMNS: u32 = 2;

pub(super) fn region(
    [width, height]: [u32; 2],
    index: u32,
    count: u32,
) -> Option<([f32; 4], [f32; 4])> {
    if index >= count || width == 0 || height == 0 {
        return None;
    }
    let rows = count.div_ceil(COLUMNS);
    if width % COLUMNS != 0 || height % rows != 0 {
        return None;
    }
    let w = width / COLUMNS;
    let h = height / rows;
    if w > RENDER_W || h > RENDER_H {
        return None;
    }
    let col = index % COLUMNS;
    let row = index / COLUMNS;
    Some((
        [
            ((RENDER_W - w) / 2) as f32,
            ((RENDER_H - h) / 2) as f32,
            w as f32,
            h as f32,
        ],
        [
            col as f32 / COLUMNS as f32,
            row as f32 / rows as f32,
            (col + 1) as f32 / COLUMNS as f32,
            (row + 1) as f32 / rows as f32,
        ],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_dialog_uses_native_size_and_two_atlas_columns() {
        for row in 0..10 {
            let (rect, uv) = region([824, 1040], row, 10).unwrap();
            assert_eq!(rect, [274.0, 166.0, 412.0, 208.0]);
            let x = (row % 2) as f32 / 2.0;
            assert_eq!(
                uv,
                [
                    x,
                    (row / 2) as f32 / 5.0,
                    x + 0.5,
                    (row / 2 + 1) as f32 / 5.0
                ]
            );
        }
    }

    #[test]
    fn wait_screen_rejects_unusable_atlas_geometry() {
        for (size, row, count) in [
            ([0, 1040], 0, 10),
            ([824, 1040], 0, 0),
            ([824, 1040], 10, 10),
            ([825, 1040], 0, 10),
            ([824, 1041], 0, 10),
            ([1922, 1040], 0, 10),
            ([824, 2705], 0, 10),
        ] {
            assert!(region(size, row, count).is_none());
        }
    }
}
