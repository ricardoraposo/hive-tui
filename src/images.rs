use image::DynamicImage;
use ratatui_image::picker::{Picker, ProtocolType};
use ratatui_image::protocol::StatefulProtocol;
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::Sender;

pub const MIN_ROWS: u16 = 4;
pub const MAX_ROWS: u16 = 18;
const PENDING_ROWS: u16 = 8;
const KEEP: usize = 32;
const MAX_SIDE: u32 = 1600;

pub enum Slot {
    Loading,
    Ready { proto: Box<StatefulProtocol>, width: u32, height: u32 },
    Failed(String),
}

pub struct Images {
    picker: Option<Picker>,
    pub kind: &'static str,
    slots: HashMap<String, Slot>,
    order: VecDeque<String>,
    pub version: u64,
}

fn name_of(kind: ProtocolType) -> &'static str {
    match kind {
        ProtocolType::Kitty => "kitty",
        ProtocolType::Sixel => "sixel",
        ProtocolType::Iterm2 => "iterm2",
        ProtocolType::Halfblocks => "halfblocks",
    }
}

impl Images {
    pub fn off() -> Self {
        Images { picker: None, kind: "off", slots: HashMap::new(), order: VecDeque::new(), version: 0 }
    }

    pub fn detect() -> Self {
        let wanted = std::env::var("HIVE_TUI_IMAGES").unwrap_or_default().to_lowercase();
        if wanted == "off" || wanted == "none" {
            return Images::off();
        }
        let Ok(mut picker) = Picker::from_query_stdio() else { return Images::off() };
        match wanted.as_str() {
            "kitty" => picker.set_protocol_type(ProtocolType::Kitty),
            "sixel" => picker.set_protocol_type(ProtocolType::Sixel),
            "iterm2" => picker.set_protocol_type(ProtocolType::Iterm2),
            "halfblocks" => picker.set_protocol_type(ProtocolType::Halfblocks),
            _ => {}
        }
        if picker.protocol_type() == ProtocolType::Halfblocks && wanted != "halfblocks" {
            return Images::off();
        }
        let kind = name_of(picker.protocol_type());
        Images { picker: Some(picker), kind, slots: HashMap::new(), order: VecDeque::new(), version: 0 }
    }

    pub fn on(&self) -> bool {
        self.picker.is_some()
    }

    pub fn want(&mut self, path: &str, tx: Option<&Sender<crate::app::Msg>>) {
        if !self.on() || self.slots.contains_key(path) {
            return;
        }
        let Some(tx) = tx.cloned() else { return };
        self.slots.insert(path.to_string(), Slot::Loading);
        let path = path.to_string();
        std::thread::spawn(move || {
            let loaded = image::ImageReader::open(&path)
                .map_err(|e| e.to_string())
                .and_then(|r| r.with_guessed_format().map_err(|e| e.to_string()))
                .and_then(|r| r.decode().map_err(|e| e.to_string()))
                .map(|img| if img.width().max(img.height()) > MAX_SIDE { img.thumbnail(MAX_SIDE, MAX_SIDE) } else { img });
            let _ = tx.send(crate::app::Msg::Image(path, loaded));
        });
    }

    pub fn loaded(&mut self, path: String, result: Result<DynamicImage, String>) {
        let Some(picker) = self.picker.as_ref() else { return };
        let slot = match result {
            Ok(img) => {
                let (width, height) = (img.width(), img.height());
                Slot::Ready { proto: Box::new(picker.new_resize_protocol(img)), width, height }
            }
            Err(e) => Slot::Failed(e),
        };
        self.slots.insert(path.clone(), slot);
        self.order.retain(|p| p != &path);
        self.order.push_back(path);
        while self.order.len() > KEEP {
            if let Some(old) = self.order.pop_front() {
                self.slots.remove(&old);
            }
        }
        self.version += 1;
    }

    pub fn rows_for(&self, path: &str, cols: u16, room: u16) -> u16 {
        let top = MAX_ROWS.min(room).max(MIN_ROWS);
        let Some(picker) = self.picker.as_ref() else { return 1 };
        match self.slots.get(path) {
            Some(Slot::Ready { width, height, .. }) if *width > 0 => {
                let font = picker.font_size();
                let px_w = (cols as u32 * font.width as u32).min(*width);
                let px_h = px_w as u64 * *height as u64 / *width as u64;
                let rows = px_h.div_ceil(font.height.max(1) as u64) as u16;
                rows.clamp(MIN_ROWS, top)
            }
            Some(Slot::Failed(_)) => 1,
            _ => PENDING_ROWS.min(top),
        }
    }

    pub fn failure(&self, path: &str) -> Option<&str> {
        match self.slots.get(path) {
            Some(Slot::Failed(e)) => Some(e.as_str()),
            _ => None,
        }
    }

    pub fn ready_mut(&mut self, path: &str) -> Option<&mut StatefulProtocol> {
        match self.slots.get_mut(path) {
            Some(Slot::Ready { proto, .. }) => Some(proto.as_mut()),
            _ => None,
        }
    }
}
