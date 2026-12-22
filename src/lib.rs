//! Client-side Pick Up Notifier mod for Horizon (Minecraft 26.3 in Rust),
//! built as a sandboxed WebAssembly `.hmod`.

pub mod config;
pub mod tracker;

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard};

use mod_api::{
    self, ClientHost, ClientLevelUnloadEvent, ClientTakeItemEntityEvent, ClientTickPostEvent,
    ConfigFile, ConfigKind, ConfigLoadingEvent, ConfigReloadingEvent, Corner, DrawContext,
    HostSide, Hooks, Identifier, ItemKey, ItemRarity as ApiRarity, ItemResource, ItemStack,
    RegisterConfigsEvent, Registrar, RegistrationContext, RenderGuiPostEvent, SettingChangedEvent,
    SettingSpec, SettingValue,
};

use crate::config::{
    Anchor, CONFIG_FILE_NAME, Config, DisplayAmount, EntryBackground, MAX_ICON_SIZE, MAX_SCALE,
    MIN_ICON_SIZE, MIN_SCALE,
};
use crate::tracker::{
    ItemRarity, NotificationEntry, PickupEvent, PickupKind, PickupTracker, argb,
    rarity_for_item_id,
};

/// Must match `id` in `horizon-mod.toml`.
const MOD_ID: &str = "pickup_notifier";

const CAT_BEHAVIOR: &str = "pickup_notifier.category.behavior";
const CAT_DISPLAY: &str = "pickup_notifier.category.display";
const CAT_APPEARANCE: &str = "pickup_notifier.category.appearance";
const CAT_FILTERS: &str = "pickup_notifier.category.filters";

#[derive(Default)]
struct ModState {
    config: Config,
    tracker: PickupTracker,
    /// Single-item snapshots keyed by `NotificationEntry::seq` for glint/dye/trim icons.
    icon_stacks: HashMap<u64, ItemStack>,
    synced_host_settings: bool,
    logged_first_render: bool,
    logged_first_draw: bool,
}

impl ModState {
    fn prune_icon_stacks(&mut self) {
        let active: HashSet<u64> = self
            .tracker
            .visible_entries(self.config.anchor)
            .into_iter()
            .map(|entry| entry.seq)
            .collect();
        self.icon_stacks.retain(|seq, _| active.contains(seq));
    }
}

#[derive(Default)]
pub struct PickUpNotifier {
    state: Mutex<ModState>,
}

