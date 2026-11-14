//! Host-only bridge to the production GXT CPU decoder. No Cargo/SDK dependency.
#[path = "../knife/knife-core/src/format/gxt_decode.rs"]
mod gxt_decode;

/// Caller provides disjoint, valid input/output slices for the stated lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn export_gxt_rgba(
    input: *const u8, len: usize, output: *mut u8, capacity: usize,
) -> i32 {
    if input.is_null() || output.is_null() || len < 64 || len > 16 * 1024 * 1024 {
        return -1;
    }
    std::panic::catch_unwind(|| {
        let data = unsafe { std::slice::from_raw_parts(input, len) };
        let height = u16::from_le_bytes([data[58], data[59]]) as usize;
        match gxt_decode::rgba8_rows(data, 0, height, capacity.min(16 * 1024 * 1024)) {
            Ok((_, _, pixels)) => {
                unsafe { std::ptr::copy_nonoverlapping(pixels.as_ptr(), output, pixels.len()); }
                pixels.len() as i32
            }
            Err(_) => -2,
        }
    }).unwrap_or(-3)
}
