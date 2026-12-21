mod config;

use std::collections::HashMap;
use std::sync::Mutex;

use config::Config;
use mod_api::{
    self, ClientHost, ClientTickPostEvent, Command, CommandEvent, ComponentId, EquipmentSlot,
    Flow, GuiLayerPostEvent, Hooks, Host, ItemResource, ItemStack, RegisterClientCommandsEvent,
    Registrar, RegistrationContext, SettingSpec, Tag, Text,
};

const ID: &str = "pickup_notifier";
const COMMANDS: [&str; 2] = ["pickupnotifier", "pun"];
const BASE_MARGIN: f32 = 6.0;
const BASE_ICON_SIZE: f32 = 12.0;
const BASE_ROW_H: f32 = 13.0;
const BASE_ROW_GAP: f32 = 2.0;
const BASE_ICON_GAP: f32 = 4.0;
const FADE_TICKS: u64 = 16; // Smooth 0.8s fade-out

const COLOR_UNCOMMON_RARE: u32 = 0xFF55_FFFF; // Aqua / Cyan
const COLOR_EPIC: u32 = 0xFFFF_55FF;          // Light Purple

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
struct PickupEntry {
    key: (String, String),
    name: String,
    stack: ItemStack,
    added: u32,
    rarity: Rarity,
    updated_tick: u64,
}

#[derive(Default)]
struct State {
    tick: u64,
    warmup_ticks: u8,
    screen_cooldown: u8,
    snapshot: Option<HashMap<(String, String), u32>>,
    entries: Vec<PickupEntry>,
    /// Custom item IDs added at runtime via `/pickupnotifier blacklist add <id>` (session memory).
    custom_blacklist: Vec<String>,
}

#[derive(Default)]
struct PickupNotifier {
    state: Mutex<State>,
}

fn own_command(command: &str) -> Option<&'static str> {
    let name = command.split_whitespace().next()?;
    COMMANDS.into_iter().find(|c| c.eq_ignore_ascii_case(name))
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

fn active_toggle_blacklist(cfg: &Config) -> Vec<&'static str> {
    let mut out = Vec::new();
    if cfg.bl_cobblestone {
        out.push("minecraft:cobblestone");
        out.push("minecraft:cobbled_deepslate");
    }
    if cfg.bl_dirt {
        out.push("minecraft:dirt");
    }
    if cfg.bl_stones {
        out.push("minecraft:granite");
        out.push("minecraft:diorite");
        out.push("minecraft:andesite");
    }
    if cfg.bl_gravel_sand {
        out.push("minecraft:gravel");
        out.push("minecraft:sand");
        out.push("minecraft:red_sand");
    }
    if cfg.bl_netherrack {
        out.push("minecraft:netherrack");
    }
    if cfg.bl_rotten_flesh {
        out.push("minecraft:rotten_flesh");
    }
    if cfg.bl_spider_eye {
        out.push("minecraft:spider_eye");
    }
    if cfg.bl_bone {
        out.push("minecraft:bone");
    }
    if cfg.bl_string {
        out.push("minecraft:string");
    }
    if cfg.bl_wheat_seeds {
        out.push("minecraft:wheat_seeds");
    }
    out
}