impl PickUpNotifier {
    fn lock_state(&self) -> MutexGuard<'_, ModState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn apply_config(&self, file: &ConfigFile) {
        if file.mod_id != MOD_ID || file.kind != ConfigKind::Client {
            return;
        }
        let parsed = Config::from_toml(&file.text);
        for warning in &parsed.warnings {
            eprintln!("[{MOD_ID}] config warning: {warning}");
        }
        let cfg = parsed.config.clone();
        {
            let mut state = self.lock_state();
            if state.synced_host_settings {
                state.config.ignore_items = parsed.config.ignore_items;
                state.config.allow_items = parsed.config.allow_items;
                state.config.disable_in_creative = parsed.config.disable_in_creative;
            } else {
                state.config = parsed.config;
            }
        }
        eprintln!(
            "[{MOD_ID}] config loaded: file={} anchor={} bg={} max={} scale={:.2} icons={}",
            file.file,
            cfg.anchor.as_str(),
            cfg.entry_background.as_str(),
            cfg.max_entries,
            cfg.scale,
            cfg.draw_icons
        );
    }

    fn sync_settings_from_host(&self, host: &dyn ClientHost) {
        // `setting_*` readers carry `#[access(WorldOnly)]` in the Dec 20 SDK and trap if called
        // on the title screen or outside a loaded world. `host.clock()` is `#[access(ClientSetup)]`
        // and returns `Some(...)` only while a client world is active.
        if host.clock().is_none() {
            return;
        }

        let mut state = self.lock_state();
        let cfg = &mut state.config;

        if let Some(v) = host.setting_bool("combine_entries") {
            cfg.combine_entries = v;
        }
        if let Some(v) = host.setting_bool("add_experience_values") {
            cfg.add_experience_values = v;
        }
        if let Some(v) = host.setting_f64("display_time_secs")
            && v.is_finite()
        {
            cfg.display_time_secs = v as f32;
        }
        if let Some(v) = host.setting_f64("fade_duration_secs")
            && v.is_finite()
        {
            cfg.fade_duration_secs = v as f32;
        }
        if let Some(v) = host.setting_f64("move_duration_secs")
            && v.is_finite()
        {
            cfg.move_duration_secs = v as f32;
        }
        if let Some(v) = host.setting_bool("move_out_of_screen") {
            cfg.move_out_of_screen = v;
        }
        if let Some(v) = host.setting_bool("fade_away") {
            cfg.fade_away = v;
        }
        if let Some(v) = host.setting_f64("max_entries")
            && v.is_finite()
        {
            cfg.max_entries = v.round().clamp(1.0, 30.0) as usize;
        }
        if let Some(v) = host.setting_f64("max_height_ratio")
            && v.is_finite()
        {
            cfg.max_height_ratio = v as f32;
        }
        if let Some(v) = host.setting_bool("hide_under_debug") {
            cfg.hide_under_debug = v;
        }

        if let Some(idx) = host.setting_choice("anchor") {
            cfg.anchor = anchor_from_index(idx);
        }
        if let Some(v) = host.setting_f64("offset_x")
            && v.is_finite()
        {
            cfg.offset_x = v.round().clamp(-1000.0, 1000.0) as i32;
        }
        if let Some(v) = host.setting_f64("offset_y")
            && v.is_finite()
        {
            cfg.offset_y = v.round().clamp(-1000.0, 1000.0) as i32;
        }
        if let Some(v) = host.setting_f64("scale")
            && v.is_finite()
        {
            cfg.scale = v as f32;
        }
        if let Some(v) = host.setting_f64("row_spacing")
            && v.is_finite()
        {
            cfg.row_spacing = v.round().clamp(0.0, 24.0) as i32;
        }
        if let Some(v) = host.setting_bool("draw_icons") {
            cfg.draw_icons = v;
        }
        if let Some(v) = host.setting_f64("icon_size")
            && v.is_finite()
        {
            cfg.icon_size = v as f32;
        }
        if let Some(v) = host.setting_bool("display_item_name") {
            cfg.display_item_name = v;
        }
        if let Some(idx) = host.setting_choice("display_amount") {
            cfg.display_amount = display_amount_from_index(idx);
        }
        if let Some(v) = host.setting_bool("display_single_count") {
            cfg.display_single_count = v;
        }
        if let Some(v) = host.setting_bool("amount_prefix") {
            cfg.amount_prefix = v;
        }

        if let Some(idx) = host.setting_choice("entry_background") {
            cfg.entry_background = background_from_index(idx);
        }
        if let Some(v) = host.setting_f64("background_opacity")
            && v.is_finite()
        {
            cfg.background_opacity = v as f32;
        }
        if let Some(v) = host.setting_bool("text_shadow") {
            cfg.text_shadow = v;
        }
        if let Some(rgb) = host.setting_color("default_color") {
            cfg.default_color_rgb = rgb & 0x00FF_FFFF;
        }
        if let Some(v) = host.setting_bool("ignore_rarity") {
            cfg.ignore_rarity = v;
        }
        if let Some(rgb) = host.setting_color("xp_color") {
            cfg.xp_color_rgb = rgb & 0x00FF_FFFF;
        }

        if let Some(v) = host.setting_bool("show_items") {
            cfg.show_items = v;
        }
        if let Some(v) = host.setting_bool("show_xp") {
            cfg.show_xp = v;
        }
        if let Some(v) = host.setting_bool("show_arrows") {
            cfg.show_arrows = v;
        }

        state.config = state.config.normalized();
        state.synced_host_settings = true;
    }

    fn record_pickup(&self, pickup: PickupEvent, icon_stack: Option<ItemStack>, source: &str) {
        let mut state = self.lock_state();
        let config = state.config.clone();
        let has_stack = icon_stack.is_some();
        let recorded = state.tracker.record(pickup.clone(), &config);
        if recorded
            && let Some(stack) = icon_stack
            && let Some(latest_seq) = state
                .tracker
                .visible_entries(config.anchor)
                .into_iter()
                .map(|entry| entry.seq)
                .max()
        {
            state.icon_stacks.insert(latest_seq, stack);
        }
        if recorded {
            state.prune_icon_stacks();
        }
        eprintln!(
            "[{MOD_ID}] pickup ({source}): id={:?} name={} x{} stack={} -> recorded={recorded} active={}",
            pickup.kind.item_id(),
            pickup.kind.display_name(),
            pickup.count,
            has_stack,
            state.tracker.len()
        );
    }
}

fn positive_amount(amount: i32, fallback: u32) -> u32 {
    u32::try_from(amount)
        .ok()
        .filter(|&n| n > 0)
        .unwrap_or(fallback.max(1))
}

fn anchor_from_index(idx: u32) -> Anchor {
    match idx {
        0 => Anchor::TopLeft,
        1 => Anchor::TopRight,
        2 => Anchor::BottomLeft,
        _ => Anchor::BottomRight,
    }
}

fn display_amount_from_index(idx: u32) -> DisplayAmount {
    match idx {
        1 => DisplayAmount::Off,
        _ => DisplayAmount::Text,
    }
}

