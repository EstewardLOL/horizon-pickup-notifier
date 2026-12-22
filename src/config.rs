//! Pure, game-independent configuration for Pick Up Notifier.
//!
//! Serializes to and parses from TOML without external crates so WASM builds
//! stay minimal, deterministic, and independent of third-party lockfile drift.

/// Default config filename inside Horizon's `config/` directory.
/// Matches Horizon's `<mod_id>-<kind>.toml` convention for `ConfigKind::Client`.
pub const CONFIG_FILE_NAME: &str = "pickup_notifier-client.toml";

/// Minimum allowed HUD scale multiplier.
pub const MIN_SCALE: f32 = 0.5;
/// Maximum allowed HUD scale multiplier.
pub const MAX_SCALE: f32 = 3.0;
/// Minimum allowed icon size in GUI pixels (before HUD scale).
pub const MIN_ICON_SIZE: f32 = 8.0;
/// Maximum allowed icon size in GUI pixels (before HUD scale).
pub const MAX_ICON_SIZE: f32 = 24.0;
/// Minimum allowed max visible notification count.
pub const MIN_MAX_ENTRIES: usize = 1;
/// Maximum allowed max visible notification count.
pub const MAX_MAX_ENTRIES: usize = 30;
/// Maximum allowed display duration in seconds.
pub const MAX_DISPLAY_SECS: f32 = 30.0;
/// Maximum allowed fade-out duration in seconds.
pub const MAX_FADE_SECS: f32 = 10.0;
/// Maximum allowed slide animation duration in seconds.
pub const MAX_MOVE_SECS: f32 = 2.0;
/// Minimum fraction of screen height allowed for the notification stack.
pub const MIN_MAX_HEIGHT_RATIO: f32 = 0.1;
/// Maximum fraction of screen height allowed for the notification stack.
pub const MAX_MAX_HEIGHT_RATIO: f32 = 1.0;

/// Screen corner to anchor the notification stack to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Anchor {
    /// Canonical TOML string value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TopLeft => "top_left",
            Self::TopRight => "top_right",
            Self::BottomLeft => "bottom_left",
            Self::BottomRight => "bottom_right",
        }
    }

    /// Parse a corner name (case-insensitive, `-` and `_` interchangeable).
    pub fn parse(raw: &str) -> Option<Self> {
        let normalized = raw.trim().to_ascii_lowercase().replace('-', "_");
        match normalized.as_str() {
            "top_left" | "tl" => Some(Self::TopLeft),
            "top_right" | "tr" => Some(Self::TopRight),
            "bottom_left" | "bl" => Some(Self::BottomLeft),
            "bottom_right" | "br" => Some(Self::BottomRight),
            _ => None,
        }
    }

    /// Whether this anchor aligns entries to the right edge of the screen.
    pub fn is_right(self) -> bool {
        matches!(self, Self::TopRight | Self::BottomRight)
    }

    /// Whether this anchor aligns entries to the bottom edge of the screen.
    pub fn is_bottom(self) -> bool {
        matches!(self, Self::BottomLeft | Self::BottomRight)
    }
}

/// Background style behind each notification row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryBackground {
    /// Clean floating text and icons with no backdrop (default Pick Up Notifier look).
    None,
    /// Translucent dark chat-style box behind each row.
    Chat,
    /// Translucent dark box with a thin rarity/XP colored edge stripe.
    Pill,
}

impl EntryBackground {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Chat => "chat",
            Self::Pill => "pill",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "none" | "off" => Some(Self::None),
            "chat" | "box" => Some(Self::Chat),
            "pill" | "accent" => Some(Self::Pill),
            _ => None,
        }
    }
}

/// How picked-up stack counts are displayed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayAmount {
    /// Hide numeric counts.
    Off,
    /// Render counts inline with the label (e.g. `3x Chest`).
    Text,
}

impl DisplayAmount {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Text => "text",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "false" => Some(Self::Off),
            "text" | "true" => Some(Self::Text),
            _ => None,
        }
    }
}