fn is_arrow(item_id: &str) -> bool {
    matches!(
        item_id,
        "minecraft:arrow" | "minecraft:spectral_arrow" | "minecraft:tipped_arrow"
    )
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

fn gather_inventory(
    host: &dyn ClientHost,
) -> Option<HashMap<(String, String), (u32, String, ItemStack, Rarity)>> {
    let player = host.local_player()?;
    let world: &dyn Host = host;
    let mut stacks = player.inventory(world)?;
    if let Some(living) = host.living(player.entity())
        && let Some(off) = living.equipment(world, EquipmentSlot::OffHand)
    {
        stacks.push(off);
    }

    let mut map: HashMap<(String, String), (u32, String, ItemStack, Rarity)> = HashMap::new();
    for stack in stacks {
        let item_id = stack.item().id(world);
        if item_id == "minecraft:air" {
            continue;
        }
        let mut name = host.hover_name(&stack);
        if name.trim().is_empty() {
            name = item_id
                .split(':')
                .next_back()
                .unwrap_or(&item_id)
                .replace('_', " ");
        }
        let key = (item_id.clone(), name.clone());
        let cnt = stack.count();
        map.entry(key)
            .and_modify(|e| e.0 = e.0.saturating_add(cnt))
            .or_insert_with(|| {
                let rarity = detect_rarity(world, &stack, &item_id);
                (cnt, name, stack, rarity)
            });
    }
    Some(map)
}

fn with_alpha(alpha: f32, argb: u32) -> u32 {
    let orig_a = ((argb >> 24) & 0xFF) as f32;
    let new_a = (orig_a * alpha.clamp(0.0, 1.0)).round() as u32;
    (new_a << 24) | (argb & 0x00FF_FFFF)
}

#[mod_api::horizon_mod]
impl Hooks for PickupNotifier {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let specs = [
            // Display & Position
            SettingSpec::range(
                "screen_corner",
                "Corner (0=TL 1=TR 2=BL 3=BR)",
                0.0,
                3.0,
                1.0,
                3.0,
            ),
            SettingSpec::range("offset_x", "Horizontal Offset (X)", -300.0, 300.0, 1.0, 0.0),
            SettingSpec::range("offset_y", "Vertical Offset (Y)", -300.0, 300.0, 1.0, 0.0),
            SettingSpec::range("scale", "Scale (Icons & Spacing)", 0.5, 2.0, 0.1, 1.0),
            SettingSpec::range("max_entries", "Max Visible Rows", 1.0, 25.0, 1.0, 12.0),
            // Content & Styling
            SettingSpec::toggle("draw_sprites", "Show Item Icons", true),
            SettingSpec::range(
                "default_color",
                "Default Color (0=White 1=Aqua 2=Gray 3=Green 4=Yellow 5=Gold 6=Purple)",
                0.0,
                6.0,
                1.0,
                0.0,
            ),
            SettingSpec::toggle("ignore_rarity", "Ignore Item Rarity Colors", false),
            SettingSpec::toggle("show_experience", "Show Experience (Config Ready)", true),
            SettingSpec::toggle("show_arrows", "Show Recovered Arrows", true),
            SettingSpec::toggle("combine_entries", "Combine Repeated Pickups", true),
            SettingSpec::range("display_duration", "Display Duration (Seconds)", 1.0, 15.0, 0.5, 5.0),
            // In-Game Blacklist Toggles (persisted automatically by Horizon)
            SettingSpec::toggle("bl_cobblestone", "Blacklist: Cobblestone / Cobbled Deepslate", false),
            SettingSpec::toggle("bl_dirt", "Blacklist: Dirt", false),
            SettingSpec::toggle("bl_stones", "Blacklist: Granite / Diorite / Andesite", false),
            SettingSpec::toggle("bl_gravel_sand", "Blacklist: Gravel / Sand", false),
            SettingSpec::toggle("bl_netherrack", "Blacklist: Netherrack", false),
            SettingSpec::toggle("bl_rotten_flesh", "Blacklist: Rotten Flesh", false),
            SettingSpec::toggle("bl_spider_eye", "Blacklist: Spider Eye", false),
            SettingSpec::toggle("bl_bone", "Blacklist: Bone", false),
            SettingSpec::toggle("bl_string", "Blacklist: String", false),
            SettingSpec::toggle("bl_wheat_seeds", "Blacklist: Wheat Seeds", false),
        ];
        for spec in specs {
            let _ = r.register_setting(spec);
        }
    }

    /// Registers `/pickupnotifier` and `/pun` for chat tab-completion.
    fn register_client_commands(
        &self,
        _: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        event
            .commands
            .extend(COMMANDS.into_iter().map(Command::new));
    }

    /// Handles `/pickupnotifier` (and `/pun`) `blacklist <add|remove|list|clear> [item_id]`.
    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        if own_command(event.command).is_none() || !host.on(ID) {
            return Flow::Continue;
        }

        let parts: Vec<&str> = event.command.split_whitespace().collect();
        let cfg = Config::from_host(host);

        let reply = match parts.as_slice() {
            [_, sub, action, raw_id]
                if sub.eq_ignore_ascii_case("blacklist") && action.eq_ignore_ascii_case("add") =>
            {
                match normalize_item_id(raw_id) {
                    Some(id) => {
                        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                        if st.custom_blacklist.iter().any(|b| b == &id) {
                            format!("Already blacklisted: {id}")
                        } else {
                            st.custom_blacklist.push(id.clone());
                            st.entries.retain(|e| e.key.0 != id);
                            format!("Blacklisted: {id} (session only)")
                        }
                    }
                    None => "Invalid item ID.".to_owned(),
                }
            }
            [_, sub, action, raw_id]
                if sub.eq_ignore_ascii_case("blacklist")
                    && action.eq_ignore_ascii_case("remove") =>
            {
                match normalize_item_id(raw_id) {
                    Some(id) => {
                        let removed = {
                            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                            let before = st.custom_blacklist.len();
                            st.custom_blacklist.retain(|b| b != &id);
                            st.custom_blacklist.len() != before
                        };
                        if removed {
                            if cfg.is_blacklisted(&id) {
                                format!(
                                    "Removed from command blacklist: {id} (still hidden by mod toggle or DEFAULT_BLACKLIST)"
                                )
                            } else {
                                format!("Removed: {id}")
                            }
                        } else if cfg.is_blacklisted(&id) {
                            format!(
                                "{id} is blacklisted via Options > Mods toggle or DEFAULT_BLACKLIST, not the command list."
                            )
                        } else {
                            format!("Item not found in blacklist: {id}")
                        }
                    }
                    None => "Invalid item ID.".to_owned(),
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
                for item in active_toggle_blacklist(&cfg) {
                    let s = item.to_owned();
                    if !all.contains(&s) {
                        all.push(s);
                    }
                }
                for item in &custom {
                    if !all.contains(item) {
                        all.push(item.clone());
                    }
                }
                if all.is_empty() {
                    "Blacklist is empty.".to_owned()
                } else {
                    format!("Blacklisted ({}): {}", all.len(), all.join(", "))
                }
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
                format!("Cleared {count} custom blacklisted item(s).")
            }
            _ => "Usage: /pickupnotifier blacklist <add|remove|list|clear> [item_id] (alias: /pun)"
                .to_owned(),
        };

        let _ = host.chat_line(Text::literal(reply));
        Flow::Cancel
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        if !host.on(ID) {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.entries.clear();
            st.snapshot = None;
            st.warmup_ticks = 10;
            return;
        }

        let cfg = Config::from_host(host);
        let display_ticks = cfg.display_ticks();
        let playing = host.playing();

        let current_inv = if host.local_player().is_some() {
            gather_inventory(host)
        } else {
            None
        };

        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.tick = st.tick.saturating_add(1);
        let now = st.tick;

        st.entries
            .retain(|e| now.saturating_sub(e.updated_tick) < display_ticks);

        let Some(inv_map) = current_inv else {
            st.snapshot = None;
            st.warmup_ticks = 10;
            st.screen_cooldown = 0;
            st.entries.clear();
            return;
        };

        let new_counts: HashMap<(String, String), u32> =
            inv_map.iter().map(|(k, v)| (k.clone(), v.0)).collect();

        if st.snapshot.is_none() || st.warmup_ticks > 0 {
            st.warmup_ticks = st.warmup_ticks.saturating_sub(1);
            st.snapshot = Some(new_counts);
            return;
        }

        if !playing {
            st.screen_cooldown = 3;
            st.snapshot = Some(new_counts);
            return;
        }

        if st.screen_cooldown > 0 {
            st.screen_cooldown -= 1;
            st.snapshot = Some(new_counts);
            return;
        }

        let mut added_items: Vec<((String, String), u32, String, ItemStack, Rarity)> = Vec::new();
        if let Some(prev) = st.snapshot.as_ref() {
            for (key, (count, name, stack, rarity)) in &inv_map {
                let old_count = prev.get(key).copied().unwrap_or(0);
                if *count <= old_count {
                    continue;
                }
                let item_id = key.0.as_str();
                if cfg.is_blacklisted(item_id) || st.custom_blacklist.iter().any(|b| b == item_id) {
                    continue;
                }
                if !cfg.show_arrows && is_arrow(item_id) {
                    continue;
                }
                added_items.push((
                    key.clone(),
                    *count - old_count,
                    name.clone(),
                    stack.clone(),
                    *rarity,
                ));
            }
        }
        st.snapshot = Some(new_counts);

        for (key, delta, name, stack, rarity) in added_items {
            if cfg.combine_entries
                && let Some(existing) = st.entries.iter_mut().find(|e| e.key == key)
            {
                existing.added = existing.added.saturating_add(delta);
                existing.stack = stack;
                existing.rarity = rarity;
                existing.updated_tick = now;
            } else {
                st.entries.push(PickupEntry {
                    key,
                    name,
                    stack,
                    added: delta,
                    rarity,
                    updated_tick: now,
                });
            }
        }

        if st.entries.len() > cfg.max_entries {
            let excess = st.entries.len() - cfg.max_entries;
            st.entries.drain(0..excess);
        }
    }

    /// Drawn on `minecraft:hotbar` so it hides on F1 and renders cleanly *behind*
    /// open inventories, chat, pause menus, and other full screens.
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
            let text_color = with_alpha(alpha, entry.rarity.color(cfg.default_color, cfg.ignore_rarity));

            let (text_x, icon_x) = if is_left {
                let edge_x = margin + cfg.offset_x;
                (edge_x + icon_size + icon_gap, edge_x)
            } else {
                let edge_x = size[0] - margin - cfg.offset_x;
                let ix = edge_x - icon_size;
                (ix - icon_gap - text_w, ix)
            };

            draw.text(&label, [text_x, y + text_offset_y], text_color, true);

            if cfg.draw_sprites && alpha >= 0.15 {
                draw.item_stack(&entry.stack, [icon_x, y + icon_offset_y], icon_size);
            }
        }
    }
}