fn background_from_index(idx: u32) -> EntryBackground {
    match idx {
        1 => EntryBackground::Chat,
        2 => EntryBackground::Pill,
        _ => EntryBackground::None,
    }
}

fn to_api_corner(anchor: Anchor) -> Corner {
    match anchor {
        Anchor::TopLeft => Corner::TopLeft,
        Anchor::TopRight => Corner::TopRight,
        Anchor::BottomLeft => Corner::BottomLeft,
        Anchor::BottomRight => Corner::BottomRight,
    }
}

fn map_api_rarity(rarity: ApiRarity, item_id: &str) -> ItemRarity {
    match rarity {
        ApiRarity::Common => ItemRarity::Common,
        ApiRarity::Uncommon => ItemRarity::Uncommon,
        ApiRarity::Rare => ItemRarity::Rare,
        ApiRarity::Epic => ItemRarity::Epic,
        _ => rarity_for_item_id(item_id),
    }
}

fn add_setting(registrar: &mut dyn Registrar, category: &str, spec: SettingSpec) {
    let key = spec.key.clone();
    if let Err(err) = registrar.register_setting(spec) {
        eprintln!("[{MOD_ID}] failed to register setting `{key}`: {err}");
        return;
    }
    if let Err(err) = registrar.categorize_setting(&key, category) {
        eprintln!("[{MOD_ID}] failed to categorize setting `{key}`: {err}");
    }
}

/// Remove legacy Minecraft `§x` formatting codes from display names.
pub fn strip_formatting_codes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        if ch == '§' {
            let _ = chars.next();
        } else {
            out.push(ch);
        }
    }
    out
}

/// Convert a display name like `"Ender Pearl"` into `"ender_pearl"`.
pub fn slug_from_display_name(raw_name: &str) -> String {
    let cleaned = strip_formatting_codes(raw_name);
    let mut slug = String::new();
    let mut last_underscore = false;
    for ch in cleaned.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_underscore = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_')
            && !slug.is_empty()
            && !last_underscore
        {
            slug.push('_');
            last_underscore = true;
        }
    }
    while slug.ends_with('_') {
        slug.pop();
    }
    slug
}

/// Resolve a real registry item ID from a client entity's display name when `stack` is absent.
/// Falls back to a unique `pickup_unknown:<slug>` ID so distinct items never merge together.
fn resolve_item_id_from_name(host: &dyn ClientHost, raw_name: &str) -> String {
    let cleaned = strip_formatting_codes(raw_name);
    let trimmed = cleaned.trim();
    if trimmed.contains(':') {
        let lower = trimmed.to_ascii_lowercase();
        if let Ok(ident) = Identifier::parse(&lower)
            && host.item_key(&ident).is_some()
        {
            return lower;
        }
    }
    let slug = slug_from_display_name(trimmed);
    if !slug.is_empty() {
        let candidate = format!("minecraft:{slug}");
        if let Ok(ident) = Identifier::parse(&candidate)
            && host.item_key(&ident).is_some()
        {
            return candidate;
        }
        return format!("pickup_unknown:{slug}");
    }
    "pickup_unknown:item".to_string()
}

fn item_pickup_from_entity(
    host: &mut dyn ClientHost,
    event: &ClientTakeItemEntityEvent,
) -> (Option<PickupEvent>, Option<ItemStack>, &'static str) {
    if let Some(item_entity) = host.item_entity(event.collected)
        && let Some(stack) = item_entity.stack(host)
    {
        let item_id = stack.item().id(host);
        if !item_id.trim().is_empty() {
            let count = positive_amount(event.amount, stack.count());
            let resource = ItemResource::of(&stack);
            let rarity = map_api_rarity(resource.rarity(host), &item_id);
            let custom_name = stack.display_name_plain(host);
            let icon_stack = resource.to_stack(1);
            return (
                Some(PickupEvent::new(
                    PickupKind::item(&item_id, custom_name.as_deref(), rarity),
                    count,
                )),
                icon_stack,
                "item_stack",
            );
        }
    }

    let raw_name = event
        .collected
        .name(host)
        .map(|s| strip_formatting_codes(&s))
        .unwrap_or_default();
    let trimmed_name = raw_name.trim();
    let resolved_id = resolve_item_id_from_name(host, trimmed_name);
    let rarity = rarity_for_item_id(&resolved_id);
    let display_name = (!trimmed_name.is_empty()).then_some(trimmed_name);
    let count = positive_amount(event.amount, 1);
    let source = if resolved_id.starts_with("pickup_unknown:") {
        "name_unknown"
    } else {
        "name_resolved"
    };

    (
        Some(PickupEvent::new(
            PickupKind::item(&resolved_id, display_name, rarity),
            count,
        )),
        None,
        source,
    )
}

