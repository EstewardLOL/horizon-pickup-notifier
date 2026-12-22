//! Pure, game-independent pickup tracking, rarity colors, merging, animations, and eviction.

use crate::config::{Anchor, Config, DisplayAmount, normalize_item_id};

/// Minecraft client tick rate.
pub const TICKS_PER_SECOND: f32 = 20.0;
/// Duration of a single client tick in seconds.
pub const TICK_SECS: f32 = 1.0 / TICKS_PER_SECOND;
/// Quick opacity fade-in duration for newly appearing entries (seconds).
pub const FADE_IN_SECS: f32 = 0.12;

/// Vanilla-style item rarity colors (RGB without alpha).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemRarity {
    Common,
    Uncommon,
    Rare,
    Epic,
}

impl ItemRarity {
    /// Parse a rarity name (falls back to `Common`).
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "uncommon" => Self::Uncommon,
            "rare" => Self::Rare,
            "epic" => Self::Epic,
            _ => Self::Common,
        }
    }

    /// RGB hex tint matching vanilla Minecraft tooltip rarity colors.
    pub fn color_rgb(self) -> u32 {
        match self {
            Self::Common => 0xFFFFFF,
            Self::Uncommon => 0xFFFF55,
            Self::Rare => 0x55FFFF,
            Self::Epic => 0xFF55FF,
        }
    }
}

/// Built-in Minecraft 26.3 rarity lookup (fallback when live `ItemStack` rarity is unavailable).
pub fn rarity_for_item_id(raw_id: &str) -> ItemRarity {
    let norm = normalize_item_id(raw_id);
    let path = norm.split_once(':').map_or(norm.as_str(), |(_, p)| p);
    match path {
        // Epic
        "dragon_egg"
        | "enchanted_golden_apple"
        | "elytra"
        | "heavy_core"
        | "mace"
        | "dragon_head"
        | "silence_armor_trim_smithing_template"
        | "thing_banner_pattern"
        | "mojang_banner_pattern"
        | "debug_stick"
        | "command_block"
        | "chain_command_block"
        | "repeating_command_block"
        | "barrier"
        | "structure_block"
        | "jigsaw"
        | "light" => ItemRarity::Epic,

        // Rare
        "beacon"
        | "conduit"
        | "end_crystal"
        | "golden_apple"
        | "heart_of_the_sea"
        | "trident"
        | "music_disc_creator"
        | "music_disc_otherside"
        | "music_disc_pigstep"
        | "flow_banner_pattern"
        | "guster_banner_pattern"
        | "ward_armor_trim_smithing_template"
        | "spire_armor_trim_smithing_template"
        | "eye_armor_trim_smithing_template"
        | "vex_armor_trim_smithing_template" => ItemRarity::Rare,

        // Uncommon
        "enchanted_book"
        | "experience_bottle"
        | "nether_star"
        | "totem_of_undying"
        | "netherite_upgrade_smithing_template"
        | "sniffer_egg"
        | "recovery_compass"
        | "echo_shard"
        | "goat_horn"
        | "disc_fragment_5"
        | "ominous_bottle"
        | "creeper_head"
        | "skeleton_skull"
        | "wither_skeleton_skull"
        | "zombie_head"
        | "piglin_head"
        | "player_head"
        | "skull_banner_pattern"
        | "creeper_banner_pattern"
        | "piglin_banner_pattern"
        | "globe_banner_pattern"
        | "chainmail_helmet"
        | "chainmail_chestplate"
        | "chainmail_leggings"
        | "chainmail_boots" => ItemRarity::Uncommon,

        _ if path.starts_with("music_disc_") => ItemRarity::Uncommon,
        _ if path.ends_with("_armor_trim_smithing_template") => ItemRarity::Uncommon,
        _ => ItemRarity::Common,
    }
}

/// Kind of picked-up entity tracked in the notification list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickupKind {
    Item {
        id: String,
        display_name: String,
        rarity: ItemRarity,
    },
    Xp,
    Arrow {
        id: String,
        display_name: String,
    },
}