/// User-configurable options for Pick Up Notifier (modeled after Fuzs's layout).
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    // [behavior]
    /// Merge repeated pickups of the same item/type into one entry and refresh its timer.
    pub combine_entries: bool,
    /// Format XP pickups as `+12 XP` instead of `12x Experience`.
    pub add_experience_values: bool,
    /// Reserved for hiding notifications while in Creative mode (requires client game-mode API).
    pub disable_in_creative: bool,
    /// Seconds each entry stays fully visible before exiting.
    pub display_time_secs: f32,
    /// Seconds each entry takes to exit (fade and/or slide out).
    pub fade_duration_secs: f32,
    /// Seconds an entry takes to slide in from the anchored screen edge.
    pub move_duration_secs: f32,
    /// Slide entries off-screen toward the anchored edge when exiting.
    pub move_out_of_screen: bool,
    /// Smoothly fade entry opacity when exiting.
    pub fade_away: bool,
    /// Maximum number of visible entries kept on screen at once (1..=30).
    pub max_entries: usize,
    /// Maximum fraction of GUI height the notification stack may occupy (0.1..=1.0).
    pub max_height_ratio: f32,
    /// Automatically hide the list when the F3 debug overlay takes the same corner.
    pub hide_under_debug: bool,

    // [display]
    /// Screen corner where notifications stack.
    pub anchor: Anchor,
    /// Horizontal margin in GUI pixels from the anchored edge.
    pub offset_x: i32,
    /// Vertical margin in GUI pixels from the anchored edge.
    pub offset_y: i32,
    /// Scale multiplier applied to the notification list (0.5..=3.0).
    pub scale: f32,
    /// Extra vertical gap in GUI pixels between rows.
    pub row_spacing: i32,
    /// Draw item/arrow/XP icons next to labels.
    pub draw_icons: bool,
    /// Icon size in GUI pixels before scaling (8..=24).
    pub icon_size: f32,
    /// Show the item/entity name in the notification row.
    pub display_item_name: bool,
    /// Whether to display pickup counts (`"text"` or `"off"`).
    pub display_amount: DisplayAmount,
    /// Show count even for single-item pickups (e.g. `1x Diamond` vs `Diamond`).
    pub display_single_count: bool,
    /// Put count before the name (`3x Chest`) when `true`, or after (`Chest x3`) when `false`.
    pub amount_prefix: bool,

    // [appearance]
    /// Background style behind each entry (`"none"`, `"chat"`, or `"pill"`).
    pub entry_background: EntryBackground,
    /// Opacity of `"chat"` / `"pill"` backgrounds (0.0..=1.0).
    pub background_opacity: f32,
    /// Draw vanilla drop shadow behind entry text.
    pub text_shadow: bool,
    /// Default RGB color for Common items and when `ignore_rarity = true`.
    pub default_color_rgb: u32,
    /// Ignore item rarity colors and always use `default_color`.
    pub ignore_rarity: bool,
    /// RGB text/orb color for XP notifications.
    pub xp_color_rgb: u32,

    // [filters]
    /// Show picked-up items.
    pub show_items: bool,
    /// Show picked-up experience (XP) orbs.
    pub show_xp: bool,
    /// Show recovered arrows/tridents.
    pub show_arrows: bool,
    /// Item IDs to suppress (e.g. `["minecraft:cobblestone", "dirt"]`).
    pub ignore_items: Vec<String>,
    /// Optional whitelist: when non-empty, only listed item IDs are shown.
    pub allow_items: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            combine_entries: true,
            add_experience_values: true,
            disable_in_creative: false,
            display_time_secs: 4.0,
            fade_duration_secs: 0.5,
            move_duration_secs: 0.2,
            move_out_of_screen: true,
            fade_away: true,
            max_entries: 10,
            max_height_ratio: 0.45,
            hide_under_debug: true,

            anchor: Anchor::BottomRight,
            offset_x: 8,
            offset_y: 20,
            scale: 1.0,
            row_spacing: 2,
            draw_icons: true,
            icon_size: 12.0,
            display_item_name: true,
            display_amount: DisplayAmount::Text,
            display_single_count: true,
            amount_prefix: true,

            entry_background: EntryBackground::None,
            background_opacity: 0.45,
            text_shadow: true,
            default_color_rgb: 0xFFFFFF,
            ignore_rarity: false,
            xp_color_rgb: 0x80FF20,

            show_items: true,
            show_xp: true,
            show_arrows: true,
            ignore_items: Vec::new(),
            allow_items: Vec::new(),
        }
    }
}

