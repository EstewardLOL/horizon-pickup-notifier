//! Pure, game-independent pickup tracking, merging, timer, and eviction logic.

use crate::config::{Anchor, Config, normalize_item_id};

/// Minecraft client tick rate.
pub const TICKS_PER_SECOND: f32 = 20.0;
/// Duration of a single client tick in seconds.
pub const TICK_SECS: f32 = 1.0 / TICKS_PER_SECOND;
/// Fade-in duration for newly appearing entries (seconds).
pub const FADE_IN_SECS: f32 = 0.15;

/// Vanilla-style item rarity colors (RGB without alpha).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemRarity {
    Common,
    Uncommon,
    Rare,
    Epic,
}

impl ItemRarity {
    /// Parse a rarity name returned by the game (falls back to `Common`).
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
        Self::Item {
            id: norm_id,
            display_name: name,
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
        Self::Arrow {
            id: norm_id,
            display_name: name,
        }
    }

    /// Stable key used when merging repeated pickups.
    pub fn merge_key(&self) -> String {
        match self {
            Self::Item { id, .. } => format!("item:{id}"),
            Self::Xp => "xp".to_string(),
            Self::Arrow { id, .. } => format!("arrow:{id}"),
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

    /// Base RGB color tint (without alpha).
    pub fn text_color_rgb(&self) -> u32 {
        match self {
            Self::Item { rarity, .. } => rarity.color_rgb(),
            Self::Xp => 0x80FF20,
            Self::Arrow { .. } => 0xE6E6E6,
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
    pub display_duration_secs: f32,
    pub fade_duration_secs: f32,
}

impl NotificationEntry {
    /// Total lifetime in seconds (hold + fade-out).
    pub fn total_lifetime_secs(&self) -> f32 {
        self.display_duration_secs.max(0.0) + self.fade_duration_secs.max(0.0)
    }

    /// Whether this entry has finished fading out.
    pub fn is_expired(&self) -> bool {
        self.age_secs >= self.total_lifetime_secs()
    }

    /// Opacity multiplier in `0.0..=1.0` covering fade-in, hold, and fade-out.
    pub fn alpha(&self) -> f32 {
        let total = self.total_lifetime_secs();
        if total <= 0.0 || self.age_secs >= total {
            return 0.0;
        }
        let age = self.age_secs.max(0.0);
        let fade_in = FADE_IN_SECS.min(self.display_duration_secs.max(0.0) * 0.5);
        if fade_in > 0.0 && age < fade_in {
            return (age / fade_in).clamp(0.0, 1.0);
        }
        let hold = self.display_duration_secs.max(0.0);
        if age <= hold {
            return 1.0;
        }
        let fade_out = self.fade_duration_secs.max(0.0);
        if fade_out <= 0.0 {
            return 0.0;
        }
        (1.0 - (age - hold) / fade_out).clamp(0.0, 1.0)
    }

    /// Compact formatted notification text ready for HUD rendering.
    pub fn formatted_label(&self) -> String {
        match &self.kind {
            PickupKind::Xp => format!("+{} XP", self.count),
            PickupKind::Item { display_name, .. } | PickupKind::Arrow { display_name, .. } => {
                if self.count > 1 {
                    format!("{display_name} x{}", self.count)
                } else {
                    display_name.clone()
                }
            }
        }
    }

    /// Separate count suffix (e.g. `"+16"`) for layouts that render count distinctly.
    pub fn formatted_count(&self) -> String {
        match &self.kind {
            PickupKind::Xp => format!("+{}", self.count),
            _ if self.count > 1 => format!("x{}", self.count),
            _ => String::new(),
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
        if event.count == 0 {
            return false;
        }
        match &event.kind {
            PickupKind::Item { id, .. } => {
                if !config.show_items || config.is_item_ignored(id) {
                    return false;
                }
            }
            PickupKind::Xp => {
                if !config.show_xp {
                    return false;
                }
            }
            PickupKind::Arrow { id, .. } => {
                if !config.show_arrows || config.is_item_ignored(id) {
                    return false;
                }
            }
        }

        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        let cfg = config.normalized();

        if cfg.merge_pickups {
            let key = event.kind.merge_key();
            if let Some(existing) = self
                .entries
                .iter_mut()
                .find(|entry| !entry.is_expired() && entry.kind.merge_key() == key)
            {
                existing.count = existing.count.saturating_add(event.count);
                existing.seq = seq;
                existing.display_duration_secs = cfg.display_duration_secs;
                existing.fade_duration_secs = cfg.fade_duration_secs;
                // Keep already-visible entries crisp instead of re-fading from alpha 0.
                let fade_in = FADE_IN_SECS.min(cfg.display_duration_secs * 0.5);
                if existing.age_secs > fade_in {
                    existing.age_secs = fade_in;
                }
                return true;
            }
        }

        self.entries.push(NotificationEntry {
            seq,
            kind: event.kind,
            count: event.count,
            age_secs: 0.0,
            display_duration_secs: cfg.display_duration_secs,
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
    /// - Top anchors: newest first (newest appears flush with the top edge).
    /// - Bottom anchors: oldest first (newest appears flush with the bottom edge).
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
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    (a << 24) | (rgb & 0x00FF_FFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_repeated_items_and_refreshes_timer() {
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
        assert_eq!(entry.formatted_label(), "Diamond x7");
        assert!((entry.alpha() - 1.0).abs() < 1e-5);
        assert!(entry.age_secs <= FADE_IN_SECS + 1e-5);
    }

    #[test]
    fn keeps_separate_entries_when_merge_disabled() {
        let cfg = Config {
            merge_pickups: false,
            ..Config::default()
        };
        let mut tracker = PickupTracker::new();
        tracker.record(
            PickupEvent::new(PickupKind::item("apple", None, ItemRarity::Common), 1),
            &cfg,
        );
        tracker.record(
            PickupEvent::new(PickupKind::item("apple", None, ItemRarity::Common), 2),
            &cfg,
        );
        assert_eq!(tracker.len(), 2);
    }

    #[test]
    fn evicts_oldest_when_full() {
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
            PickupEvent::new(PickupKind::item("diamond", None, ItemRarity::Rare), 1),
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
    fn fade_in_hold_fade_out_and_expiry_work() {
        let cfg = Config {
            display_duration_secs: 2.0,
            fade_duration_secs: 1.0,
            ..Config::default()
        };
        let mut tracker = PickupTracker::new();
        tracker.record(PickupEvent::new(PickupKind::Xp, 12), &cfg);

        // Immediately after spawn, alpha starts at 0 and ramps up.
        assert!((tracker.visible_entries(Anchor::TopLeft)[0].alpha() - 0.0).abs() < 1e-5);
        tracker.advance(0.075);
        let mid_in = tracker.visible_entries(Anchor::TopLeft)[0].alpha();
        assert!(mid_in > 0.3 && mid_in < 0.7);

        // Hold phase.
        tracker.advance(1.0);
        assert!((tracker.visible_entries(Anchor::TopLeft)[0].alpha() - 1.0).abs() < 1e-5);

        // Mid fade-out (age ~= 2.575s -> ~0.425 alpha).
        tracker.advance(1.5);
        let mid_out = tracker.visible_entries(Anchor::TopLeft)[0].alpha();
        assert!(mid_out > 0.3 && mid_out < 0.6);

        // Past total lifetime (3.0s) -> evicted automatically.
        tracker.advance(1.0);
        assert!(tracker.is_empty());
    }

    #[test]
    fn filters_ignored_items_xp_and_arrows() {
        let cfg = Config {
            show_xp: false,
            show_arrows: false,
            ignore_items: vec!["cobblestone".to_string()],
            ..Config::default()
        };
        let mut tracker = PickupTracker::new();

        assert!(!tracker.record(PickupEvent::new(PickupKind::Xp, 5), &cfg));
        assert!(!tracker.record(PickupEvent::new(PickupKind::arrow("arrow", None), 1), &cfg));
        assert!(!tracker.record(
            PickupEvent::new(
                PickupKind::item("minecraft:cobblestone", None, ItemRarity::Common),
                3
            ),
            &cfg
        ));
        assert!(!tracker.record(
            PickupEvent::new(PickupKind::item("diamond", None, ItemRarity::Common), 0),
            &cfg
        ));
        assert!(tracker.record(
            PickupEvent::new(PickupKind::item("iron_ingot", None, ItemRarity::Common), 4),
            &cfg
        ));

        assert_eq!(tracker.len(), 1);
        assert_eq!(
            tracker.visible_entries(Anchor::TopLeft)[0].formatted_label(),
            "Iron Ingot x4"
        );
    }

    #[test]
    fn formats_labels_ids_and_argb_colors() {
        assert_eq!(prettify_item_id("minecraft:iron_ingot"), "Iron Ingot");
        assert_eq!(prettify_item_id("mymod:magic_wand"), "Magic Wand");
        assert_eq!(argb(0x112233, 1.0), 0xFF11_2233);
        assert_eq!(argb(0x112233, 0.0), 0x0011_2233);
        assert_eq!(
            PickupKind::Xp.text_color_rgb(),
            0x80FF20
        );
        assert_eq!(
            ItemRarity::parse("rare").color_rgb(),
            0x55FFFF
        );
    }

    #[test]
    fn tick_advances_one_twentieth_second() {
        let cfg = Config {
            display_duration_secs: 1.0,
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