impl PickupKind {
    /// Convenience constructor for an item pickup with an optional custom name.
    pub fn item(id: &str, display_name: Option<&str>, rarity: ItemRarity) -> Self {
        let norm_id = normalize_item_id(id);
        let name = display_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| prettify_item_id(&norm_id));
        let final_name = if name.is_empty() {
            "Item".to_string()
        } else {
            name
        };
        Self::Item {
            id: norm_id,
            display_name: final_name,
            rarity,
        }
    }

    /// Convenience constructor for a recovered arrow or trident pickup.
    pub fn arrow(id: &str, display_name: Option<&str>) -> Self {
        let norm_id = normalize_item_id(id);
        let name = display_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| prettify_item_id(&norm_id));
        let final_name = if name.is_empty() {
            "Arrow".to_string()
        } else {
            name
        };
        Self::Arrow {
            id: norm_id,
            display_name: final_name,
        }
    }

    /// Stable key used when merging repeated pickups.
    /// Includes both normalized ID and lowercase display name so distinct fallback
    /// or custom-named items can never collide and merge together.
    pub fn merge_key(&self) -> String {
        match self {
            Self::Item {
                id, display_name, ..
            } => format!("item:{id}:{}", display_name.trim().to_ascii_lowercase()),
            Self::Xp => "xp".to_string(),
            Self::Arrow { id, display_name } => {
                format!("arrow:{id}:{}", display_name.trim().to_ascii_lowercase())
            }
        }
    }

    /// Namespaced item ID for filtering and icon drawing, if applicable.
    pub fn item_id(&self) -> Option<&str> {
        match self {
            Self::Item { id, .. } | Self::Arrow { id, .. } => Some(id.as_str()),
            Self::Xp => None,
        }
    }

    /// Human-readable label for the picked-up thing.
    pub fn display_name(&self) -> &str {
        match self {
            Self::Item { display_name, .. } | Self::Arrow { display_name, .. } => {
                display_name.as_str()
            }
            Self::Xp => "Experience",
        }
    }

    /// Base RGB color tint honoring `default_color_rgb`, `ignore_rarity`, and `xp_color_rgb`.
    pub fn text_color_rgb(&self, config: &Config) -> u32 {
        match self {
            Self::Xp => config.xp_color_rgb & 0x00FF_FFFF,
            Self::Arrow { .. } => config.default_color_rgb & 0x00FF_FFFF,
            Self::Item { rarity, .. } => {
                if config.ignore_rarity || *rarity == ItemRarity::Common {
                    config.default_color_rgb & 0x00FF_FFFF
                } else {
                    rarity.color_rgb()
                }
            }
        }
    }
}

/// Incoming pickup event pushed by client hooks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickupEvent {
    pub kind: PickupKind,
    pub count: u32,
}

impl PickupEvent {
    pub fn new(kind: PickupKind, count: u32) -> Self {
        Self { kind, count }
    }
}

/// A single active notification row on the HUD.
#[derive(Clone, Debug, PartialEq)]
pub struct NotificationEntry {
    /// Monotonic sequence ID updated on insert and merge.
    pub seq: u64,
    pub kind: PickupKind,
    pub count: u32,
    /// Seconds elapsed since this entry appeared (or was last refreshed).
    pub age_secs: f32,
    pub display_time_secs: f32,
    pub fade_duration_secs: f32,
}