/// Outcome of parsing a TOML config string.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigLoadResult {
    pub config: Config,
    pub warnings: Vec<String>,
}

impl Config {
    /// Default TOML text written when the config file does not exist yet.
    pub fn default_toml() -> String {
        Self::default().to_toml()
    }

    /// Return a copy with numeric values clamped and filter IDs normalized.
    pub fn normalized(&self) -> Self {
        let def = Self::default();
        let clamp_f = |v: f32, min: f32, max: f32, fallback: f32| {
            if v.is_finite() {
                v.clamp(min, max)
            } else {
                fallback
            }
        };

        Self {
            combine_entries: self.combine_entries,
            add_experience_values: self.add_experience_values,
            disable_in_creative: self.disable_in_creative,
            display_time_secs: clamp_f(
                self.display_time_secs,
                0.0,
                MAX_DISPLAY_SECS,
                def.display_time_secs,
            ),
            fade_duration_secs: clamp_f(
                self.fade_duration_secs,
                0.0,
                MAX_FADE_SECS,
                def.fade_duration_secs,
            ),
            move_duration_secs: clamp_f(
                self.move_duration_secs,
                0.0,
                MAX_MOVE_SECS,
                def.move_duration_secs,
            ),
            move_out_of_screen: self.move_out_of_screen,
            fade_away: self.fade_away,
            max_entries: self.max_entries.clamp(MIN_MAX_ENTRIES, MAX_MAX_ENTRIES),
            max_height_ratio: clamp_f(
                self.max_height_ratio,
                MIN_MAX_HEIGHT_RATIO,
                MAX_MAX_HEIGHT_RATIO,
                def.max_height_ratio,
            ),
            hide_under_debug: self.hide_under_debug,

            anchor: self.anchor,
            offset_x: self.offset_x.clamp(-1000, 1000),
            offset_y: self.offset_y.clamp(-1000, 1000),
            scale: clamp_f(self.scale, MIN_SCALE, MAX_SCALE, def.scale),
            row_spacing: self.row_spacing.clamp(0, 24),
            draw_icons: self.draw_icons,
            icon_size: clamp_f(self.icon_size, MIN_ICON_SIZE, MAX_ICON_SIZE, def.icon_size),
            display_item_name: self.display_item_name,
            display_amount: self.display_amount,
            display_single_count: self.display_single_count,
            amount_prefix: self.amount_prefix,

            entry_background: self.entry_background,
            background_opacity: clamp_f(self.background_opacity, 0.0, 1.0, def.background_opacity),
            text_shadow: self.text_shadow,
            default_color_rgb: self.default_color_rgb & 0x00FF_FFFF,
            ignore_rarity: self.ignore_rarity,
            xp_color_rgb: self.xp_color_rgb & 0x00FF_FFFF,

            show_items: self.show_items,
            show_xp: self.show_xp,
            show_arrows: self.show_arrows,
            ignore_items: normalize_id_list(&self.ignore_items),
            allow_items: normalize_id_list(&self.allow_items),
        }
    }

    /// Returns `true` if `item_id` is allowed through `allow_items` and not in `ignore_items`.
    pub fn is_item_allowed(&self, item_id: &str) -> bool {
        let target = normalize_item_id(item_id);
        if target.is_empty() {
            return true;
        }
        if !self.allow_items.is_empty()
            && !self
                .allow_items
                .iter()
                .any(|entry| normalize_item_id(entry) == target)
        {
            return false;
        }
        !self
            .ignore_items
            .iter()
            .any(|entry| normalize_item_id(entry) == target)
    }

