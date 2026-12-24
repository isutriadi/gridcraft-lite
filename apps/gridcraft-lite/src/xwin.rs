//! X11 window without a toolkit: images, keyboard, and the shared clipboard.
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::ImageOrder;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt, CreateGCAux, CreateWindowAux, EventMask, GetKeyboardMappingReply, ImageFormat, KeyButMask, KeyPressEvent,
    PropMode, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent, SelectionRequestEvent, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::Result;
use crate::appicon::net_wm_icon;
use crate::canvas::{Canvas, R};

/// Longest text taken from another program, in bytes.
const PASTE_LIMIT: u32 = 1024 * 1024;

struct Atoms {
    protocols: Atom,
    delete: Atom,
    utf8: Atom,
    targets: Atom,
    clipboard: Atom,
    incr: Atom,
    slot: Atom,
    title: Atom,
}

pub(crate) struct Window {
    pub conn: RustConnection,
    win: u32,
    gc: u32,
    depth: u8,
    bytes: usize,
    pad: usize,
    swap: bool,
    masks: [u32; 3],
    atoms: Atoms,
    keys: GetKeyboardMappingReply,
    first_key: u8,
    offered: Option<String>,
    title: String,
}

impl Window {
    pub fn new(w: i32, h: i32) -> Result<Self> {
        let (conn, index) = x11rb::connect(None)?;
        let setup = conn.setup();
        let root = setup.roots[index].clone();
        let visual = root.allowed_depths.iter().flat_map(|d| &d.visuals).find(|v| v.visual_id == root.root_visual).ok_or("Unknown X11 visual")?;
        let masks = [visual.red_mask, visual.green_mask, visual.blue_mask];
        let format = setup.pixmap_formats.iter().find(|f| f.depth == root.root_depth).ok_or("Unknown X11 image format")?;
        let bytes = usize::from(format.bits_per_pixel / 8);
        if masks.contains(&0) || !matches!(bytes, 2 | 4) {
            return Err("Use a 16-bit or 24-bit TrueColor X11 display".into());
        }
        let pad = usize::from(format.scanline_pad / 8).max(1);
        let swap = (setup.image_byte_order == ImageOrder::MSB_FIRST) != cfg!(target_endian = "big");
        let first_key = setup.min_keycode;
        let count = setup.max_keycode - first_key + 1;
        let (win, gc) = (conn.generate_id()?, conn.generate_id()?);
        let events = EventMask::EXPOSURE
            | EventMask::KEY_PRESS
            | EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::POINTER_MOTION
            | EventMask::STRUCTURE_NOTIFY;
        let (w, h) = (w.min(i32::from(root.width_in_pixels)), h.min(i32::from(root.height_in_pixels)));
        let aux = CreateWindowAux::new().event_mask(events);
        conn.create_window(root.root_depth, win, root.root, 0, 0, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, root.root_visual, &aux)?
            .check()?;
        let atom = |name: &[u8]| -> Result<Atom> { Ok(conn.intern_atom(false, name)?.reply()?.atom) };
        let atoms = Atoms {
            protocols: atom(b"WM_PROTOCOLS")?,
            delete: atom(b"WM_DELETE_WINDOW")?,
            utf8: atom(b"UTF8_STRING")?,
            targets: atom(b"TARGETS")?,
            clipboard: atom(b"CLIPBOARD")?,
            incr: atom(b"INCR")?,
            slot: atom(b"GRIDCRAFT_PASTE")?,
            title: atom(b"_NET_WM_NAME")?,
        };
        conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, b"ruztpi-gridcraft\0Ruztpi-gridcraft\0")?;
        // The task bar and the window list show this; the menu has the package's icon files.
        conn.change_property32(PropMode::REPLACE, win, atom(b"_NET_WM_ICON")?, AtomEnum::CARDINAL, &net_wm_icon())?;
        conn.change_property32(PropMode::REPLACE, win, atoms.protocols, AtomEnum::ATOM, &[atoms.delete])?;
        conn.create_gc(gc, win, &CreateGCAux::new().graphics_exposures(0))?.check()?;
        let keys = conn.get_keyboard_mapping(first_key, count)?.reply()?;
        Ok(Self { conn, win, gc, depth: root.root_depth, bytes, pad, swap, masks, atoms, keys, first_key, offered: None, title: String::new() })
    }

    pub fn show(&mut self) -> Result<()> {
        self.conn.map_window(self.win)?;
        self.conn.flush()?;
        Ok(())
    }

    pub fn set_title(&mut self, title: &str) -> Result<()> {
        if self.title != title {
            let latin: Vec<u8> = title.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')).collect();
            self.conn.change_property8(PropMode::REPLACE, self.win, AtomEnum::WM_NAME, AtomEnum::STRING, &latin)?;
            self.conn.change_property8(PropMode::REPLACE, self.win, self.atoms.title, self.atoms.utf8, title.as_bytes())?;
            title.clone_into(&mut self.title);
        }
        Ok(())
    }

    pub fn closes(&self, e: &x11rb::protocol::xproto::ClientMessageEvent) -> bool {
        e.type_ == self.atoms.protocols && e.data.as_data32()[0] == self.atoms.delete
    }

    /// Copy one canvas rectangle to the window, in bands that fit an X11 request.
    pub fn put(&self, canvas: &Canvas, r: R) -> Result<()> {
        let r = r.cut(canvas.bounds());
        if r.empty() {
            return Ok(());
        }
        let stride = (r.w as usize * self.bytes).next_multiple_of(self.pad);
        let rows = ((self.conn.maximum_request_bytes().min(1 << 20) - 64) / stride).max(1) as i32;
        let mut data = Vec::with_capacity(stride * rows.min(r.h) as usize);
        let mut y = r.y;
        while y < r.bottom() {
            let h = rows.min(r.bottom() - y);
            data.clear();
            for row in y..y + h {
                let at = (row * canvas.w + r.x) as usize;
                self.pack(&canvas.px[at..at + r.w as usize], &mut data);
                data.resize(stride * (row - y + 1) as usize, 0);
            }
            self.conn.put_image(ImageFormat::Z_PIXMAP, self.win, self.gc, r.w as u16, h as u16, r.x as i16, y as i16, 0, self.depth, &data)?;
            y += h;
        }
        Ok(())
    }

    fn pack(&self, row: &[u32], out: &mut Vec<u8>) {
        match (self.bytes, self.masks) {
            (2, [0xf800, 0x07e0, 0x001f]) => {
                for p in row {
                    let v = ((p >> 8) & 0xf800 | (p >> 5) & 0x07e0 | (p >> 3) & 0x1f) as u16;
                    out.extend_from_slice(&if self.swap { v.swap_bytes() } else { v }.to_ne_bytes());
                }
            }
            (bytes, masks) => {
                for p in row {
                    let v = pixel(masks, *p);
                    if bytes == 2 {
                        let v = v as u16;
                        out.extend_from_slice(&if self.swap { v.swap_bytes() } else { v }.to_ne_bytes());
                    } else {
                        out.extend_from_slice(&if self.swap { v.swap_bytes() } else { v }.to_ne_bytes());
                    }
                }
            }
        }
    }

    pub fn remap(&mut self) -> Result<()> {
        let count = self.conn.setup().max_keycode - self.first_key + 1;
        self.keys = self.conn.get_keyboard_mapping(self.first_key, count)?.reply()?;
        Ok(())
    }

    /// The key's symbol, with Shift, Caps Lock and Num Lock applied, and its unshifted symbol.
    pub fn keysym(&self, key: &KeyPressEvent) -> (u32, u32) {
        let stride = usize::from(self.keys.keysyms_per_keycode);
        let i = usize::from(key.detail.saturating_sub(self.first_key)) * stride;
        let base = self.keys.keysyms.get(i).copied().unwrap_or(0);
        let upper = self.keys.keysyms.get(i + 1).copied().filter(|k| *k != 0 && stride > 1);
        let shift = key.state.contains(KeyButMask::SHIFT);
        let keypad = upper.is_some_and(|k| (0xffaa..=0xffb9).contains(&k));
        let shifted = if keypad {
            shift != key.state.contains(KeyButMask::MOD2)
        } else {
            shift != (key.state.contains(KeyButMask::LOCK) && crate::app::printable(base).is_some_and(char::is_alphabetic))
        };
        let folded = upper.unwrap_or_else(|| crate::app::printable(base).map_or(base, |c| u32::from(c.to_ascii_uppercase())));
        (if shifted { folded } else { base }, base)
    }

    /// Offer `text` to other programs.
    pub fn offer(&mut self, text: String) -> Result<()> {
        self.offered = Some(text);
        self.conn.set_selection_owner(self.win, self.atoms.clipboard, x11rb::CURRENT_TIME)?;
        Ok(())
    }

    /// The text offered to other programs while no other has copied anything.
    pub fn offered(&self) -> Option<&str> {
        self.offered.as_deref()
    }

    pub fn lost_clipboard(&mut self) {
        self.offered = None;
    }

    pub fn ask_clipboard(&self) -> Result<()> {
        self.conn.convert_selection(self.win, self.atoms.clipboard, self.atoms.utf8, self.atoms.slot, x11rb::CURRENT_TIME)?;
        Ok(())
    }

    /// Text another program answered with. `Ok(None)` when it has none.
    pub fn pasted(&self, e: &SelectionNotifyEvent) -> Result<Option<String>> {
        if e.property == x11rb::NONE {
            return Ok(None);
        }
        let reply = self.conn.get_property(true, self.win, self.atoms.slot, AtomEnum::ANY, 0, PASTE_LIMIT / 4)?.reply()?;
        if reply.type_ == self.atoms.incr || reply.bytes_after > 0 {
            return Err("That clipboard text is too long to paste at once".into());
        }
        Ok(Some(String::from_utf8_lossy(&reply.value).into_owned()))
    }

    pub fn answer(&self, e: &SelectionRequestEvent) -> Result<()> {
        // Older clients leave the property unset and expect the target's name.
        let property = if e.property == x11rb::NONE { e.target } else { e.property };
        let mut answered = property;
        match &self.offered {
            Some(_) if e.target == self.atoms.targets => {
                let list = [self.atoms.targets, self.atoms.utf8, AtomEnum::STRING.into()];
                self.conn.change_property32(PropMode::REPLACE, e.requestor, property, AtomEnum::ATOM, &list)?;
            }
            Some(text) if e.target == self.atoms.utf8 => {
                self.conn.change_property8(PropMode::REPLACE, e.requestor, property, self.atoms.utf8, text.as_bytes())?;
            }
            Some(text) if e.target == u32::from(AtomEnum::STRING) => {
                let latin: Vec<u8> = text.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')).collect();
                self.conn.change_property8(PropMode::REPLACE, e.requestor, property, AtomEnum::STRING, &latin)?;
            }
            _ => answered = x11rb::NONE,
        }
        let reply = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: e.time,
            requestor: e.requestor,
            selection: e.selection,
            target: e.target,
            property: answered,
        };
        self.conn.send_event(false, e.requestor, EventMask::NO_EVENT, reply)?;
        Ok(())
    }
}

/// An `0xRRGGBB` color in the screen's own channel layout.
fn pixel(masks: [u32; 3], rgb: u32) -> u32 {
    let mut out = 0;
    for (mask, value) in masks.into_iter().zip([rgb >> 16, rgb >> 8, rgb]) {
        let (shift, bits) = (mask.trailing_zeros(), mask.count_ones());
        out |= if bits >= 8 { (value & 255) << (shift + bits - 8) } else { ((value & 255) >> (8 - bits)) << shift };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::pixel;

    #[test]
    fn colors_follow_the_visual() {
        assert_eq!(pixel([0xff0000, 0xff00, 0xff], 0x12ab7f), 0x12ab7f);
        assert_eq!(pixel([0xff, 0xff00, 0xff0000], 0x12ab7f), 0x7fab12);
        assert_eq!(pixel([0xf800, 0x07e0, 0x001f], 0xffffff), 0xffff);
        assert_eq!(pixel([0x7c00, 0x03e0, 0x001f], 0x00ff00), 0x03e0);
    }
}
