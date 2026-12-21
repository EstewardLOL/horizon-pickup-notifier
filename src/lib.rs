mod config;

use std::collections::HashMap;
use std::sync::Mutex;

use config::{COLOR_LABELS, CORNER_LABELS, Config};
use mod_api::{
    self, ClientHost, ClientTickPostEvent, Command, CommandEvent, ComponentId, ConfigFileError,
    ConfigPath, EquipmentSlot, Flow, GuiLayerPostEvent, Hooks, Host, ItemResource, ItemStack,
    RegisterClientCommandsEvent, Registrar, RegistrationContext, SettingSpec, Tag, Text,
};

const ID: &str = "pickup_notifier";
const BLACKLIST_FILE: &str = "blacklist.txt";
const XP_ENTRY_ID: &str = "__xp__";
const COMMAND_ROOTS: [&str; 2] = ["pickupnotifier", "pun"];
const COMMAND_USAGES: [&str; 12] = [
    "pickupnotifier",
    "pickupnotifier blacklist",
    "pickupnotifier blacklist add <item:text>",
    "pickupnotifier blacklist remove <item:text>",
    "pickupnotifier blacklist list",
    "pickupnotifier blacklist clear",
    "pun",
    "pun blacklist",
    "pun blacklist add <item:text>",
    "pun blacklist remove <item:text>",
    "pun blacklist list",
    "pun blacklist clear",
];

const BASE_MARGIN: f32 = 6.0;
const BASE_ICON_SIZE: f32 = 12.0;
const BASE_ROW_H: f32 = 13.0;
const BASE_ROW_GAP: f32 = 2.0;
const BASE_ICON_GAP: f32 = 4.0;
const BASE_BG_PAD_X: f32 = 3.0;
const FADE_TICKS: u64 = 16; // Smooth 0.8s fade-out
const BUCKET_WINDOW_TICKS: u8 = 4; // Absorb 1-2 tick server slot splits

const COLOR_UNCOMMON_RARE: u32 = 0xFF55_FFFF; // Aqua / Cyan
const COLOR_EPIC: u32 = 0xFFFF_55FF;          // Light Purple
const COLOR_XP: u32 = 0xFF80_FF20;            // Vanilla XP green

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
}

impl Rarity {
    fn bump(self) -> Self {
        match self {
            Self::Common => Self::Uncommon,
            Self::Uncommon => Self::Rare,
            Self::Rare => Self::Epic,
            Self::Epic => Self::Epic,
        }
    }

    fn color(self, default_color: u32, ignore_rarity: bool) -> u32 {
        if ignore_rarity {
            return default_color;
        }
        match self {
            Self::Common => default_color,
            Self::Uncommon | Self::Rare => COLOR_UNCOMMON_RARE,
            Self::Epic => COLOR_EPIC,
        }
    }
}

#[derive(Clone)]
enum EntryKind {
    Item { stack: ItemStack, rarity: Rarity },
    Xp,
}

#[derive(Clone)]
struct PickupEntry {
    key: (String, String),
    name: String,
    kind: EntryKind,
    added: u32,
    updated_tick: u64,
}

#[derive(Default)]
struct State {
    tick: u64,
    warmup_ticks: u8,
    snapshot: Option<HashMap<String, u32>>,
    prev_xp: Option<(i32, f32, i32)>,
    entries: Vec<PickupEntry>,
    /// Persistent custom blacklist loaded from `horizon-mod-data/pickup_notifier/blacklist.txt`.
    custom_blacklist: Vec<String>,
    blacklist_loaded: bool,
    /// Short sliding windows so bucket scoop / pour-out transforms never trigger fake pickups
    /// even if the server sends the empty-bucket and filled-bucket slot updates 1–2 ticks apart.
    suppress_filled_buckets: u32,
    suppress_filled_ttl: u8,
    suppress_empty_buckets: u32,
    suppress_empty_ttl: u8,
}

#[derive(Default)]
struct PickupNotifier {
    state: Mutex<State>,
}

fn own_command(command: &str) -> Option<&'static str> {
    let name = command.split_whitespace().next()?;
    COMMAND_ROOTS
        .into_iter()
        .find(|c| c.eq_ignore_ascii_case(name))
}

fn normalize_item_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains(':') {
        Some(trimmed)
    } else {
        Some(format!("minecraft:{trimmed}"))
    }
}

