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
    pub fn from_index(index: i32) -> Self {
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

/// Color presets exposed in Horizon's mod config screen for `default_color`.
pub const DEFAULT_COLOR_PALETTE: [u32; 7] = [
    0xFFFF_FFFF, // 0: White (default)
    0xFF55_FFFF, // 1: Aqua / Cyan
    0xFFAA_AAAA, // 2: Light Gray
    0xFF55_FF55, // 3: Green
    0xFFFF_FF55, // 4: Yellow
    0xFFFF_AA00, // 5: Gold
    0xFFFF_55FF, // 6: Light Purple
];

/// Optional extra fallback blacklist for arbitrary/custom item IDs.
/// Common items can be toggled directly in-game under Options -> Mods -> Pick Up Notifier.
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
    // Content & Styling
    pub draw_sprites: bool,
    pub default_color: u32,
    pub ignore_rarity: bool,
    pub show_experience: bool,
    pub show_arrows: bool,
    pub combine_entries: bool,
    pub display_duration: f32,
    // In-Game Blacklist Toggles (persisted automatically by Horizon)
    pub bl_cobblestone: bool,
    pub bl_dirt: bool,
    pub bl_stones: bool,
    pub bl_gravel_sand: bool,
    pub bl_netherrack: bool,
    pub bl_rotten_flesh: bool,
    pub bl_spider_eye: bool,
    pub bl_bone: bool,
    pub bl_string: bool,
    pub bl_wheat_seeds: bool,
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
            draw_sprites: true,
            default_color: DEFAULT_COLOR_PALETTE[0],
            ignore_rarity: false,
            show_experience: true,
            show_arrows: true,
            combine_entries: true,
            display_duration: 5.0,
            bl_cobblestone: false,
            bl_dirt: false,
            bl_stones: false,
            bl_gravel_sand: false,
            bl_netherrack: false,
            bl_rotten_flesh: false,
            bl_spider_eye: false,
            bl_bone: false,
            bl_string: false,
            bl_wheat_seeds: false,
            blacklisted_items: DEFAULT_BLACKLIST.iter().map(|s| (*s).to_string()).collect(),
        }
    }
}

impl Config {
    pub fn from_host(host: &dyn ClientHost) -> Self {
        let corner_idx = host.setting_f64("screen_corner").unwrap_or(3.0).round() as i32;
        let color_idx = host
            .setting_f64("default_color")
            .unwrap_or(0.0)
            .round()
            .clamp(0.0, (DEFAULT_COLOR_PALETTE.len() - 1) as f64) as usize;

        Self {
            screen_corner: ScreenCorner::from_index(corner_idx),
            offset_x: host.setting_f64("offset_x").unwrap_or(0.0) as f32,
            offset_y: host.setting_f64("offset_y").unwrap_or(0.0) as f32,
            scale: host.setting_f64("scale").unwrap_or(1.0).clamp(0.5, 2.0) as f32,
            max_entries: host.setting_f64("max_entries").unwrap_or(12.0).clamp(1.0, 25.0) as usize,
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
            bl_cobblestone: host.setting_bool("bl_cobblestone").unwrap_or(false),
            bl_dirt: host.setting_bool("bl_dirt").unwrap_or(false),
            bl_stones: host.setting_bool("bl_stones").unwrap_or(false),
            bl_gravel_sand: host.setting_bool("bl_gravel_sand").unwrap_or(false),
            bl_netherrack: host.setting_bool("bl_netherrack").unwrap_or(false),
            bl_rotten_flesh: host.setting_bool("bl_rotten_flesh").unwrap_or(false),
            bl_spider_eye: host.setting_bool("bl_spider_eye").unwrap_or(false),
            bl_bone: host.setting_bool("bl_bone").unwrap_or(false),
            bl_string: host.setting_bool("bl_string").unwrap_or(false),
            bl_wheat_seeds: host.setting_bool("bl_wheat_seeds").unwrap_or(false),
            blacklisted_items: DEFAULT_BLACKLIST.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    pub fn is_blacklisted(&self, item_id: &str) -> bool {
        if self.blacklisted_items.iter().any(|b| b == item_id) {
            return true;
        }
        match item_id {
            "minecraft:cobblestone" | "minecraft:cobbled_deepslate" => self.bl_cobblestone,
            "minecraft:dirt" => self.bl_dirt,
            "minecraft:granite" | "minecraft:diorite" | "minecraft:andesite" => self.bl_stones,
            "minecraft:gravel" | "minecraft:sand" | "minecraft:red_sand" => self.bl_gravel_sand,
            "minecraft:netherrack" => self.bl_netherrack,
            "minecraft:rotten_flesh" => self.bl_rotten_flesh,
            "minecraft:spider_eye" => self.bl_spider_eye,
            "minecraft:bone" => self.bl_bone,
            "minecraft:string" => self.bl_string,
            "minecraft:wheat_seeds" => self.bl_wheat_seeds,
            _ => false,
        }
    }

    pub fn display_ticks(&self) -> u64 {
        (self.display_duration * 20.0).round().max(20.0) as u64
    }
}