//! The program's icon, drawn here: a sheet with a folded corner and a green table.
const EDGE: u32 = 0xff46_4e5c;
const PAPER: u32 = 0xffff_ffff;
const FOLD: u32 = 0xffd0_d5de;
const HEAD: u32 = 0xff1f_9d55;
const CELL: u32 = 0xffbf_e6cd;
const LINE: u32 = 0xff9a_a5b4;

/// The sizes a task bar and a window list ask for, in the layout of `_NET_WM_ICON`: width,
/// height, then ARGB pixels.
pub(crate) fn net_wm_icon() -> Vec<u32> {
    [16, 32, 48].into_iter().flat_map(|size| [size, size].into_iter().chain(pixels(size))).collect()
}

/// A square icon as ARGB pixels. `size` is a multiple of 16.
fn pixels(size: u32) -> impl Iterator<Item = u32> {
    (0..size * size).map(move |i| pixel(i % size, i / size, size / 16))
}

/// One pixel of an icon whose sixteenths are `u` pixels wide.
fn pixel(x: u32, y: u32, u: u32) -> u32 {
    let (left, right, bottom) = (u, 15 * u, 16 * u);
    let edge = u.div_ceil(2);
    // Pixels past the diagonal of the corner that is folded down.
    let corner = 4 * u;
    let (over, down) = ((x + corner).saturating_sub(right), y);
    if x < left || x >= right || y >= bottom || over > down {
        return 0;
    }
    let folded = x + corner >= right && y < corner;
    let border = x < left + edge || x + edge >= right || y < edge || y + edge >= bottom;
    if border || folded && (over + edge > down || x < right - corner + edge || y + edge >= corner) {
        return EDGE;
    }
    if folded {
        return FOLD;
    }
    // Three columns and three rows below a heading, with room around them.
    let (table, head) = (3 * u..13 * u, 5 * u..7 * u);
    if !table.contains(&x) || !(head.start..14 * u).contains(&y) {
        return PAPER;
    }
    if head.contains(&y) {
        return HEAD;
    }
    let cell = |at: u32, length: u32| at * 3 / length;
    let last = |at: u32, length: u32| cell(at, length) != cell(at + 1, length);
    let (across, below) = (x - table.start, y - head.end);
    if across == 0 || last(across, 10 * u) || last(below, 7 * u) {
        LINE
    } else if cell(across, 10 * u) == 1 && cell(below, 7 * u) == 1 {
        CELL
    } else {
        PAPER
    }
}