#[mod_api::horizon_mod]
impl Hooks for PickUpNotifier {
    fn register(&self, registrar: &mut dyn Registrar, _cx: &RegistrationContext) {
        // [behavior]
        add_setting(
            registrar,
            CAT_BEHAVIOR,
            SettingSpec::toggle(
                "combine_entries",
                "pickup_notifier.setting.combine_entries",
                true,
            )
            .tooltip("pickup_notifier.setting.combine_entries.tooltip"),
        );
        add_setting(
            registrar,
            CAT_BEHAVIOR,
            SettingSpec::toggle(
                "add_experience_values",
                "pickup_notifier.setting.add_experience_values",
                true,
            )
            .tooltip("pickup_notifier.setting.add_experience_values.tooltip"),
        );
        add_setting(
            registrar,
            CAT_BEHAVIOR,
            SettingSpec::range(
                "display_time_secs",
                "pickup_notifier.setting.display_time_secs",
                0.5,
                15.0,
                0.5,
                4.0,
            )
            .tooltip("pickup_notifier.setting.display_time_secs.tooltip"),
        );
        add_setting(
            registrar,
            CAT_BEHAVIOR,
            SettingSpec::range(
                "fade_duration_secs",
                "pickup_notifier.setting.fade_duration_secs",
                0.0,
                3.0,
                0.1,
                0.5,
            )
            .tooltip("pickup_notifier.setting.fade_duration_secs.tooltip"),
        );
        add_setting(
            registrar,
            CAT_BEHAVIOR,
            SettingSpec::range(
                "move_duration_secs",
                "pickup_notifier.setting.move_duration_secs",
                0.0,
                1.0,
                0.05,
                0.2,
            )
            .tooltip("pickup_notifier.setting.move_duration_secs.tooltip"),
        );
        add_setting(
            registrar,
            CAT_BEHAVIOR,
            SettingSpec::toggle(
                "move_out_of_screen",
                "pickup_notifier.setting.move_out_of_screen",
                true,
            )
            .tooltip("pickup_notifier.setting.move_out_of_screen.tooltip"),
        );
        add_setting(
            registrar,
            CAT_BEHAVIOR,
            SettingSpec::toggle("fade_away", "pickup_notifier.setting.fade_away", true)
                .tooltip("pickup_notifier.setting.fade_away.tooltip"),
        );
        add_setting(
            registrar,
            CAT_BEHAVIOR,
            SettingSpec::range(
                "max_entries",
                "pickup_notifier.setting.max_entries",
                1.0,
                30.0,
                1.0,
                10.0,
            )
            .tooltip("pickup_notifier.setting.max_entries.tooltip"),
        );
        add_setting(
            registrar,
            CAT_BEHAVIOR,
            SettingSpec::range(
                "max_height_ratio",
                "pickup_notifier.setting.max_height_ratio",
                0.1,
                1.0,
                0.05,
                0.45,
            )
            .tooltip("pickup_notifier.setting.max_height_ratio.tooltip"),
        );
        add_setting(
            registrar,
            CAT_BEHAVIOR,
            SettingSpec::toggle(
                "hide_under_debug",
                "pickup_notifier.setting.hide_under_debug",
                true,
            )
            .tooltip("pickup_notifier.setting.hide_under_debug.tooltip"),
        );

        // [display]
        add_setting(
            registrar,
            CAT_DISPLAY,
            SettingSpec::choice(
                "anchor",
                "pickup_notifier.setting.anchor",
                [
                    "pickup_notifier.anchor.top_left",
                    "pickup_notifier.anchor.top_right",
                    "pickup_notifier.anchor.bottom_left",
                    "pickup_notifier.anchor.bottom_right",
                ],
                3,
            )
            .tooltip("pickup_notifier.setting.anchor.tooltip"),
        );
        add_setting(
            registrar,
            CAT_DISPLAY,
            SettingSpec::range(
                "offset_x",
                "pickup_notifier.setting.offset_x",
                0.0,
                200.0,
                1.0,
                8.0,
            )
            .tooltip("pickup_notifier.setting.offset_x.tooltip"),
        );
        add_setting(
            registrar,
            CAT_DISPLAY,
            SettingSpec::range(
                "offset_y",
                "pickup_notifier.setting.offset_y",
                0.0,
                200.0,
                1.0,
                20.0,
            )
            .tooltip("pickup_notifier.setting.offset_y.tooltip"),
        );
        add_setting(
            registrar,
            CAT_DISPLAY,
            SettingSpec::range(
                "scale",
                "pickup_notifier.setting.scale",
                0.5,
                3.0,
                0.1,
                1.0,
            )
            .tooltip("pickup_notifier.setting.scale.tooltip"),
        );
        add_setting(
            registrar,
            CAT_DISPLAY,
            SettingSpec::range(
                "row_spacing",
                "pickup_notifier.setting.row_spacing",
                0.0,
                12.0,
                1.0,
                2.0,
            )
            .tooltip("pickup_notifier.setting.row_spacing.tooltip"),
        );
        add_setting(
            registrar,
            CAT_DISPLAY,
            SettingSpec::toggle("draw_icons", "pickup_notifier.setting.draw_icons", true)
                .tooltip("pickup_notifier.setting.draw_icons.tooltip"),
        );
        add_setting(
            registrar,
            CAT_DISPLAY,
            SettingSpec::range(
                "icon_size",
                "pickup_notifier.setting.icon_size",
                8.0,
                24.0,
                1.0,
                12.0,
            )
            .tooltip("pickup_notifier.setting.icon_size.tooltip"),
        );
        let _ = registrar.show_setting_when_choice(
            "icon_size",
            "draw_icons",
            SettingValue::Toggle(true),
        );
        add_setting(
            registrar,
            CAT_DISPLAY,
            SettingSpec::toggle(
                "display_item_name",
                "pickup_notifier.setting.display_item_name",
                true,
            )
            .tooltip("pickup_notifier.setting.display_item_name.tooltip"),
        );
        add_setting(
            registrar,
            CAT_DISPLAY,
            SettingSpec::choice(
                "display_amount",
                "pickup_notifier.setting.display_amount",
                [
                    "pickup_notifier.display_amount.text",
                    "pickup_notifier.display_amount.off",
                ],
                0,
            )
            .tooltip("pickup_notifier.setting.display_amount.tooltip"),
        );
        add_setting(
            registrar,
            CAT_DISPLAY,
            SettingSpec::toggle(
                "display_single_count",
                "pickup_notifier.setting.display_single_count",
                true,
            )
            .tooltip("pickup_notifier.setting.display_single_count.tooltip"),
        );
        let _ = registrar.show_setting_when_choice(
            "display_single_count",
            "display_amount",
            SettingValue::Choice(0),
        );
        add_setting(
            registrar,
            CAT_DISPLAY,
            SettingSpec::toggle(
                "amount_prefix",
                "pickup_notifier.setting.amount_prefix",
                true,
            )
            .tooltip("pickup_notifier.setting.amount_prefix.tooltip"),
        );
        let _ = registrar.show_setting_when_choice(
            "amount_prefix",
            "display_amount",
            SettingValue::Choice(0),
        );

        // [appearance]
        add_setting(
            registrar,
            CAT_APPEARANCE,
            SettingSpec::choice(
                "entry_background",
                "pickup_notifier.setting.entry_background",
                [
                    "pickup_notifier.entry_background.none",
                    "pickup_notifier.entry_background.chat",
                    "pickup_notifier.entry_background.pill",
                ],
                0,
            )
            .tooltip("pickup_notifier.setting.entry_background.tooltip"),
        );
        add_setting(
            registrar,
            CAT_APPEARANCE,
            SettingSpec::range(
                "background_opacity",
                "pickup_notifier.setting.background_opacity",
                0.0,
                1.0,
                0.05,
                0.45,
            )
            .tooltip("pickup_notifier.setting.background_opacity.tooltip"),
        );
        add_setting(
            registrar,
            CAT_APPEARANCE,
            SettingSpec::toggle("text_shadow", "pickup_notifier.setting.text_shadow", true)
                .tooltip("pickup_notifier.setting.text_shadow.tooltip"),
        );
        add_setting(
            registrar,
            CAT_APPEARANCE,
            SettingSpec::color(
                "default_color",
                "pickup_notifier.setting.default_color",
                0xFFFFFF,
            )
            .tooltip("pickup_notifier.setting.default_color.tooltip"),
        );
        add_setting(
            registrar,
            CAT_APPEARANCE,
            SettingSpec::toggle(
                "ignore_rarity",
                "pickup_notifier.setting.ignore_rarity",
                false,
            )
            .tooltip("pickup_notifier.setting.ignore_rarity.tooltip"),
        );
        add_setting(
            registrar,
            CAT_APPEARANCE,
            SettingSpec::color("xp_color", "pickup_notifier.setting.xp_color", 0x80FF20)
                .tooltip("pickup_notifier.setting.xp_color.tooltip"),
        );

        // [filters]
        add_setting(
            registrar,
            CAT_FILTERS,
            SettingSpec::toggle("show_items", "pickup_notifier.setting.show_items", true)
                .tooltip("pickup_notifier.setting.show_items.tooltip"),
        );
        add_setting(
            registrar,
            CAT_FILTERS,
            SettingSpec::toggle("show_xp", "pickup_notifier.setting.show_xp", true)
                .tooltip("pickup_notifier.setting.show_xp.tooltip"),
        );
        add_setting(
            registrar,
            CAT_FILTERS,
            SettingSpec::toggle("show_arrows", "pickup_notifier.setting.show_arrows", true)
                .tooltip("pickup_notifier.setting.show_arrows.tooltip"),
        );
    }