    /// Serialize this config into commented TOML matching Pick Up Notifier's sections.
    pub fn to_toml(&self) -> String {
        let cfg = self.normalized();
        let mut out = String::new();
        out.push_str("# Pick Up Notifier configuration (config/pickup_notifier-client.toml)\n\n");

        out.push_str("[behavior]\n");
        out.push_str(&format!("combine_entries = {}\n", cfg.combine_entries));
        out.push_str(&format!(
            "add_experience_values = {}\n",
            cfg.add_experience_values
        ));
        out.push_str("# Reserved until Horizon exposes client game-mode reads in WASM\n");
        out.push_str(&format!(
            "disable_in_creative = {}\n",
            cfg.disable_in_creative
        ));
        out.push_str(&format!("display_time_secs = {:.2}\n", cfg.display_time_secs));
        out.push_str(&format!(
            "fade_duration_secs = {:.2}\n",
            cfg.fade_duration_secs
        ));
        out.push_str(&format!(
            "move_duration_secs = {:.2}\n",
            cfg.move_duration_secs
        ));
        out.push_str(&format!(
            "move_out_of_screen = {}\n",
            cfg.move_out_of_screen
        ));
        out.push_str(&format!("fade_away = {}\n", cfg.fade_away));
        out.push_str(&format!("max_entries = {}\n", cfg.max_entries));
        out.push_str(&format!("max_height_ratio = {:.2}\n", cfg.max_height_ratio));
        out.push_str(&format!("hide_under_debug = {}\n\n", cfg.hide_under_debug));

        out.push_str("[display]\n");
        out.push_str("# top_left | top_right | bottom_left | bottom_right\n");
        out.push_str(&format!("anchor = \"{}\"\n", cfg.anchor.as_str()));
        out.push_str(&format!("offset_x = {}\n", cfg.offset_x));
        out.push_str(&format!("offset_y = {}\n", cfg.offset_y));
        out.push_str(&format!("scale = {:.2}\n", cfg.scale));
        out.push_str(&format!("row_spacing = {}\n", cfg.row_spacing));
        out.push_str(&format!("draw_icons = {}\n", cfg.draw_icons));
        out.push_str(&format!("icon_size = {:.1}\n", cfg.icon_size));
        out.push_str(&format!("display_item_name = {}\n", cfg.display_item_name));
        out.push_str("# text | off\n");
        out.push_str(&format!(
            "display_amount = \"{}\"\n",
            cfg.display_amount.as_str()
        ));
        out.push_str(&format!(
            "display_single_count = {}\n",
            cfg.display_single_count
        ));
        out.push_str(&format!("amount_prefix = {}\n\n", cfg.amount_prefix));

        out.push_str("[appearance]\n");
        out.push_str("# none | chat | pill\n");
        out.push_str(&format!(
            "entry_background = \"{}\"\n",
            cfg.entry_background.as_str()
        ));
        out.push_str(&format!(
            "background_opacity = {:.2}\n",
            cfg.background_opacity
        ));
        out.push_str(&format!("text_shadow = {}\n", cfg.text_shadow));
        out.push_str("# Minecraft color name (e.g. \"WHITE\", \"AQUA\") or hex (\"#FFFFFF\")\n");
        out.push_str(&format!(
            "default_color = \"{}\"\n",
            format_color(cfg.default_color_rgb)
        ));
        out.push_str(&format!("ignore_rarity = {}\n", cfg.ignore_rarity));
        out.push_str(&format!(
            "xp_color = \"{}\"\n\n",
            format_color(cfg.xp_color_rgb)
        ));

        out.push_str("[filters]\n");
        out.push_str(&format!("show_items = {}\n", cfg.show_items));
        out.push_str(&format!("show_xp = {}\n", cfg.show_xp));
        out.push_str(&format!("show_arrows = {}\n", cfg.show_arrows));
        out.push_str(&format!(
            "ignore_items = {}\n",
            format_toml_string_array(&cfg.ignore_items)
        ));
        out.push_str("# If non-empty, only listed item IDs are shown\n");
        out.push_str(&format!(
            "allow_items = {}\n",
            format_toml_string_array(&cfg.allow_items)
        ));
        out
    }

