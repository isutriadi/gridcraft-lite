//! The program's icon, drawn in `assets/ruztpi-gridcraft.svg` in the style of the other Ruztpi
//! programs. Its pixels are stored as they are sent, so no image is decoded at start.

/// The sizes a task bar and a window list ask for, in the layout of `_NET_WM_ICON`: width,
/// height, then ARGB pixels.
pub(crate) fn net_wm_icon() -> Vec<u32> {
    let images: [(u32, &[u8]); 3] = [
        (16, include_bytes!("../assets/icon-16.argb")),
        (32, include_bytes!("../assets/icon-32.argb")),
        (48, include_bytes!("../assets/icon-48.argb")),
    ];
    let mut out = Vec::new();
    for (size, bytes) in images {
        out.extend([size, size]);
        out.extend(bytes.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)));
    }
    out
}