    fn setting_changed(&self, host: &mut dyn ClientHost, event: &mut SettingChangedEvent<'_>) {
        if event.mod_id != MOD_ID {
            return;
        }
        if host.clock().is_some() {
            self.sync_settings_from_host(host);
        } else {
            // Outside a world (e.g. Title Screen Options), defer `WorldOnly` setting reads
            // until the first in-world tick so Horizon never traps on `WorldOnly` access.
            self.lock_state().synced_host_settings = false;
        }
        eprintln!("[{MOD_ID}] setting updated: `{}`", event.key);
    }

    fn register_configs(&self, _host: HostSide<'_>, event: &mut RegisterConfigsEvent<'_>) {
        event.configs.push(mod_api::Config::new(
            MOD_ID,
            ConfigKind::Client,
            &Config::default_toml(),
        ));
        eprintln!(
            "[{MOD_ID}] init: registered client config `{CONFIG_FILE_NAME}` (hooks: register, setting_changed, client_take_item_entity, client_tick_post, render_gui_post)"
        );
    }

    fn config_loading(&self, _host: HostSide<'_>, event: &mut ConfigLoadingEvent<'_>) {
        self.apply_config(event.config);
    }

    fn config_reloading(&self, _host: HostSide<'_>, event: &mut ConfigReloadingEvent<'_>) {
        self.apply_config(event.config);
    }