fn safe_non_neg(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

impl NotificationEntry {
    /// Total lifetime in seconds (hold + exit duration).
    pub fn total_lifetime_secs(&self) -> f32 {
        safe_non_neg(self.display_time_secs) + safe_non_neg(self.fade_duration_secs)
    }

    /// Whether this entry has finished exiting.
    pub fn is_expired(&self) -> bool {
        !self.age_secs.is_finite() || self.age_secs >= self.total_lifetime_secs()
    }

    /// Opacity multiplier in `0.0..=1.0` covering fade-in, hold, and fade-out.
    pub fn alpha(&self, fade_away: bool) -> f32 {
        let total = self.total_lifetime_secs();
        if total <= 0.0 || !self.age_secs.is_finite() || self.age_secs >= total {
            return 0.0;
        }
        let age = safe_non_neg(self.age_secs);
        let hold = safe_non_neg(self.display_time_secs);
        let fade_in = FADE_IN_SECS.min(hold * 0.5);
        if fade_in > 0.0 && age < fade_in {
            return (age / fade_in).clamp(0.0, 1.0);
        }
        if age <= hold || !fade_away {
            return 1.0;
        }
        let fade_out = safe_non_neg(self.fade_duration_secs);
        if fade_out <= 0.0 {
            return 0.0;
        }
        (1.0 - (age - hold) / fade_out).clamp(0.0, 1.0)
    }

    /// Horizontal off-screen slide factor: `0.0` at rest, `1.0` fully off the anchored edge.
    pub fn slide_offset_ratio(&self, move_duration_secs: f32, move_out_of_screen: bool) -> f32 {
        if !self.age_secs.is_finite() {
            return 0.0;
        }
        let age = safe_non_neg(self.age_secs);
        let hold = safe_non_neg(self.display_time_secs);
        let move_in = safe_non_neg(move_duration_secs).min(hold * 0.5);
        if move_in > 0.0 && age < move_in {
            let t = (age / move_in).clamp(0.0, 1.0);
            return (1.0 - t).powi(3);
        }
        if move_out_of_screen && age > hold {
            let exit_dur = safe_non_neg(self.fade_duration_secs);
            if exit_dur > 0.0 {
                let t = ((age - hold) / exit_dur).clamp(0.0, 1.0);
                return t * t;
            }
        }
        0.0
    }

    /// Formatted row label honoring Pick Up Notifier's display options.
    pub fn formatted_label(&self, config: &Config) -> String {
        match &self.kind {
            PickupKind::Xp => {
                if config.display_amount == DisplayAmount::Off {
                    return if config.display_item_name {
                        "Experience".to_string()
                    } else {
                        String::new()
                    };
                }
                if !config.display_item_name {
                    return format!("+{}", self.count);
                }
                if config.add_experience_values {
                    format!("+{} XP", self.count)
                } else if config.amount_prefix {
                    format!("{}x Experience", self.count)
                } else {
                    format!("Experience x{}", self.count)
                }
            }
            PickupKind::Item { display_name, .. } | PickupKind::Arrow { display_name, .. } => {
                let show_count = config.display_amount == DisplayAmount::Text
                    && (self.count > 1 || config.display_single_count);
                match (config.display_item_name, show_count) {
                    (true, true) if config.amount_prefix => {
                        format!("{}x {display_name}", self.count)
                    }
                    (true, true) => format!("{display_name} x{}", self.count),
                    (true, false) => display_name.clone(),
                    (false, true) => format!("{}x", self.count),
                    (false, false) => String::new(),
                }
            }
        }
    }
}

/// Manages active pickup notifications, merging, expiration, and eviction.
#[derive(Clone, Debug, Default)]
pub struct PickupTracker {
    entries: Vec<NotificationEntry>,
    next_seq: u64,
}

impl PickupTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Record a pickup event according to `config`. Returns `true` if displayed/merged.
    pub fn record(&mut self, event: PickupEvent, config: &Config) -> bool {
        self.entries.retain(|entry| !entry.is_expired());
        if event.count == 0 {
            return false;
        }
        match &event.kind {
            PickupKind::Item { id, .. } => {
                if !config.show_items || !config.is_item_allowed(id) {
                    return false;
                }
            }
            PickupKind::Xp => {
                if !config.show_xp {
                    return false;
                }
            }
            PickupKind::Arrow { id, .. } => {
                if !config.show_arrows || !config.is_item_allowed(id) {
                    return false;
                }
            }
        }

        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        let cfg = config.normalized();

        if cfg.combine_entries {
            let key = event.kind.merge_key();
            if let Some(existing) = self
                .entries
                .iter_mut()
                .find(|entry| !entry.is_expired() && entry.kind.merge_key() == key)
            {
                existing.count = existing.count.saturating_add(event.count);
                existing.seq = seq;
                existing.display_time_secs = cfg.display_time_secs;
                existing.fade_duration_secs = cfg.fade_duration_secs;
                let settled_age = FADE_IN_SECS
                    .max(cfg.move_duration_secs)
                    .min(cfg.display_time_secs * 0.5);
                if existing.age_secs > settled_age {
                    existing.age_secs = settled_age;
                }
                return true;
            }
        }

        self.entries.push(NotificationEntry {
            seq,
            kind: event.kind,
            count: event.count,
            age_secs: 0.0,
            display_time_secs: cfg.display_time_secs,
            fade_duration_secs: cfg.fade_duration_secs,
        });

        self.evict_overflow(cfg.max_entries);
        true
    }

    /// Advance all entry timers by `dt_secs` and drop expired entries.
    pub fn advance(&mut self, dt_secs: f32) {
        if !dt_secs.is_finite() || dt_secs <= 0.0 {
            return;
        }
        for entry in &mut self.entries {
            entry.age_secs += dt_secs;
        }
        self.entries.retain(|entry| !entry.is_expired());
    }

    /// Advance all entry timers by one standard 20 Hz client tick.
    pub fn tick(&mut self) {
        self.advance(TICK_SECS);
    }

    /// Return active entries ordered consistently for the chosen screen anchor.
    ///
    /// - Top anchors: newest first (flush with top edge).
    /// - Bottom anchors: oldest first (newest flush with bottom edge).
    pub fn visible_entries(&self, anchor: Anchor) -> Vec<&NotificationEntry> {
        let mut refs: Vec<&NotificationEntry> = self
            .entries
            .iter()
            .filter(|entry| !entry.is_expired())
            .collect();
        if anchor.is_bottom() {
            refs.sort_by_key(|entry| entry.seq);
        } else {
            refs.sort_by_key(|entry| std::cmp::Reverse(entry.seq));
        }
        refs
    }

    fn evict_overflow(&mut self, max_entries: usize) {
        let limit = max_entries.max(1);
        while self.entries.len() > limit {
            let Some((oldest_idx, _)) = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, entry)| entry.seq)
            else {
                break;
            };
            self.entries.remove(oldest_idx);
        }
    }
}

