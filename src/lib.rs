//! Client-side Pick Up Notifier mod for Horizon (Minecraft 26.3 in Rust),
//! built as a sandboxed WebAssembly `.hmod`.

pub mod config;
pub mod tracker;

use std::sync::Mutex;

use mod_api::{
    self, ClientHost, ClientLevelUnloadEvent, ClientTakeItemEntityEvent, ClientTickPostEvent,
    ConfigFile, ConfigKind, ConfigLoadingEvent, ConfigReloadingEvent, DrawContext, Host,
    HostSide, Hooks, Identifier, ItemRarity as ApiRarity, RegisterConfigsEvent, RenderGuiPostEvent,
};

use crate::config::{CONFIG_FILE_NAME, Config};
use crate::tracker::{ItemRarity, NotificationEntry, PickupEvent, PickupKind, PickupTracker, argb};

const MOD_ID: &str = "pick_up_notifier";

#[derive(Default)]
struct ModState {
    config: Config,
    tracker: PickupTracker,
}

#[derive(Default)]
pub struct PickUpNotifier {
    state: Mutex<ModState>,
}

impl PickUpNotifier {
    fn apply_config(&self, file: &ConfigFile) {
        if file.mod_id != MOD_ID || file.file != CONFIG_FILE_NAME {
            return;
        }
        let parsed = Config::from_toml(&file.text);
        for warning in &parsed.warnings {
            eprintln!("[{MOD_ID}] config warning: {warning}");
        }
        if let Ok(mut state) = self.state.lock() {
            state.config = parsed.config;
        }
    }
}

#[mod_api::horizon_mod]
impl Hooks for PickUpNotifier {
    fn register_configs(&self, _host: HostSide<'_>, event: &mut RegisterConfigsEvent<'_>) {
        event.configs.push(mod_api::Config {
            mod_id: MOD_ID.to_string(),
            kind: ConfigKind::Client,
            file: CONFIG_FILE_NAME.to_string(),
            default: Config::default_toml(),
        });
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
        let Some(entity_type) = event.collected.kind(host) else {
            return;
        };
        let type_id = entity_type.id(host);
        let pickup = match type_id.as_str() {
            "minecraft:item" => {
                let Some(item_entity) = host.item_entity(event.collected) else {
                    return;
                };
                let Some(stack) = item_entity.stack(host) else {
                    return;
                };
                let item_id = stack.item().id(host);
                let count = if event.amount > 0 {
                    event.amount as u32
                } else {
                    stack.count()
                };
                let rarity = map_rarity(stack.rarity(host));
                PickupEvent::new(PickupKind::item(&item_id, None, rarity), count)
            }
            "minecraft:experience_orb" => {
                let amount = event.amount.max(1) as u32;
                PickupEvent::new(PickupKind::Xp, amount)
            }
            "minecraft:arrow" | "minecraft:spectral_arrow" | "minecraft:trident" => {
                let count = event.amount.max(1) as u32;
                PickupEvent::new(PickupKind::arrow(&type_id, None), count)
            }
            _ => return,
        };

        if let Ok(mut state) = self.state.lock() {
            let config = state.config.clone();
            state.tracker.record(pickup, &config);
        }
    }

    fn client_tick_post(&self, _host: &mut dyn ClientHost, _event: &mut ClientTickPostEvent) {
        if let Ok(mut state) = self.state.lock() {
            state.tracker.tick();
        }
    }

    fn client_level_unload(
        &self,
        _host: &mut dyn ClientHost,
        _event: &mut ClientLevelUnloadEvent<'_>,
    ) {
        if let Ok(mut state) = self.state.lock() {
            state.tracker.clear();
        }
    }

    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        let (config, entries): (Config, Vec<NotificationEntry>) = {
            let Ok(state) = self.state.lock() else {
                return;
            };
            let ordered = state
                .tracker
                .visible_entries(state.config.anchor)
                .into_iter()
                .cloned()
                .collect();
            (state.config.clone(), ordered)
        };

        if entries.is_empty() {
            return;
        }

        draw_notifications(host, event.draw, &config, &entries);
    }
}

fn map_rarity(rarity: ApiRarity) -> ItemRarity {
    match rarity {
        ApiRarity::Common => ItemRarity::Common,
        ApiRarity::Uncommon => ItemRarity::Uncommon,
        ApiRarity::Rare => ItemRarity::Rare,
        ApiRarity::Epic => ItemRarity::Epic,
    }
}

fn draw_notifications(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    config: &Config,
    entries: &[NotificationEntry],
) {
    let [gui_w, gui_h] = draw.size();
    let scale = config.scale;
    let pad_x = 5.0 * scale;
    let pad_y = 3.0 * scale;
    let accent_w = 2.0 * scale;
    let icon_size = if config.show_icons { 12.0 * scale } else { 0.0 };
    let icon_gap = if config.show_icons { 4.0 * scale } else { 0.0 };
    let text_h = 8.0 * scale;
    let row_h = icon_size.max(text_h) + pad_y * 2.0;
    let row_gap = 2.0 * scale;

    let count = entries.len() as f32;
    let total_h = count * row_h + (count - 1.0).max(0.0) * row_gap;
    let mut y = if config.anchor.is_bottom() {
        gui_h - config.offset_y as f32 - total_h
    } else {
        config.offset_y as f32
    };

    for entry in entries {
        let alpha = entry.alpha();
        if alpha <= 0.01 {
            y += row_h + row_gap;
            continue;
        }

        let label = entry.formatted_label();
        let text_w = draw.text_width(&label) * scale;
        let has_leading_icon = config.show_icons;
        let content_w = if has_leading_icon {
            icon_size + icon_gap + text_w
        } else {
            text_w
        };
        let box_w = accent_w + pad_x + content_w + pad_x;
        let x = if config.anchor.is_right() {
            gui_w - config.offset_x as f32 - box_w
        } else {
            config.offset_x as f32
        };

        let accent_rgb = entry.kind.text_color_rgb();
        if config.show_background {
            draw.fill([x, y, box_w, row_h], argb(0x101010, alpha * 0.68));
            let accent_x = if config.anchor.is_right() {
                x + box_w - accent_w
            } else {
                x
            };
            draw.fill([accent_x, y, accent_w, row_h], argb(accent_rgb, alpha * 0.90));
        }

        let mut cursor_x = if config.anchor.is_right() {
            x + pad_x
        } else {
            x + accent_w + pad_x
        };

        if config.show_icons {
            let icon_y = y + (row_h - icon_size) * 0.5;
            match &entry.kind {
                PickupKind::Xp => {
                    let orb_pad = 2.0 * scale;
                    let orb_size = (icon_size - orb_pad * 2.0).max(2.0);
                    draw.fill_gradient(
                        [cursor_x + orb_pad, icon_y + orb_pad, orb_size, orb_size],
                        argb(0xE8FF66, alpha),
                        argb(0x42B814, alpha),
                    );
                }
                PickupKind::Item { id, .. } | PickupKind::Arrow { id, .. } => {
                    if let Ok(ident) = Identifier::parse(id)
                        && let Some(item_key) = host.item_key(&ident)
                    {
                        let _ = draw.item(item_key, [cursor_x, icon_y], icon_size);
                    }
                }
            }
            cursor_x += icon_size + icon_gap;
        }

        let text_y = y + (row_h - text_h) * 0.5;
        draw.text_scaled(
            &label,
            [cursor_x, text_y],
            argb(accent_rgb, alpha),
            true,
            scale,
        );

        y += row_h + row_gap;
    }
}