fn blacklist_path() -> Option<ConfigPath> {
    ConfigPath::try_from(BLACKLIST_FILE.to_owned()).ok()
}

/// Returns `Some(list)` once definitively loaded (including `NotFound` = empty file).
/// Returns `None` if called before a world/context allows `data_files()` so we retry later.
fn try_load_blacklist(host: &dyn ClientHost) -> Option<Vec<String>> {
    let path = blacklist_path()?;
    match host.data_files().read(&path) {
        Ok(bytes) => {
            let Ok(text) = std::str::from_utf8(&bytes) else {
                return Some(Vec::new());
            };
            let mut list: Vec<String> = Vec::new();
            for id in text.lines().filter_map(normalize_item_id) {
                if !list.contains(&id) {
                    list.push(id);
                }
            }
            Some(list)
        }
        Err(ConfigFileError::NotFound) => Some(Vec::new()),
        Err(_) => None,
    }
}

fn save_blacklist(host: &dyn ClientHost, list: &[String]) -> Result<(), ConfigFileError> {
    let path = blacklist_path().ok_or(ConfigFileError::InvalidPath)?;
    let content = list.join("\n");
    host.data_files().write(&path, content.as_bytes())
}

fn is_arrow(item_id: &str) -> bool {
    matches!(
        item_id,
        "minecraft:arrow" | "minecraft:spectral_arrow" | "minecraft:tipped_arrow"
    )
}

fn is_filled_bucket(item_id: &str) -> bool {
    matches!(
        item_id,
        "minecraft:water_bucket"
            | "minecraft:lava_bucket"
            | "minecraft:powder_snow_bucket"
            | "minecraft:milk_bucket"
            | "minecraft:cod_bucket"
            | "minecraft:salmon_bucket"
            | "minecraft:pufferfish_bucket"
            | "minecraft:tropical_fish_bucket"
            | "minecraft:axolotl_bucket"
            | "minecraft:tadpole_bucket"
    )
}

fn xp_needed_for_level(level: i32) -> i32 {
    if level >= 30 {
        112 + (level - 30) * 9
    } else if level >= 15 {
        37 + (level - 15) * 5
    } else {
        7 + level.max(0) * 2
    }
}

fn total_xp_from_level_progress(level: i32, progress: f32) -> i32 {
    let l = level.max(0) as f64;
    let base = if level >= 30 {
        4.5 * l * l - 162.5 * l + 2220.0
    } else if level >= 15 {
        2.5 * l * l - 40.5 * l + 360.0
    } else {
        l * l + 6.0 * l
    };
    let partial = progress.clamp(0.0, 1.0) * xp_needed_for_level(level) as f32;
    (base + partial as f64).round() as i32
}

fn fallback_vanilla_rarity(item_id: &str) -> Rarity {
    match item_id {
        "minecraft:enchanted_golden_apple"
        | "minecraft:dragon_egg"
        | "minecraft:elytra"
        | "minecraft:heavy_core"
        | "minecraft:mace"
        | "minecraft:silence_armor_trim_smithing_template" => Rarity::Epic,

        "minecraft:beacon"
        | "minecraft:conduit"
        | "minecraft:end_crystal"
        | "minecraft:golden_apple"
        | "minecraft:heart_of_the_sea"
        | "minecraft:nether_star"
        | "minecraft:totem_of_undying"
        | "minecraft:trident"
        | "minecraft:enchanted_book"
        | "minecraft:diamond"
        | "minecraft:diamond_block"
        | "minecraft:netherite_ingot"
        | "minecraft:netherite_scrap"
        | "minecraft:netherite_upgrade_smithing_template"
        | "minecraft:wither_skeleton_skull"
        | "minecraft:dragon_head"
        | "minecraft:piglin_head"
        | "minecraft:zombie_head"
        | "minecraft:skeleton_skull"
        | "minecraft:creeper_head"
        | "minecraft:player_head"
        | "minecraft:dragon_breath"
        | "minecraft:sniffer_egg"
        | "minecraft:experience_bottle"
        | "minecraft:recovery_compass"
        | "minecraft:echo_shard"
        | "minecraft:disc_fragment_5"
        | "minecraft:diamond_horse_armor"
        | "minecraft:golden_horse_armor"
        | "minecraft:ominous_bottle" => Rarity::Rare,

        id if id.starts_with("minecraft:music_disc_")
            || id.ends_with("_armor_trim_smithing_template") =>
        {
            Rarity::Rare
        }

        _ => Rarity::Common,
    }
}