/// Turn a namespaced item ID like `"minecraft:iron_ingot"` into `"Iron Ingot"`.
pub fn prettify_item_id(id: &str) -> String {
    let path = id.split_once(':').map_or(id, |(_, path)| path);
    let mut words = Vec::new();
    for part in path.split('_').filter(|part| !part.is_empty()) {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            let mut word = String::new();
            word.extend(first.to_uppercase());
            word.push_str(&chars.as_str().to_ascii_lowercase());
            words.push(word);
        }
    }
    if words.is_empty() {
        id.to_string()
    } else {
        words.join(" ")
    }
}

/// Pack an RGB hex color and `0.0..=1.0` alpha multiplier into `0xAARRGGBB`.
pub fn argb(rgb: u32, alpha: f32) -> u32 {
    let safe = if alpha.is_finite() {
        alpha.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let a = (safe * 255.0).round() as u32;
    (a << 24) | (rgb & 0x00FF_FFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_merges_distinct_items_even_with_fallback_ids() {
        let cfg = Config::default();
        let mut tracker = PickupTracker::new();

        tracker.record(
            PickupEvent::new(
                PickupKind::item("minecraft:item", Some("Ender Pearl"), ItemRarity::Common),
                1,
            ),
            &cfg,
        );
        tracker.record(
            PickupEvent::new(
                PickupKind::item("minecraft:item", Some("Dirt"), ItemRarity::Common),
                3,
            ),
            &cfg,
        );
        tracker.record(
            PickupEvent::new(
                PickupKind::item(
                    "pickup_unknown:ender_pearl",
                    Some("Ender Pearl"),
                    ItemRarity::Common,
                ),
                1,
            ),
            &cfg,
        );

        assert_eq!(tracker.len(), 3);
    }

    #[test]
    fn merges_repeated_items_and_keeps_settled() {
        let cfg = Config::default();
        let mut tracker = PickupTracker::new();

        assert!(tracker.record(
            PickupEvent::new(PickupKind::item("diamond", None, ItemRarity::Common), 2),
            &cfg
        ));
        tracker.advance(2.5);
        assert!(tracker.record(
            PickupEvent::new(PickupKind::item("minecraft:diamond", None, ItemRarity::Common), 5),
            &cfg
        ));

        assert_eq!(tracker.len(), 1);
        let entry = &tracker.visible_entries(Anchor::TopLeft)[0];
        assert_eq!(entry.count, 7);
        assert_eq!(entry.formatted_label(&cfg), "7x Diamond");
        assert!((entry.alpha(cfg.fade_away) - 1.0).abs() < 1e-5);
        assert!(
            entry
                .slide_offset_ratio(cfg.move_duration_secs, cfg.move_out_of_screen)
                .abs()
                < 1e-5
        );
    }

    #[test]
    fn formatting_respects_prefix_single_count_and_xp_options() {
        let mut cfg = Config::default();
        let single_item = NotificationEntry {
            seq: 0,
            kind: PickupKind::item("chest", None, ItemRarity::Common),
            count: 1,
            age_secs: 1.0,
            display_time_secs: 4.0,
            fade_duration_secs: 0.5,
        };
        assert_eq!(single_item.formatted_label(&cfg), "1x Chest");
        cfg.display_single_count = false;
        assert_eq!(single_item.formatted_label(&cfg), "Chest");

        let stack_item = NotificationEntry {
            count: 62,
            ..single_item.clone()
        };
        assert_eq!(stack_item.formatted_label(&cfg), "62x Chest");
        cfg.amount_prefix = false;
        assert_eq!(stack_item.formatted_label(&cfg), "Chest x62");
        cfg.display_amount = DisplayAmount::Off;
        assert_eq!(stack_item.formatted_label(&cfg), "Chest");

        cfg.display_amount = DisplayAmount::Text;
        let xp = NotificationEntry {
            seq: 1,
            kind: PickupKind::Xp,
            count: 12,
            age_secs: 1.0,
            display_time_secs: 4.0,
            fade_duration_secs: 0.5,
        };
        assert_eq!(xp.formatted_label(&cfg), "+12 XP");
        cfg.add_experience_values = false;
        cfg.amount_prefix = true;
        assert_eq!(xp.formatted_label(&cfg), "12x Experience");
    }

    #[test]
    fn slide_and_fade_animations_behave_smoothly() {
        let cfg = Config {
            display_time_secs: 2.0,
            fade_duration_secs: 1.0,
            move_duration_secs: 0.2,
            move_out_of_screen: true,
            fade_away: true,
            ..Config::default()
        };
        let mut tracker = PickupTracker::new();
        tracker.record(PickupEvent::new(PickupKind::Xp, 10), &cfg);

        let e0 = tracker.visible_entries(Anchor::BottomRight)[0];
        assert!((e0.slide_offset_ratio(0.2, true) - 1.0).abs() < 1e-5);
        assert!(e0.alpha(true) < 1e-5);

        tracker.advance(1.0);
        let e1 = tracker.visible_entries(Anchor::BottomRight)[0];
        assert!(e1.slide_offset_ratio(0.2, true).abs() < 1e-5);
        assert!((e1.alpha(true) - 1.0).abs() < 1e-5);

        tracker.advance(1.5);
        let e2 = tracker.visible_entries(Anchor::BottomRight)[0];
        assert!((e2.slide_offset_ratio(0.2, true) - 0.25).abs() < 1e-4);
        assert!((e2.alpha(true) - 0.5).abs() < 1e-4);
        assert!((e2.alpha(false) - 1.0).abs() < 1e-5);

        tracker.advance(0.6);
        assert!(tracker.is_empty());
    }

    #[test]
    fn non_finite_values_never_panic_or_produce_nan() {
        assert_eq!(argb(0xFFFFFF, f32::NAN), 0x00FF_FFFF);
        let entry = NotificationEntry {
            seq: 0,
            kind: PickupKind::Xp,
            count: 5,
            age_secs: f32::NAN,
            display_time_secs: f32::INFINITY,
            fade_duration_secs: f32::NEG_INFINITY,
        };
        assert!(entry.is_expired());
        assert_eq!(entry.alpha(true), 0.0);
        assert_eq!(entry.slide_offset_ratio(f32::NAN, true), 0.0);
    }

    #[test]
    fn rarity_lookup_and_ignore_rarity_work() {
        assert_eq!(rarity_for_item_id("golden_apple"), ItemRarity::Rare);
        assert_eq!(
            rarity_for_item_id("minecraft:enchanted_book"),
            ItemRarity::Uncommon
        );
        assert_eq!(
            rarity_for_item_id("minecraft:enchanted_golden_apple"),
            ItemRarity::Epic
        );
        assert_eq!(
            rarity_for_item_id("minecraft:cobblestone"),
            ItemRarity::Common
        );

        let mut cfg = Config {
            default_color_rgb: 0xFF5555,
            ignore_rarity: false,
            ..Config::default()
        };
        let rare = PickupKind::item("golden_apple", None, rarity_for_item_id("golden_apple"));
        assert_eq!(rare.text_color_rgb(&cfg), 0x55FFFF);
        cfg.ignore_rarity = true;
        assert_eq!(rare.text_color_rgb(&cfg), 0xFF5555);
    }

    #[test]
    fn filters_whitelist_blacklist_xp_and_arrows() {
        let cfg = Config {
            show_xp: false,
            show_arrows: false,
            ignore_items: vec!["cobblestone".to_string()],
            allow_items: vec!["diamond".to_string(), "cobblestone".to_string()],
            ..Config::default()
        };
        let mut tracker = PickupTracker::new();
        assert!(!tracker.record(PickupEvent::new(PickupKind::Xp, 5), &cfg));
        assert!(!tracker.record(PickupEvent::new(PickupKind::arrow("arrow", None), 1), &cfg));
        assert!(!tracker.record(
            PickupEvent::new(PickupKind::item("cobblestone", None, ItemRarity::Common), 3),
            &cfg
        ));
        assert!(!tracker.record(
            PickupEvent::new(PickupKind::item("stone", None, ItemRarity::Common), 1),
            &cfg
        ));
        assert!(tracker.record(
            PickupEvent::new(PickupKind::item("diamond", None, ItemRarity::Common), 2),
            &cfg
        ));
        assert_eq!(tracker.len(), 1);
    }

    #[test]
    fn evicts_oldest_and_orders_by_anchor() {
        let cfg = Config {
            max_entries: 2,
            ..Config::default()
        };
        let mut tracker = PickupTracker::new();
        tracker.record(
            PickupEvent::new(PickupKind::item("dirt", None, ItemRarity::Common), 1),
            &cfg,
        );
        tracker.record(
            PickupEvent::new(PickupKind::item("stone", None, ItemRarity::Common), 1),
            &cfg,
        );
        tracker.record(
            PickupEvent::new(PickupKind::item("diamond", None, ItemRarity::Common), 1),
            &cfg,
        );

        assert_eq!(tracker.len(), 2);
        let top = tracker.visible_entries(Anchor::TopLeft);
        assert_eq!(top[0].kind.display_name(), "Diamond");
        assert_eq!(top[1].kind.display_name(), "Stone");

        let bottom = tracker.visible_entries(Anchor::BottomRight);
        assert_eq!(bottom[0].kind.display_name(), "Stone");
        assert_eq!(bottom[1].kind.display_name(), "Diamond");
    }

    #[test]
    fn tick_advances_one_twentieth_second() {
        let cfg = Config {
            display_time_secs: 1.0,
            fade_duration_secs: 0.0,
            ..Config::default()
        };
        let mut tracker = PickupTracker::new();
        tracker.record(PickupEvent::new(PickupKind::Xp, 1), &cfg);
        for _ in 0..19 {
            tracker.tick();
        }
        assert_eq!(tracker.len(), 1);
        tracker.tick();
        assert!(tracker.is_empty());
    }
}