    fn client_take_item_entity(
        &self,
        host: &mut dyn ClientHost,
        event: &mut ClientTakeItemEntityEvent,
    ) {
        if host.clock().is_none() {
            return;
        }

        let Some(entity_type) = event.collected.kind(host) else {
            let (maybe_pickup, icon_stack, source) = item_pickup_from_entity(host, event);
            if let Some(pickup) = maybe_pickup {
                self.record_pickup(pickup, icon_stack, source);
            }
            return;
        };

        let type_id = entity_type.id(host);
        let type_path = type_id
            .split_once(':')
            .map_or(type_id.as_str(), |(_, path)| path);

        let (maybe_pickup, icon_stack, source) = match type_path {
            "item" => item_pickup_from_entity(host, event),
            "experience_orb" => {
                let amount = positive_amount(event.amount, 1);
                (
                    Some(PickupEvent::new(PickupKind::Xp, amount)),
                    None,
                    "xp_orb",
                )
            }
            "arrow" | "spectral_arrow" | "trident" => {
                let count = positive_amount(event.amount, 1);
                (
                    Some(PickupEvent::new(PickupKind::arrow(&type_id, None), count)),
                    None,
                    "arrow",
                )
            }
            _ => return,
        };

        if let Some(pickup) = maybe_pickup {
            self.record_pickup(pickup, icon_stack, source);
        }
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPostEvent) {
        // `client_tick_post` also fires on the title screen; never call `#[access(WorldOnly)]`
        // setting readers until `host.clock().is_some()` confirms a client world is loaded.
        if host.clock().is_none() {
            return;
        }

        let needs_sync = !self.lock_state().synced_host_settings;
        if needs_sync {
            self.sync_settings_from_host(host);
        }

        let mut state = self.lock_state();
        state.tracker.tick();
        state.prune_icon_stacks();
    }

    fn client_level_unload(
        &self,
        _host: &mut dyn ClientHost,
        _event: &mut ClientLevelUnloadEvent<'_>,
    ) {
        let mut state = self.lock_state();
        state.tracker.clear();
        state.icon_stacks.clear();
    }

    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        if host.clock().is_none() {
            return;
        }

        let (config, entries, icon_stacks, should_log_render, should_log_draw): (
            Config,
            Vec<NotificationEntry>,
            HashMap<u64, ItemStack>,
            bool,
            bool,
        ) = {
            let mut state = self.lock_state();
            let log_render = !state.logged_first_render;
            if log_render {
                state.logged_first_render = true;
            }
            let ordered: Vec<NotificationEntry> = state
                .tracker
                .visible_entries(state.config.anchor)
                .into_iter()
                .cloned()
                .collect();
            let log_draw = !ordered.is_empty() && !state.logged_first_draw;
            if log_draw {
                state.logged_first_draw = true;
            }
            let stacks = if ordered.is_empty() {
                HashMap::new()
            } else {
                state.icon_stacks.clone()
            };
            (state.config.clone(), ordered, stacks, log_render, log_draw)
        };

        let [gui_w, gui_h] = event.draw.size();
        if should_log_render {
            eprintln!(
                "[{MOD_ID}] render_gui_post active: gui={gui_w:.0}x{gui_h:.0} anchor={}",
                config.anchor.as_str()
            );
        }

