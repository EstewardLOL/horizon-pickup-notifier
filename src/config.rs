use mod_api::ClientHost;

/// Which corner of the screen the notification list anchors to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl ScreenCorner {
    pub fn from_index(index: u32) -> Self {
        match index {
            0 => Self::TopLeft,
            1 => Self::TopRight,
            2 => Self::BottomLeft,
            _ => Self::BottomRight,
        }
    }

    pub fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight)
    }

    pub fn is_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }
}

/// Option labels for the `Position` choice button.
pub const CORNER_LABELS: [&str; 4] = ["Top Left", "Top Right", "Bottom Left", "Bottom Right"];

/// Option labels for the `Text Color` choice button.
pub const COLOR_LABELS: [&str; 7] = [
    "White", "Aqua", "Gray", "Green", "Yellow", "Gold", "Purple",
];

/// ARGB values matching `COLOR_LABELS`.
pub const DEFAULT_COLOR_PALETTE: [u32; 7] = [
    0xFFFF_FFFF, // 0: White (default)
    0xFF55_FFFF, // 1: Aqua / Cyan
    0xFFAA_AAAA, // 2: Gray
    0xFF55_FF55, // 3: Green
    0xFFFF_FF55, // 4: Yellow
    0xFFFF_AA00, // 5: Gold
    0xFFFF_55FF, // 6: Purple
];

/// Optional compiled-in fallback blacklist for item IDs.
/// Persistent custom blacklist entries are managed in-game via `/pickupnotifier` (`/pun`)
/// and saved to `horizon-mod-data/pickup_notifier/blacklist.txt`.
pub const DEFAULT_BLACKLIST: &[&str] = &[
    // "minecraft:poisonous_potato",
];

#[derive(Clone, Debug)]
pub struct Config {
    // Display & Position
    pub screen_corner: ScreenCorner,
    pub offset_x: f32,
    pub offset_y: f32,
    pub scale: f32,
    pub max_entries: usize,
    // Background
    pub draw_background: bool,
    pub background_opacity: f32,
    // Content & Styling
    pub draw_sprites: bool,
    pub default_color: u32,
    pub ignore_rarity: bool,
    pub show_experience: bool,
    pub show_arrows: bool,
    pub combine_entries: bool,
    pub display_duration: f32,
    // Optional compiled-in fallback list
    pub blacklisted_items: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            screen_corner: ScreenCorner::BottomRight,
            offset_x: 0.0,
            offset_y: 0.0,
            scale: 1.0,
            max_entries: 12,
            draw_background: false,
            background_opacity: 0.5,
            draw_sprites: true,
            default_color: DEFAULT_COLOR_PALETTE[0],
            ignore_rarity: false,
            show_experience: true,
            show_arrows: true,
            combine_entries: true,
            display_duration: 5.0,
            blacklisted_items: DEFAULT_BLACKLIST.iter().map(|s| (*s).to_string()).collect(),
        }
    }
}

impl Config {
    pub fn from_host(host: &dyn ClientHost) -> Self {
        let corner_idx = host.setting_choice("screen_corner").unwrap_or(3);
        let color_idx = host
            .setting_choice("default_color")
            .unwrap_or(0)
            .min((DEFAULT_COLOR_PALETTE.len() - 1) as u32) as usize;

        Self {
            screen_corner: ScreenCorner::from_index(corner_idx),
            offset_x: host.setting_f64("offset_x").unwrap_or(0.0) as f32,
            offset_y: host.setting_f64("offset_y").unwrap_or(0.0) as f32,
            scale: host.setting_f64("scale").unwrap_or(1.0).clamp(0.5, 2.0) as f32,
            max_entries: host.setting_f64("max_entries").unwrap_or(12.0).clamp(1.0, 25.0) as usize,
            draw_background: host.setting_bool("draw_background").unwrap_or(false),
            background_opacity: host
                .setting_f64("background_opacity")
                .unwrap_or(0.5)
                .clamp(0.0, 1.0) as f32,
            draw_sprites: host.setting_bool("draw_sprites").unwrap_or(true),
            default_color: DEFAULT_COLOR_PALETTE[color_idx],
            ignore_rarity: host.setting_bool("ignore_rarity").unwrap_or(false),
            show_experience: host.setting_bool("show_experience").unwrap_or(true),
            show_arrows: host.setting_bool("show_arrows").unwrap_or(true),
            combine_entries: host.setting_bool("combine_entries").unwrap_or(true),
            display_duration: host
                .setting_f64("display_duration")
                .unwrap_or(5.0)
                .clamp(1.0, 15.0) as f32,
            blacklisted_items: DEFAULT_BLACKLIST.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    pub fn is_default_blacklisted(&self, item_id: &str) -> bool {
        self.blacklisted_items.iter().any(|b| b == item_id)
    }

    pub fn display_ticks(&self) -> u64 {
        (self.display_duration * 20.0).round().max(20.0) as u64
    }
}