    /// Parse TOML text into a [`Config`], keeping defaults for missing or invalid keys.
    pub fn from_toml(input: &str) -> ConfigLoadResult {
        let mut config = Self::default();
        let mut warnings = Vec::new();
        let statements = collect_toml_statements(input);

        for (line_no, statement) in statements {
            let Some((raw_key, raw_val)) = statement.split_once('=') else {
                warnings.push(format!("line {line_no}: expected `key = value`"));
                continue;
            };
            let key = raw_key.trim();
            let val = raw_val.trim();

            match key {
                "combine_entries" | "merge_pickups" => match parse_bool(val) {
                    Some(v) => config.combine_entries = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "add_experience_values" => match parse_bool(val) {
                    Some(v) => config.add_experience_values = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "disable_in_creative" => match parse_bool(val) {
                    Some(v) => config.disable_in_creative = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "display_time_secs" | "display_duration_secs" => match parse_non_neg_f32(val) {
                    Some(v) => config.display_time_secs = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "fade_duration_secs" => match parse_non_neg_f32(val) {
                    Some(v) => config.fade_duration_secs = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "move_duration_secs" => match parse_non_neg_f32(val) {
                    Some(v) => config.move_duration_secs = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "move_out_of_screen" => match parse_bool(val) {
                    Some(v) => config.move_out_of_screen = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "fade_away" => match parse_bool(val) {
                    Some(v) => config.fade_away = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "max_entries" => match val.replace('_', "").parse::<usize>() {
                    Ok(v) => config.max_entries = v,
                    Err(_) => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "max_height_ratio" => match parse_non_neg_f32(val) {
                    Some(v) => config.max_height_ratio = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "hide_under_debug" => match parse_bool(val) {
                    Some(v) => config.hide_under_debug = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "anchor" | "screen_corner" => {
                    match parse_toml_string(val).and_then(|s| Anchor::parse(&s)) {
                        Some(anchor) => config.anchor = anchor,
                        None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                    }
                }
                "offset_x" => match val.replace('_', "").parse::<i32>() {
                    Ok(v) => config.offset_x = v,
                    Err(_) => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "offset_y" => match val.replace('_', "").parse::<i32>() {
                    Ok(v) => config.offset_y = v,
                    Err(_) => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "scale" => match val.replace('_', "").parse::<f32>() {
                    Ok(v) if v.is_finite() => config.scale = v,
                    _ => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "row_spacing" => match val.replace('_', "").parse::<i32>() {
                    Ok(v) => config.row_spacing = v,
                    Err(_) => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "draw_icons" | "show_icons" | "draw_sprites" => match parse_bool(val) {
                    Some(v) => config.draw_icons = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "icon_size" => match parse_non_neg_f32(val) {
                    Some(v) => config.icon_size = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "display_item_name" => match parse_bool(val) {
                    Some(v) => config.display_item_name = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "display_amount" => {
                    match parse_toml_string(val).and_then(|s| DisplayAmount::parse(&s)) {
                        Some(mode) => config.display_amount = mode,
                        None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                    }
                }
                "display_single_count" => match parse_bool(val) {
                    Some(v) => config.display_single_count = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "amount_prefix" => match parse_bool(val) {
                    Some(v) => config.amount_prefix = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "entry_background" => {
                    match parse_toml_string(val).and_then(|s| EntryBackground::parse(&s)) {
                        Some(bg) => config.entry_background = bg,
                        None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                    }
                }
                "show_background" => match parse_bool(val) {
                    Some(true) => config.entry_background = EntryBackground::Pill,
                    Some(false) => config.entry_background = EntryBackground::None,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "background_opacity" => match parse_non_neg_f32(val) {
                    Some(v) => config.background_opacity = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "text_shadow" => match parse_bool(val) {
                    Some(v) => config.text_shadow = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "default_color" => {
                    match parse_toml_string(val).and_then(|s| parse_color(&s)) {
                        Some(rgb) => config.default_color_rgb = rgb,
                        None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                    }
                }
                "ignore_rarity" => match parse_bool(val) {
                    Some(v) => config.ignore_rarity = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "xp_color" => match parse_toml_string(val).and_then(|s| parse_color(&s)) {
                    Some(rgb) => config.xp_color_rgb = rgb,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "show_items" => match parse_bool(val) {
                    Some(v) => config.show_items = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "show_xp" => match parse_bool(val) {
                    Some(v) => config.show_xp = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "show_arrows" => match parse_bool(val) {
                    Some(v) => config.show_arrows = v,
                    None => warnings.push(format!("line {line_no}: invalid {key} `{val}`")),
                },
                "ignore_items" => match parse_string_array(val) {
                    Ok(items) => config.ignore_items = items,
                    Err(err) => {
                        warnings.push(format!("line {line_no}: invalid ignore_items ({err})"))
                    }
                },
                "allow_items" => match parse_string_array(val) {
                    Ok(items) => config.allow_items = items,
                    Err(err) => {
                        warnings.push(format!("line {line_no}: invalid allow_items ({err})"))
                    }
                },
                other => warnings.push(format!("line {line_no}: unknown key `{other}`")),
            }
        }

        ConfigLoadResult {
            config: config.normalized(),
            warnings,
        }
    }
}

/// Normalize an item ID to lowercase `namespace:path`, defaulting to `minecraft:`.
pub fn normalize_item_id(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.contains(':') {
        trimmed
    } else {
        format!("minecraft:{trimmed}")
    }
}

/// Parse a Minecraft chat color name or `#RRGGBB` / `0xRRGGBB` hex string.
pub fn parse_color(raw: &str) -> Option<u32> {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix('#') {
        return (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| u32::from_str_radix(hex, 16).ok())
            .flatten();
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| u32::from_str_radix(hex, 16).ok())
            .flatten();
    }
    match s.to_ascii_uppercase().replace('-', "_").as_str() {
        "BLACK" => Some(0x000000),
        "DARK_BLUE" => Some(0x0000AA),
        "DARK_GREEN" => Some(0x00AA00),
        "DARK_AQUA" => Some(0x00AAAA),
        "DARK_RED" => Some(0xAA0000),
        "DARK_PURPLE" => Some(0xAA00AA),
        "GOLD" => Some(0xFFAA00),
        "GRAY" | "GREY" => Some(0xAAAAAA),
        "DARK_GRAY" | "DARK_GREY" => Some(0x555555),
        "BLUE" => Some(0x5555FF),
        "GREEN" => Some(0x55FF55),
        "AQUA" => Some(0x55FFFF),
        "RED" => Some(0xFF5555),
        "LIGHT_PURPLE" => Some(0xFF55FF),
        "YELLOW" => Some(0xFFFF55),
        "WHITE" => Some(0xFFFFFF),
        _ => None,
    }
}

/// Format an RGB value as a known Minecraft color name or `#RRGGBB`.
pub fn format_color(rgb: u32) -> String {
    match rgb & 0x00FF_FFFF {
        0x000000 => "BLACK".to_string(),
        0x0000AA => "DARK_BLUE".to_string(),
        0x00AA00 => "DARK_GREEN".to_string(),
        0x00AAAA => "DARK_AQUA".to_string(),
        0xAA0000 => "DARK_RED".to_string(),
        0xAA00AA => "DARK_PURPLE".to_string(),
        0xFFAA00 => "GOLD".to_string(),
        0xAAAAAA => "GRAY".to_string(),
        0x555555 => "DARK_GRAY".to_string(),
        0x5555FF => "BLUE".to_string(),
        0x55FF55 => "GREEN".to_string(),
        0x55FFFF => "AQUA".to_string(),
        0xFF5555 => "RED".to_string(),
        0xFF55FF => "LIGHT_PURPLE".to_string(),
        0xFFFF55 => "YELLOW".to_string(),
        0xFFFFFF => "WHITE".to_string(),
        other => format!("#{other:06X}"),
    }
}

fn normalize_id_list(raw: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(raw.len());
    for entry in raw {
        let id = normalize_item_id(entry);
        if !id.is_empty() && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

fn format_toml_string_array(items: &[String]) -> String {
    if items.is_empty() {
        return "[]".to_string();
    }
    let escaped: Vec<String> = items
        .iter()
        .map(|id| format!("\"{}\"", escape_toml_string(id)))
        .collect();
    format!("[{}]", escaped.join(", "))
}

fn parse_bool(raw: &str) -> Option<bool> {
    match raw {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn parse_non_neg_f32(raw: &str) -> Option<f32> {
    let v = raw.replace('_', "").parse::<f32>().ok()?;
    (v.is_finite() && v >= 0.0).then_some(v)
}

fn escape_toml_string(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn parse_toml_string(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    if bytes.len() < 2 {
        return None;
    }
    let quote = bytes[0];
    if (quote != b'"' && quote != b'\'') || bytes[bytes.len() - 1] != quote {
        return None;
    }
    let inner = &raw[1..raw.len() - 1];
    if quote == b'\'' {
        return Some(inner.to_string());
    }

    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => return None,
            }
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

fn parse_string_array(raw: &str) -> Result<Vec<String>, &'static str> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('[') || !trimmed.ends_with(']') {
        return Err("expected `[` ... `]`");
    }
    let inner = trimmed[1..trimmed.len() - 1].trim();
    if inner.is_empty() {
        return Ok(Vec::new());
    }

    let mut items = Vec::new();
    let mut start = 0usize;
    let mut in_quote: Option<char> = None;
    let mut escaped = false;

    for (idx, ch) in inner.char_indices() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' && q == '"' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
        } else if ch == ',' {
            let segment = inner[start..idx].trim();
            if !segment.is_empty() {
                let parsed = parse_toml_string(segment).ok_or("expected quoted item ID")?;
                items.push(parsed);
            }
            start = idx + 1;
        }
    }
    if in_quote.is_some() {
        return Err("unterminated string");
    }
    let tail = inner[start..].trim();
    if !tail.is_empty() {
        let parsed = parse_toml_string(tail).ok_or("expected quoted item ID")?;
        items.push(parsed);
    }
    Ok(items)
}

/// Strip `#` comments outside quoted strings.
fn strip_inline_comment(line: &str) -> &str {
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' && q == '"' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
        } else if ch == '#' {
            return &line[..idx];
        }
    }
    line
}

/// Join multi-line `[...]` array assignments into single logical statements.
fn collect_toml_statements(input: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut pending: Option<(usize, String)> = None;
    let mut bracket_depth: i32 = 0;

    for (idx, raw_line) in input.lines().enumerate() {
        let line_no = idx + 1;
        let clean = strip_inline_comment(raw_line).trim();
        if clean.is_empty() {
            continue;
        }
        if pending.is_none() && clean.starts_with('[') && clean.ends_with(']') {
            continue;
        }

        bracket_depth += bracket_delta(clean);
        if let Some((start_line, mut buf)) = pending.take() {
            buf.push(' ');
            buf.push_str(clean);
            if bracket_depth <= 0 {
                bracket_depth = 0;
                out.push((start_line, buf));
            } else {
                pending = Some((start_line, buf));
            }
        } else if bracket_depth > 0 {
            pending = Some((line_no, clean.to_string()));
        } else {
            bracket_depth = 0;
            out.push((line_no, clean.to_string()));
        }
    }

    if let Some((start_line, buf)) = pending {
        out.push((start_line, buf));
    }
    out
}

fn bracket_delta(segment: &str) -> i32 {
    let mut delta = 0i32;
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    for ch in segment.chars() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' && q == '"' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
        } else if ch == '[' {
            delta += 1;
        } else if ch == ']' {
            delta -= 1;
        }
    }
    delta
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip_without_warnings() {
        let default = Config::default();
        let toml = default.to_toml();
        let parsed = Config::from_toml(&toml);
        assert!(parsed.warnings.is_empty(), "warnings: {:?}", parsed.warnings);
        assert_eq!(parsed.config, default);
        assert_eq!(default.entry_background, EntryBackground::None);
        assert_eq!(default.anchor, Anchor::BottomRight);
        assert!(default.amount_prefix);
        assert!(default.move_out_of_screen);
    }

    #[test]
    fn parses_sections_colors_and_filters() {
        let raw = r##"
            [behavior]
            combine_entries = false
            move_duration_secs = 0.35
            move_out_of_screen = false
            fade_away = false
            max_entries = 12

            [display]
            anchor = "top-left"
            offset_x = 12
            offset_y = 16
            scale = 1.25
            display_amount = "off"
            display_single_count = false
            amount_prefix = false

            [appearance]
            entry_background = "chat"
            default_color = "#55AAFF"
            ignore_rarity = true
            xp_color = "YELLOW"

            [filters]
            ignore_items = ["cobblestone", "minecraft:dirt", "DIRT"]
            allow_items = ["diamond", "cobblestone"]
        "##;
        let parsed = Config::from_toml(raw);
        assert!(parsed.warnings.is_empty(), "warnings: {:?}", parsed.warnings);
        let cfg = parsed.config;
        assert!(!cfg.combine_entries);
        assert!((cfg.move_duration_secs - 0.35).abs() < 1e-5);
        assert!(!cfg.move_out_of_screen);
        assert!(!cfg.fade_away);
        assert_eq!(cfg.max_entries, 12);
        assert_eq!(cfg.anchor, Anchor::TopLeft);
        assert_eq!(cfg.display_amount, DisplayAmount::Off);
        assert!(!cfg.display_single_count);
        assert!(!cfg.amount_prefix);
        assert_eq!(cfg.entry_background, EntryBackground::Chat);
        assert_eq!(cfg.default_color_rgb, 0x55AAFF);
        assert!(cfg.ignore_rarity);
        assert_eq!(cfg.xp_color_rgb, 0xFFFF55);
        assert!(cfg.is_item_allowed("minecraft:diamond"));
        assert!(!cfg.is_item_allowed("minecraft:cobblestone"));
        assert!(!cfg.is_item_allowed("minecraft:stone"));
    }

    #[test]
    fn supports_legacy_aliases_and_clamps_ranges() {
        let raw = r#"
            merge_pickups = false
            display_duration_secs = 2.5
            show_background = true
            show_icons = false
            scale = 99.0
            max_entries = 0
            unknown_key = true
        "#;
        let parsed = Config::from_toml(raw);
        assert_eq!(parsed.warnings.len(), 1);
        assert!(!parsed.config.combine_entries);
        assert!((parsed.config.display_time_secs - 2.5).abs() < 1e-5);
        assert_eq!(parsed.config.entry_background, EntryBackground::Pill);
        assert!(!parsed.config.draw_icons);
        assert!((parsed.config.scale - MAX_SCALE).abs() < 1e-5);
        assert_eq!(parsed.config.max_entries, MIN_MAX_ENTRIES);
    }

    #[test]
    fn handles_malformed_nan_and_non_ascii_safely() {
        let raw = r##"
            scale = NaN
            max_height_ratio = inf
            default_color = "#12345ñ"
            ignore_items = ["unterminated
        "##;
        let parsed = Config::from_toml(raw);
        assert!(!parsed.warnings.is_empty());
        assert!(parsed.config.scale.is_finite());
        assert!(parsed.config.max_height_ratio.is_finite());
        assert_eq!(parsed.config.default_color_rgb, 0xFFFFFF);
    }

    #[test]
    fn color_parser_accepts_names_and_hex() {
        assert_eq!(parse_color("aqua"), Some(0x55FFFF));
        assert_eq!(parse_color("LIGHT_PURPLE"), Some(0xFF55FF));
        assert_eq!(parse_color("#80ff20"), Some(0x80FF20));
        assert_eq!(parse_color("0xFFAA00"), Some(0xFFAA00));
        assert_eq!(parse_color("not_a_color"), None);
        assert_eq!(format_color(0x55FFFF), "AQUA");
        assert_eq!(format_color(0x123456), "#123456");
    }
}