        if entries.is_empty() {
            return;
        }

        if config.hide_under_debug && !host.native_corner_shown(to_api_corner(config.anchor)) {
            return;
        }

        if should_log_draw {
            eprintln!(
                "[{MOD_ID}] drawing {} notification(s) at gui={gui_w:.0}x{gui_h:.0} anchor={}",
                entries.len(),
                config.anchor.as_str()
            );
        }

        draw_notifications(host, event.draw, &config, &entries, &icon_stacks);
    }
}

enum ResolvedIcon<'a> {
    None,
    XpOrb,
    Stack(&'a ItemStack),
    Item(ItemKey),
}

fn resolve_icon<'a>(
    host: &dyn ClientHost,
    config: &Config,
    entry: &NotificationEntry,
    icon_stacks: &'a HashMap<u64, ItemStack>,
) -> ResolvedIcon<'a> {
    if !config.draw_icons {
        return ResolvedIcon::None;
    }
    match &entry.kind {
        PickupKind::Xp => ResolvedIcon::XpOrb,
        PickupKind::Item { id, .. } | PickupKind::Arrow { id, .. } => {
            if let Some(stack) = icon_stacks.get(&entry.seq) {
                return ResolvedIcon::Stack(stack);
            }
            if !id.starts_with("pickup_unknown:")
                && let Ok(ident) = Identifier::parse(id)
                && let Some(key) = host.item_key(&ident)
            {
                return ResolvedIcon::Item(key);
            }
            ResolvedIcon::None
        }
    }
}