fn has_enchantments(host: &dyn Host, stack: &ItemStack) -> bool {
    for comp_name in ["minecraft:enchantments", "minecraft:stored_enchantments"] {
        if let Some(id) = ComponentId::new(comp_name)
            && let Some(Tag::Compound(c)) = ItemResource::of(stack).value(host, &id)
            && !c.is_empty()
        {
            return true;
        }
    }
    false
}

fn eq_nbt_str<T: PartialEq + for<'a> From<&'a str>>(s: &T, lit: &'static str) -> bool {
    *s == T::from(lit)
}

fn detect_rarity(host: &dyn Host, stack: &ItemStack, item_id: &str) -> Rarity {
    let mut rarity = fallback_vanilla_rarity(item_id);

    if let Some(id) = ComponentId::new("minecraft:rarity")
        && let Some(Tag::String(s)) = ItemResource::of(stack).value(host, &id)
    {
        if eq_nbt_str(&s, "epic") || eq_nbt_str(&s, "minecraft:epic") {
            rarity = Rarity::Epic;
        } else if eq_nbt_str(&s, "rare") || eq_nbt_str(&s, "minecraft:rare") {
            rarity = Rarity::Rare;
        } else if eq_nbt_str(&s, "uncommon") || eq_nbt_str(&s, "minecraft:uncommon") {
            rarity = Rarity::Uncommon;
        } else if eq_nbt_str(&s, "common") || eq_nbt_str(&s, "minecraft:common") {
            rarity = Rarity::Common;
        }
    }

    if item_id != "minecraft:enchanted_book" && has_enchantments(host, stack) {
        rarity = rarity.bump();
    }

    rarity
}

/// Lightweight per-tick snapshot: only counts items by canonical `item_id` (plus keeps one
/// sample `ItemStack` per ID), deferring `hover_name()` and `detect_rarity()` calls strictly
/// to items that actually increased in count. Includes offhand + all 4 armor slots so armor
/// equipping/swapping has net delta 0.
fn gather_counts(host: &dyn ClientHost) -> Option<(HashMap<String, u32>, HashMap<String, ItemStack>)> {
    let player = host.local_player()?;
    let world: &dyn Host = host;
    let mut stacks = player.inventory(world)?;
    if let Some(living) = host.living(player.entity()) {
        for slot in [
            EquipmentSlot::OffHand,
            EquipmentSlot::Feet,
            EquipmentSlot::Legs,
            EquipmentSlot::Chest,
            EquipmentSlot::Head,
        ] {
            if let Some(eq) = living.equipment(world, slot) {
                stacks.push(eq);
            }
        }
    }

    let mut counts: HashMap<String, u32> = HashMap::new();
    let mut samples: HashMap<String, ItemStack> = HashMap::new();
    for stack in stacks {
        let item_id = stack.item().id(world);
        if item_id == "minecraft:air" {
            continue;
        }
        let cnt = stack.count();
        counts
            .entry(item_id.clone())
            .and_modify(|c| *c = c.saturating_add(cnt))
            .or_insert(cnt);
        samples.entry(item_id).or_insert(stack);
    }
    Some((counts, samples))
}

fn with_alpha(alpha: f32, argb: u32) -> u32 {
    let orig_a = ((argb >> 24) & 0xFF) as f32;
    let new_a = (orig_a * alpha.clamp(0.0, 1.0)).round() as u32;
    (new_a << 24) | (argb & 0x00FF_FFFF)
}

fn draw_xp_orb(draw: &mut dyn mod_api::DrawContext, x: f32, y: f32, size: f32, alpha: f32) {
    let d = size * 0.72;
    let ox = x + (size - d) * 0.5;
    let oy = y + (size - d) * 0.5;
    let rim = with_alpha(alpha, 0xFF3A_A614);
    let core = with_alpha(alpha, 0xFF80_FF20);
    let shine = with_alpha(alpha, 0xFFE8_FF80);
    draw.fill([ox + d * 0.16, oy, d * 0.68, d], rim);
    draw.fill([ox, oy + d * 0.16, d, d * 0.68], rim);
    draw.fill([ox + d * 0.18, oy + d * 0.18, d * 0.64, d * 0.64], core);
    draw.fill([ox + d * 0.24, oy + d * 0.22, d * 0.28, d * 0.28], shine);
}

