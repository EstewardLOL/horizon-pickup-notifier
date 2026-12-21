//! Client-side Pick Up Notifier mod for Horizon (Minecraft 26.3 in Rust),
//! built as a sandboxed WebAssembly `.hmod`.

pub mod config;
pub mod tracker;

use std::sync::Mutex;

use mod_api::{
    self, ClientHost, ClientLevelUnloadEvent, ClientTakeItemEntityEvent, ClientTickPostEvent,
    ConfigFile, ConfigKind, ConfigLoadingEvent, ConfigReloadingEvent, DrawContext, HostSide, Hooks,
    Identifier, RegisterConfigsEvent, RenderGuiPostEvent,
};

use crate::config::{CONFIG_FILE_NAME, Config};
use crate::tracker::{ItemRarity, NotificationEntry, PickupEvent, PickupKind, PickupTracker, argb};

/// Must match `id` in `horizon-mod.toml`.
const MOD_ID: &str = "pickup_notifier";

#[derive(Default)]
struct ModState {
    config: Config,
    tracker: PickupTracker,
    logged_first_render: bool,
    logged_first_draw: bool,
}

#[derive(Default)]
pub struct PickUpNotifier {
    state: Mutex<ModState>,
}

impl PickUpNotifier {
    fn apply_config(&self, file: &ConfigFile) {
        if file.mod_id != MOD_ID || file.kind != ConfigKind::Client {
            return;
        }
        let parsed = Config::from_toml(&file.text);
        for warning in &parsed.warnings {
            eprintln!("[{MOD_ID}] config warning: {warning}");
        }
        let cfg = parsed.config.clone();
        if let Ok(mut state) = self.state.lock() {
            state.config = parsed.config;
        }
        eprintln!(
            "[{MOD_ID}] config loaded: file={} anchor={} max={} scale={:.2} items={} xp={} arrows={}",
            file.file,
            cfg.anchor.as_str(),
            cfg.max_entries,
            cfg.scale,
            cfg.show_items,
            cfg.show_xp,
            cfg.show_arrows
        );
    }

    fn record_pickup(&self, pickup: PickupEvent, source: &str) {
        if let Ok(mut state) = self.state.lock() {
            let config = state.config.clone();
            let recorded = state.tracker.record(pickup.clone(), &config);
            eprintln!(
                "[{MOD_ID}] pickup detected ({source}): {} x{} -> recorded={recorded} active={}",
                pickup.kind.display_name(),
                pickup.count,
                state.tracker.len()
            );
        }
    }
}

fn item_pickup_from_entity(
    host: &mut dyn ClientHost,
    event: &ClientTakeItemEntityEvent,
) -> (Option<PickupEvent>, &'static str) {
    if let Some(item_entity) = host.item_entity(event.collected) {
        if let Some(stack) = item_entity.stack(host) {
            let item_id = stack.item().id(host);
            let count = if event.amount > 0 {
                event.amount.unsigned_abs()
            } else {
                stack.count().max(1)
            };
            return (
                Some(PickupEvent::new(
                    PickupKind::item(&item_id, None, ItemRarity::Common),
                    count,
                )),
                "item_stack",
            );
        }
        let fallback_name = event.collected.name(host);
        let count = event.amount.max(1).unsigned_abs();
        return (
            Some(PickupEvent::new(
                PickupKind::item("minecraft:item", fallback_name.as_deref(), ItemRarity::Common),
                count,
            )),
            "item_entity_no_stack",
        );
    }

    let fallback_name = event.collected.name(host);
    let count = event.amount.max(1).unsigned_abs();
    (
        Some(PickupEvent::new(
            PickupKind::item("minecraft:item", fallback_name.as_deref(), ItemRarity::Common),
            count,
        )),
        "item_name_fallback",
    )
}

#[mod_api::horizon_mod]
impl Hooks for PickUpNotifier {
    fn register_configs(&self, _host: HostSide<'_>, event: &mut RegisterConfigsEvent<'_>) {
        event.configs.push(mod_api::Config::new(
            MOD_ID,
            ConfigKind::Client,
            &Config::default_toml(),
        ));
        eprintln!(
            "[{MOD_ID}] init: registered client config `{CONFIG_FILE_NAME}` (hooks: client_take_item_entity, client_tick_post, render_gui_post)"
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
        let Some(entity_type) = event.collected.kind(host) else {
            let (maybe_pickup, source) = item_pickup_from_entity(host, event);
            if let Some(pickup) = maybe_pickup {
                self.record_pickup(pickup, source);
            } else {
                eprintln!(
                    "[{MOD_ID}] client_take_item_entity skipped: kind=None amount={}",
                    event.amount
                );
            }
            return;
        };

        let type_id = entity_type.id(host);
        let type_path = type_id
            .split_once(':')
            .map_or(type_id.as_str(), |(_, path)| path);

        let (maybe_pickup, source) = match type_path {
            "item" => item_pickup_from_entity(host, event),
            "experience_orb" => {
                let amount = event.amount.max(1).unsigned_abs();
                (Some(PickupEvent::new(PickupKind::Xp, amount)), "xp_orb")
            }
            "arrow" | "spectral_arrow" | "trident" => {
                let count = event.amount.max(1).unsigned_abs();
                (
                    Some(PickupEvent::new(PickupKind::arrow(&type_id, None), count)),
                    "arrow",
                )
            }
            _ => {
                eprintln!(
                    "[{MOD_ID}] client_take_item_entity ignored entity type `{type_id}` amount={}",
                    event.amount
                );
                return;
            }
        };

        if let Some(pickup) = maybe_pickup {
            self.record_pickup(pickup, source);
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
        let (config, entries, should_log_render, should_log_draw): (
            Config,
            Vec<NotificationEntry>,
            bool,
            bool,
        ) = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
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
            (state.config.clone(), ordered, log_render, log_draw)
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

        if should_log_draw {
            eprintln!(
                "[{MOD_ID}] drawing {} notification(s) at gui={gui_w:.0}x{gui_h:.0} anchor={}",
                entries.len(),
                config.anchor.as_str()
            );
        }

        draw_notifications(host, event.draw, &config, &entries);
    }
}

fn draw_notifications(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    config: &Config,
    entries: &[NotificationEntry],
) {
    let [gui_w, gui_h] = draw.size();
    if !gui_w.is_finite() || !gui_h.is_finite() || gui_w <= 0.0 || gui_h <= 0.0 {
        return;
    }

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
    let start_y = if config.anchor.is_bottom() {
        gui_h - config.offset_y as f32 - total_h
    } else {
        config.offset_y as f32
    };
    let mut y = start_y.clamp(0.0, (gui_h - total_h).max(0.0));

    for entry in entries {
        let alpha = entry.alpha();
        if alpha <= 0.01 {
            y += row_h + row_gap;
            continue;
        }

        let label = entry.formatted_label();
        let text_w = draw.text_width(&label) * scale;
        let content_w = if config.show_icons {
            icon_size + icon_gap + text_w
        } else {
            text_w
        };
        let box_w = accent_w + pad_x + content_w + pad_x;
        let raw_x = if config.anchor.is_right() {
            gui_w - config.offset_x as f32 - box_w
        } else {
            config.offset_x as f32
        };
        let x = raw_x.clamp(0.0, (gui_w - box_w).max(0.0));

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