fn draw_notifications(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    config: &Config,
    entries: &[NotificationEntry],
    icon_stacks: &HashMap<u64, ItemStack>,
) {
    let [gui_w, gui_h] = draw.size();
    if !gui_w.is_finite() || !gui_h.is_finite() || gui_w <= 0.0 || gui_h <= 0.0 {
        return;
    }

    let scale = if config.scale.is_finite() {
        config.scale.clamp(MIN_SCALE, MAX_SCALE)
    } else {
        1.0
    };
    let has_bg = config.entry_background != EntryBackground::None;
    let pad_x = if has_bg { 4.0 * scale } else { 1.0 * scale };
    let pad_y = if has_bg { 2.0 * scale } else { 1.0 * scale };
    let accent_w = if config.entry_background == EntryBackground::Pill {
        2.0 * scale
    } else {
        0.0
    };
    let icon_size = if config.draw_icons {
        let base_icon = if config.icon_size.is_finite() {
            config.icon_size.clamp(MIN_ICON_SIZE, MAX_ICON_SIZE)
        } else {
            12.0
        };
        base_icon * scale
    } else {
        0.0
    };
    let icon_gap = 4.0 * scale;
    let text_h = 8.0 * scale;
    let row_h = icon_size.max(text_h) + pad_y * 2.0;
    let row_gap = (config.row_spacing.clamp(0, 24) as f32) * scale;
    let step_y = (row_h + row_gap).max(1.0);

    let max_h = (gui_h * config.max_height_ratio.clamp(0.1, 1.0)).max(row_h);
    let max_rows = (((max_h + row_gap) / step_y).floor() as usize)
        .max(1)
        .min(config.max_entries.max(1));
    let visible: &[NotificationEntry] = if entries.len() > max_rows {
        if config.anchor.is_bottom() {
            &entries[entries.len() - max_rows..]
        } else {
            &entries[..max_rows]
        }
    } else {
        entries
    };

    let count = visible.len() as f32;
    let total_h = count * row_h + (count - 1.0).max(0.0) * row_gap;
    let start_y = if config.anchor.is_bottom() {
        gui_h - config.offset_y as f32 - total_h
    } else {
        config.offset_y as f32
    };
    let mut y = start_y.clamp(0.0, (gui_h - total_h).max(0.0)).round();

    for entry in visible {
        let alpha = entry.alpha(config.fade_away);
        if !alpha.is_finite() || alpha <= 0.01 {
            y += step_y.round();
            continue;
        }

        let icon = resolve_icon(host, config, entry, icon_stacks);
        let has_icon = !matches!(icon, ResolvedIcon::None);
        let label = entry.formatted_label(config);
        let raw_text_w = if label.is_empty() {
            0.0
        } else {
            draw.text_width(&label)
        };
        let text_w = if raw_text_w.is_finite() && raw_text_w > 0.0 {
            raw_text_w * scale
        } else {
            0.0
        };
        let content_w = match (has_icon, !label.is_empty()) {
            (true, true) => icon_size + icon_gap + text_w,
            (true, false) => icon_size,
            (false, true) => text_w,
            (false, false) => 0.0,
        };
        if !content_w.is_finite() || content_w <= 0.0 {
            y += step_y.round();
            continue;
        }

        let box_w = accent_w + pad_x + content_w + pad_x;
        let base_x = if config.anchor.is_right() {
            (gui_w - config.offset_x as f32 - box_w).clamp(0.0, (gui_w - box_w).max(0.0))
        } else {
            (config.offset_x as f32).clamp(0.0, (gui_w - box_w).max(0.0))
        };

        let slide = entry.slide_offset_ratio(config.move_duration_secs, config.move_out_of_screen);
        let slide_distance = box_w + config.offset_x.max(0) as f32 + 6.0 * scale;
        let x = if config.anchor.is_right() {
            base_x + slide * slide_distance
        } else {
            base_x - slide * slide_distance
        };
        if !x.is_finite() || !y.is_finite() {
            y += step_y.round();
            continue;
        }

        let text_rgb = entry.kind.text_color_rgb(config);
        let bg_opacity = if config.background_opacity.is_finite() {
            config.background_opacity.clamp(0.0, 1.0)
        } else {
            0.45
        };
        match config.entry_background {
            EntryBackground::None => {}
            EntryBackground::Chat => {
                draw.fill([x, y, box_w, row_h], argb(0x000000, alpha * bg_opacity));
            }
            EntryBackground::Pill => {
                draw.fill([x, y, box_w, row_h], argb(0x080808, alpha * bg_opacity));
                let accent_x = if config.anchor.is_right() {
                    x + box_w - accent_w
                } else {
                    x
                };
                draw.fill([accent_x, y, accent_w, row_h], argb(text_rgb, alpha * 0.90));
            }
        }

        let (text_x, icon_x) = if config.anchor.is_right() {
            let icon_x = x + box_w - accent_w - pad_x - icon_size;
            let text_x = if has_icon {
                icon_x - icon_gap - text_w
            } else {
                x + box_w - accent_w - pad_x - text_w
            };
            (text_x, icon_x)
        } else {
            let icon_x = x + accent_w + pad_x;
            let text_x = if has_icon {
                icon_x + icon_size + icon_gap
            } else {
                icon_x
            };
            (text_x, icon_x)
        };

        if has_icon {
            let icon_y = (y + (row_h - icon_size) * 0.5).round();
            let draw_icon_x = if slide <= 0.001 {
                icon_x.round()
            } else {
                icon_x
            };
            match icon {
                ResolvedIcon::None => {}
                ResolvedIcon::XpOrb => {
                    let orb_pad = 2.0 * scale;
                    let orb_size = (icon_size - orb_pad * 2.0).clamp(2.0, icon_size.max(2.0));
                    draw.fill_gradient(
                        [draw_icon_x + orb_pad, icon_y + orb_pad, orb_size, orb_size],
                        argb(0xE8FF66, alpha),
                        argb(config.xp_color_rgb, alpha),
                    );
                }
                ResolvedIcon::Stack(stack) => {
                    if !draw.item_stack(stack, [draw_icon_x, icon_y], icon_size)
                        && let Some(id) = entry.kind.item_id()
                        && let Ok(ident) = Identifier::parse(id)
                        && let Some(item_key) = host.item_key(&ident)
                    {
                        let _ = draw.item(item_key, [draw_icon_x, icon_y], icon_size);
                    }
                }
                ResolvedIcon::Item(item_key) => {
                    let _ = draw.item(item_key, [draw_icon_x, icon_y], icon_size);
                }
            }
        }

        if !label.is_empty() {
            let text_y = (y + (row_h - text_h) * 0.5).round();
            let draw_text_x = if slide <= 0.001 {
                text_x.round()
            } else {
                text_x
            };
            let color = argb(text_rgb, alpha);
            if (scale - 1.0).abs() < 1e-3 {
                draw.text(&label, [draw_text_x, text_y], color, config.text_shadow);
            } else {
                draw.text_scaled(
                    &label,
                    [draw_text_x, text_y],
                    color,
                    config.text_shadow,
                    scale,
                );
            }
        }

        y += step_y.round();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_legacy_codes_and_builds_item_slugs() {
        assert_eq!(strip_formatting_codes("§bEnder Pearl§r"), "Ender Pearl");
        assert_eq!(slug_from_display_name("Ender Pearl"), "ender_pearl");
        assert_eq!(
            slug_from_display_name("§6Enchanted Golden Apple"),
            "enchanted_golden_apple"
        );
        assert_eq!(
            slug_from_display_name("Iron-Horse Armor"),
            "iron_horse_armor"
        );
    }

    #[test]
    fn positive_amount_handles_zero_negative_and_min() {
        assert_eq!(positive_amount(5, 1), 5);
        assert_eq!(positive_amount(0, 7), 7);
        assert_eq!(positive_amount(-3, 4), 4);
        assert_eq!(positive_amount(i32::MIN, 0), 1);
    }
}