#[mod_api::horizon_mod]
impl Hooks for PickupNotifier {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let specs = [
            // Display & Position
            SettingSpec::choice("screen_corner", "Position", CORNER_LABELS, 3),
            SettingSpec::range("offset_x", "Horizontal Offset (X)", -300.0, 300.0, 1.0, 0.0),
            SettingSpec::range("offset_y", "Vertical Offset (Y)", -300.0, 300.0, 1.0, 0.0),
            SettingSpec::range("scale", "Scale (Icons & Spacing)", 0.5, 2.0, 0.1, 1.0),
            SettingSpec::range("max_entries", "Max Visible Rows", 1.0, 25.0, 1.0, 12.0),
            // Background
            SettingSpec::toggle("draw_background", "Background Box", false),
            SettingSpec::range("background_opacity", "Background Opacity", 0.0, 1.0, 0.05, 0.5),
            // Content & Styling
            SettingSpec::toggle("draw_sprites", "Show Item Icons", true),
            SettingSpec::choice("default_color", "Text Color", COLOR_LABELS, 0),
            SettingSpec::toggle("ignore_rarity", "Ignore Item Rarity Colors", false),
            SettingSpec::toggle("show_experience", "Show Experience", true),
            SettingSpec::toggle("show_arrows", "Show Recovered Arrows", true),
            SettingSpec::toggle("combine_entries", "Combine Repeated Pickups", true),
            SettingSpec::range("display_duration", "Display Duration (Seconds)", 1.0, 15.0, 0.5, 5.0),
        ];
        for spec in specs {
            let _ = r.register_setting(spec);
        }
    }

    fn register_client_commands(
        &self,
        _: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        event
            .commands
            .extend(COMMAND_USAGES.into_iter().map(Command::new));
    }

    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        if own_command(event.command).is_none() || !host.on(ID) {
            return Flow::Continue;
        }

        // Ensure persistent blacklist is loaded before mutating or listing it
        let needs_load = !self.state.lock().unwrap_or_else(|e| e.into_inner()).blacklist_loaded;
        if needs_load
            && let Some(loaded) = try_load_blacklist(host)
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.custom_blacklist = loaded;
            st.blacklist_loaded = true;
        }

        let parts: Vec<&str> = event.command.split_whitespace().collect();
        let cfg = Config::from_host(host);

        let (reply, to_save): (String, Option<Vec<String>>) = match parts.as_slice() {
            [_, sub, action, raw_id]
                if sub.eq_ignore_ascii_case("blacklist") && action.eq_ignore_ascii_case("add") =>
            {
                match normalize_item_id(raw_id) {
                    Some(id) => {
                        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                        if st.custom_blacklist.iter().any(|b| b == &id) {
                            (format!("Already blacklisted: {id}"), None)
                        } else {
                            st.custom_blacklist.push(id.clone());
                            st.entries.retain(|e| e.key.0 != id);
                            (format!("Blacklisted: {id}"), Some(st.custom_blacklist.clone()))
                        }
                    }
                    None => ("Invalid item ID.".to_owned(), None),
                }
            }
            [_, sub, action, raw_id]
                if sub.eq_ignore_ascii_case("blacklist")
                    && action.eq_ignore_ascii_case("remove") =>
            {
                match normalize_item_id(raw_id) {
                    Some(id) => {
                        let (removed, snapshot) = {
                            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                            let before = st.custom_blacklist.len();
                            st.custom_blacklist.retain(|b| b != &id);
                            (st.custom_blacklist.len() != before, st.custom_blacklist.clone())
                        };
                        if removed {
                            let msg = if cfg.is_default_blacklisted(&id) {
                                format!(
                                    "Removed from saved blacklist: {id} (still in DEFAULT_BLACKLIST)"
                                )
                            } else {
                                format!("Removed: {id}")
                            };
                            (msg, Some(snapshot))
                        } else if cfg.is_default_blacklisted(&id) {
                            (
                                format!("{id} is in DEFAULT_BLACKLIST (src/config.rs), not the saved list."),
                                None,
                            )
                        } else {
                            (format!("Item not found in blacklist: {id}"), None)
                        }
                    }
                    None => ("Invalid item ID.".to_owned(), None),
                }
            }
            [_, sub, action]
                if sub.eq_ignore_ascii_case("blacklist") && action.eq_ignore_ascii_case("list") =>
            {
                let custom = {
                    let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    st.custom_blacklist.clone()
                };
                let mut all: Vec<String> = Vec::new();
                for item in &cfg.blacklisted_items {
                    if !all.contains(item) {
                        all.push(item.clone());
                    }
                }
                for item in &custom {
                    if !all.contains(item) {
                        all.push(item.clone());
                    }
                }
                let msg = if all.is_empty() {
                    "Blacklist is empty.".to_owned()
                } else {
                    format!("Blacklisted ({}): {}", all.len(), all.join(", "))
                };
                (msg, None)
            }
            [_, sub, action]
                if sub.eq_ignore_ascii_case("blacklist")
                    && action.eq_ignore_ascii_case("clear") =>
            {
                let count = {
                    let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    let n = st.custom_blacklist.len();
                    st.custom_blacklist.clear();
                    n
                };
                (format!("Cleared {count} blacklisted item(s)."), Some(Vec::new()))
            }
            _ => (
                "Usage: /pickupnotifier blacklist <add|remove|list|clear> [item_id] (alias: /pun)"
                    .to_owned(),
                None,
            ),
        };

        let final_reply = if let Some(list) = to_save {
            match save_blacklist(host, &list) {
                Ok(()) => reply,
                Err(e) => format!("{reply} (save failed: {e:?})"),
            }
        } else {
            reply
        };

        let _ = host.chat_line(Text::literal(final_reply));
        Flow::Cancel
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        if !host.on(ID) {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.entries.clear();
            st.snapshot = None;
            st.prev_xp = None;
            st.warmup_ticks = 4;
            return;
        }

        let Some(player) = host.local_player() else {
            // Truly left the world / title screen: reset cleanly
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.snapshot = None;
            st.prev_xp = None;
            st.warmup_ticks = 4;
            st.suppress_filled_buckets = 0;
            st.suppress_filled_ttl = 0;
            st.suppress_empty_buckets = 0;
            st.suppress_empty_ttl = 0;
            st.entries.clear();
            return;
        };

        // Lazy-load persistent blacklist once from horizon-mod-data/pickup_notifier/blacklist.txt
        let needs_load = !self.state.lock().unwrap_or_else(|e| e.into_inner()).blacklist_loaded;
        if needs_load
            && let Some(loaded) = try_load_blacklist(host)
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.custom_blacklist = loaded;
            st.blacklist_loaded = true;
        }

        let cfg = Config::from_host(host);
        let display_ticks = cfg.display_ticks();
        let playing = host.playing();

        let current_xp = player
            .experience(host)
            .map(|x| (x.level, x.progress, x.total));
        let gathered = gather_counts(host);

        // Compute which items actually increased before calling hover_name/detect_rarity
        let (now, raw_deltas, xp_delta) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.tick = st.tick.saturating_add(1);
            let now = st.tick;

            st.entries
                .retain(|e| now.saturating_sub(e.updated_tick) < display_ticks);

            if st.suppress_filled_ttl > 0 {
                st.suppress_filled_ttl -= 1;
                if st.suppress_filled_ttl == 0 {
                    st.suppress_filled_buckets = 0;
                }
            }
            if st.suppress_empty_ttl > 0 {
                st.suppress_empty_ttl -= 1;
                if st.suppress_empty_ttl == 0 {
                    st.suppress_empty_buckets = 0;
                }
            }

            // On a transient None inventory spike, keep previous snapshot & entries intact
            let Some((new_counts, _)) = gathered.as_ref() else {
                return;
            };

            // Warm up briefly only right after joining a world
            if st.snapshot.is_none() || st.warmup_ticks > 0 {
                st.warmup_ticks = st.warmup_ticks.saturating_sub(1);
                st.snapshot = Some(new_counts.clone());
                st.prev_xp = current_xp;
                return;
            }

            // Track XP delta safely
            let mut xp_gain: u32 = 0;
            if let Some((new_lvl, new_prog, new_total)) = current_xp {
                if let Some((old_lvl, old_prog, old_total)) = st.prev_xp {
                    if playing && cfg.show_experience {
                        let calc_new = total_xp_from_level_progress(new_lvl, new_prog);
                        let calc_old = total_xp_from_level_progress(old_lvl, old_prog);
                        if new_total > old_total {
                            xp_gain = (new_total - old_total) as u32;
                        } else if new_total == old_total && calc_new > calc_old {
                            xp_gain = (calc_new - calc_old) as u32;
                        }
                    }
                }
                st.prev_xp = Some((new_lvl, new_prog, new_total));
            }

            // While Inventory / Chest / Crafting / Pause / Chat is open, sync silently
            if !playing {
                st.snapshot = Some(new_counts.clone());
                return;
            }

            let prev = st.snapshot.as_ref().unwrap();

            // Record bucket transformations (handles same-tick AND 1-2 tick delayed server packets)
            let old_empty = prev.get("minecraft:bucket").copied().unwrap_or(0);
            let new_empty = new_counts.get("minecraft:bucket").copied().unwrap_or(0);
            let lost_empty = old_empty.saturating_sub(new_empty);
            if lost_empty > 0 {
                st.suppress_filled_buckets = st.suppress_filled_buckets.saturating_add(lost_empty);
                st.suppress_filled_ttl = BUCKET_WINDOW_TICKS;
            }

            let mut lost_filled: u32 = 0;
            for (id, &old_c) in prev {
                if is_filled_bucket(id) {
                    let new_c = new_counts.get(id).copied().unwrap_or(0);
                    lost_filled = lost_filled.saturating_add(old_c.saturating_sub(new_c));
                }
            }
            if lost_filled > 0 {
                st.suppress_empty_buckets = st.suppress_empty_buckets.saturating_add(lost_filled);
                st.suppress_empty_ttl = BUCKET_WINDOW_TICKS;
            }

            let mut deltas: Vec<(String, u32)> = Vec::new();
            for (item_id, &new_c) in new_counts {
                let old_c = prev.get(item_id).copied().unwrap_or(0);
                if new_c <= old_c {
                    continue;
                }
                let mut delta = new_c - old_c;

                if cfg.is_default_blacklisted(item_id)
                    || st.custom_blacklist.iter().any(|b| b == item_id)
                {
                    continue;
                }
                if !cfg.show_arrows && is_arrow(item_id) {
                    continue;
                }

                // Suppress filled bucket scoops matching a recent empty bucket loss
                if is_filled_bucket(item_id) && st.suppress_filled_buckets > 0 {
                    let cancel = delta.min(st.suppress_filled_buckets);
                    st.suppress_filled_buckets -= cancel;
                    delta -= cancel;
                } else if item_id == "minecraft:bucket" && st.suppress_empty_buckets > 0 {
                    // Suppress empty bucket returned from pouring out a filled bucket
                    let cancel = delta.min(st.suppress_empty_buckets);
                    st.suppress_empty_buckets -= cancel;
                    delta -= cancel;
                }

                if delta > 0 {
                    deltas.push((item_id.clone(), delta));
                }
            }

            st.snapshot = Some(new_counts.clone());
            (now, deltas, xp_gain)
        };

        if raw_deltas.is_empty() && xp_delta == 0 {
            return;
        }

        // Resolve hover_name + rarity ONLY for items that actually increased (outside the lock)
        let samples = gathered.map(|(_, s)| s).unwrap_or_default();
        let mut resolved: Vec<((String, String), String, ItemStack, Rarity, u32)> = Vec::new();
        for (item_id, delta) in raw_deltas {
            let Some(stack) = samples.get(&item_id) else {
                continue;
            };
            let mut name = host.hover_name(stack);
            if name.trim().is_empty() {
                name = item_id
                    .split(':')
                    .next_back()
                    .unwrap_or(&item_id)
                    .replace('_', " ");
            }
            let rarity = detect_rarity(host, stack, &item_id);
            resolved.push(((item_id, name.clone()), name, stack.clone(), rarity, delta));
        }

        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        for (key, name, stack, rarity, delta) in resolved {
            if cfg.combine_entries
                && let Some(existing) = st.entries.iter_mut().find(|e| e.key == key)
            {
                existing.added = existing.added.saturating_add(delta);
                existing.kind = EntryKind::Item { stack, rarity };
                existing.updated_tick = now;
            } else {
                st.entries.push(PickupEntry {
                    key,
                    name,
                    kind: EntryKind::Item { stack, rarity },
                    added: delta,
                    updated_tick: now,
                });
            }
        }

        if xp_delta > 0 && cfg.show_experience {
            let xp_key = (XP_ENTRY_ID.to_owned(), "Experience".to_owned());
            if cfg.combine_entries
                && let Some(existing) = st.entries.iter_mut().find(|e| e.key == xp_key)
            {
                existing.added = existing.added.saturating_add(xp_delta);
                existing.updated_tick = now;
            } else {
                st.entries.push(PickupEntry {
                    key: xp_key,
                    name: "Experience".to_owned(),
                    kind: EntryKind::Xp,
                    added: xp_delta,
                    updated_tick: now,
                });
            }
        }

        if st.entries.len() > cfg.max_entries {
            let excess = st.entries.len() - cfg.max_entries;
            st.entries.drain(0..excess);
        }
    }

    /// Drawn on `minecraft:hotbar` without gating on `host.playing()`:
    /// stays visible behind Chat, Pause Menu, and Inventory, and hides on F1.
    fn gui_layer_post(&self, host: &dyn ClientHost, event: &mut GuiLayerPostEvent<'_>) {
        if event.layer != "minecraft:hotbar" || !host.on(ID) || host.local_player().is_none() {
            return;
        }

        let cfg = Config::from_host(host);
        let display_ticks = cfg.display_ticks();

        let (now, entries) = {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.entries.is_empty() {
                return;
            }
            (st.tick, st.entries.clone())
        };

        let draw = &mut *event.draw;
        let size = draw.size();
        let scale = cfg.scale;
        let margin = (BASE_MARGIN * scale).round();
        let icon_size = if cfg.draw_sprites {
            (BASE_ICON_SIZE * scale).round()
        } else {
            0.0
        };
        let icon_gap = if cfg.draw_sprites {
            (BASE_ICON_GAP * scale).round()
        } else {
            0.0
        };
        let pad_x = (BASE_BG_PAD_X * scale).round();
        let row_h = (BASE_ROW_H * scale).round().max(10.0);
        let row_gap = (BASE_ROW_GAP * scale).round().max(1.0);
        let step_y = row_h + row_gap;
        let text_offset_y = ((row_h - 8.0) / 2.0).round();
        let icon_offset_y = ((row_h - icon_size) / 2.0).round();

        let is_top = cfg.screen_corner.is_top();
        let is_left = cfg.screen_corner.is_left();

        for (idx, entry) in entries.iter().rev().enumerate() {
            let age = now.saturating_sub(entry.updated_tick);
            if age >= display_ticks {
                continue;
            }

            let y = if is_top {
                margin + cfg.offset_y + idx as f32 * step_y
            } else {
                size[1] - margin - row_h - cfg.offset_y - idx as f32 * step_y
            };

            if y < margin || y + row_h > size[1] - margin {
                break;
            }

            let remaining = display_ticks.saturating_sub(age);
            let alpha = if remaining <= FADE_TICKS {
                (remaining as f32 / FADE_TICKS as f32).clamp(0.0, 1.0)
            } else {
                1.0
            };
            if alpha <= 0.03 {
                continue;
            }

            let label = format!("{}x {}", entry.added, entry.name);
            let text_w = draw.text_width(&label);
            let base_color = match &entry.kind {
                EntryKind::Item { rarity, .. } => {
                    rarity.color(cfg.default_color, cfg.ignore_rarity)
                }
                EntryKind::Xp => {
                    if cfg.ignore_rarity {
                        cfg.default_color
                    } else {
                        COLOR_XP
                    }
                }
            };
            let text_color = with_alpha(alpha, base_color);

            let (text_x, icon_x, bg_x, bg_w) = if is_left {
                let edge_x = margin + cfg.offset_x;
                let tx = edge_x + icon_size + icon_gap;
                let w = icon_size + icon_gap + text_w + pad_x * 2.0;
                (tx, edge_x, edge_x - pad_x, w)
            } else {
                let edge_x = size[0] - margin - cfg.offset_x;
                let ix = edge_x - icon_size;
                let tx = ix - icon_gap - text_w;
                let w = text_w + icon_gap + icon_size + pad_x * 2.0;
                (tx, ix, tx - pad_x, w)
            };

            if cfg.draw_background && cfg.background_opacity > 0.0 {
                let bg_color = with_alpha(alpha * cfg.background_opacity, 0xFF00_0000);
                draw.fill([bg_x, y, bg_w, row_h], bg_color);
            }

            draw.text(&label, [text_x, y + text_offset_y], text_color, true);

            if cfg.draw_sprites {
                match &entry.kind {
                    EntryKind::Item { stack, .. } if alpha >= 0.15 => {
                        draw.item_stack(stack, [icon_x, y + icon_offset_y], icon_size);
                    }
                    EntryKind::Xp => {
                        draw_xp_orb(draw, icon_x, y + icon_offset_y, icon_size, alpha);
                    }
                    _ => {}
                }
            }
        }
    }
}