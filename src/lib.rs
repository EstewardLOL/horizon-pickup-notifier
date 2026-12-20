use std::collections::HashMap;
use std::sync::Mutex;

use mod_api::{
    self, ClientHost, ClientTickPostEvent, EquipmentSlot, GuiRenderPostEvent, Hooks, Host,
    ItemStack, Registrar, RegistrationContext, SettingSpec,
};

const ID: &str = "pickup_notifier";
const ROW_H: f32 = 18.0;
const ROW_GAP: f32 = 2.0;
const MARGIN: f32 = 6.0;

#[derive(Clone)]
struct PickupEntry {
    key: (String, String),
    name: String,
    stack: ItemStack,
    added: u32,
    total_in_inv: u32,
    created_tick: u64,
    updated_tick: u64,
}

#[derive(Default)]
struct State {
    tick: u64,
    warmup_ticks: u8,
    screen_cooldown: u8,
    snapshot: Option<HashMap<(String, String), u32>>,
    entries: Vec<PickupEntry>,
}

#[derive(Default)]
struct PickupNotifier {
    state: Mutex<State>,
}

fn toggle(host: &dyn ClientHost, key: &str, default: bool) -> bool {
    host.setting_bool(key).unwrap_or(default)
}

fn gather_inventory(host: &dyn ClientHost) -> Option<HashMap<(String, String), (u32, String, ItemStack)>> {
    let player = host.local_player()?;
    let world: &dyn Host = host;
    let mut stacks = player.inventory(world)?;
    if let Some(living) = host.living(player.entity())
        && let Some(off) = living.equipment(world, EquipmentSlot::OffHand)
    {
        stacks.push(off);
    }

    let mut map: HashMap<(String, String), (u32, String, ItemStack)> = HashMap::new();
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
        let key = (item_id, name.clone());
        let cnt = stack.count();
        map.entry(key)
            .and_modify(|e| e.0 = e.0.saturating_add(cnt))
            .or_insert((cnt, name, stack));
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
            SettingSpec::toggle("enabled", "Enable Pick Up Notifier", true),
            SettingSpec::toggle("top_corner", "Place at Top of Screen", false),
            SettingSpec::toggle("left_side", "Place on Left Side", false),
            SettingSpec::toggle("combine_entries", "Combine Repeated Pickups", true),
            SettingSpec::toggle("show_background", "Show Dark Background", true),
            SettingSpec::toggle("show_total", "Show Total in Inventory", false),
            SettingSpec::range("display_seconds", "Display Duration (Seconds)", 1.0, 10.0, 0.5, 4.0),
            SettingSpec::range("max_entries", "Max Visible Notifications", 1.0, 10.0, 1.0, 6.0),
            SettingSpec::range("offset_x", "Horizontal Offset (X)", -200.0, 200.0, 1.0, 0.0),
            SettingSpec::range("offset_y", "Vertical Offset (Y)", -200.0, 200.0, 1.0, 0.0),
        ];
        for spec in specs {
            let _ = r.register_setting(spec);
        }
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        let enabled = host.on(ID) && toggle(host, "enabled", true);
        let playing = host.playing();
        let display_ticks =
            (host.setting_f64("display_seconds").unwrap_or(4.0).clamp(1.0, 10.0) * 20.0).round() as u64;
        let combine = toggle(host, "combine_entries", true);
        let max_entries = host.setting_f64("max_entries").unwrap_or(6.0).clamp(1.0, 10.0) as usize;

        let current_inv = if enabled && host.local_player().is_some() {
            gather_inventory(host)
        } else {
            None
        };

        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.tick = st.tick.saturating_add(1);
        let now = st.tick;

        // Prune expired notifications
        st.entries
            .retain(|e| now.saturating_sub(e.updated_tick) < display_ticks);

        let Some(inv_map) = current_inv else {
            // Left world / disconnected: reset state cleanly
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
            // Player has Inventory / Chest / Crafting / Pause open: update silently
            st.screen_cooldown = 3;
            st.snapshot = Some(new_counts);
            return;
        }

        if st.screen_cooldown > 0 {
            st.screen_cooldown -= 1;
            st.snapshot = Some(new_counts);
            return;
        }

        let prev = st.snapshot.as_ref().unwrap();
        let mut added_items: Vec<((String, String), u32, u32, String, ItemStack)> = Vec::new();
        for (key, (count, name, stack)) in &inv_map {
            let old_count = prev.get(key).copied().unwrap_or(0);
            if *count > old_count {
                added_items.push((
                    key.clone(),
                    *count - old_count,
                    *count,
                    name.clone(),
                    stack.clone(),
                ));
            }
        }
        st.snapshot = Some(new_counts);

        for (key, delta, total, name, stack) in added_items {
            if combine
                && let Some(existing) = st.entries.iter_mut().find(|e| e.key == key)
            {
                existing.added = existing.added.saturating_add(delta);
                existing.total_in_inv = total;
                existing.stack = stack;
                existing.updated_tick = now;
            } else {
                st.entries.push(PickupEntry {
                    key,
                    name,
                    stack,
                    added: delta,
                    total_in_inv: total,
                    created_tick: now,
                    updated_tick: now,
                });
            }
        }

        if st.entries.len() > max_entries {
            let excess = st.entries.len() - max_entries;
            st.entries.drain(0..excess);
        }
    }

    fn gui_render_post(&self, host: &dyn ClientHost, event: &mut GuiRenderPostEvent<'_>) {
        if event.gui_hidden || !host.on(ID) || !toggle(host, "enabled", true) {
            return;
        }
        if host.local_player().is_none() {
            return;
        }

        let top_corner = toggle(host, "top_corner", false);
        let left_side = toggle(host, "left_side", false);
        let show_bg = toggle(host, "show_background", true);
        let show_total = toggle(host, "show_total", false);
        let display_ticks =
            (host.setting_f64("display_seconds").unwrap_or(4.0).clamp(1.0, 10.0) * 20.0).round() as u64;
        let offset_x = host.setting_f64("offset_x").unwrap_or(0.0) as f32;
        let offset_y = host.setting_f64("offset_y").unwrap_or(0.0) as f32;

        let (now, entries) = {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.entries.is_empty() {
                return;
            }
            (st.tick, st.entries.clone())
        };

        let draw = &mut *event.batch;
        let size = draw.size();
        let dir_x = if left_side { -1.0_f32 } else { 1.0_f32 };

        for (idx, entry) in entries.iter().rev().enumerate() {
            let age = now.saturating_sub(entry.updated_tick);
            if age >= display_ticks {
                continue;
            }

            // Smooth slide-in (first 4 ticks) and slide-out (last 6 ticks)
            let life_age = now.saturating_sub(entry.created_tick);
            let slide_in = if life_age < 4 {
                1.0 - (life_age as f32 / 4.0)
            } else {
                0.0
            };
            let remaining = display_ticks.saturating_sub(age);
            let slide_out = if remaining <= 6 {
                1.0 - (remaining as f32 / 6.0)
            } else {
                0.0
            };
            let slide_frac = (slide_in * slide_in).max(slide_out * slide_out);
            let alpha = if remaining <= 6 {
                (remaining as f32 / 6.0).clamp(0.05, 1.0)
            } else {
                1.0
            };

            let count_str = format!("+{} ", entry.added);
            let name_str = if show_total {
                format!("{} ({})", entry.name, entry.total_in_inv)
            } else {
                entry.name.clone()
            };

            let count_w = draw.text_width(&count_str);
            let name_w = draw.text_width(&name_str);
            let row_w = 4.0 + 16.0 + 4.0 + count_w + name_w + 5.0;
            let slide_px = slide_frac * (row_w + MARGIN + 8.0) * dir_x;

            let x = if left_side {
                MARGIN + offset_x + slide_px
            } else {
                size[0] - MARGIN - row_w + offset_x + slide_px
            };

            let y = if top_corner {
                MARGIN + offset_y + idx as f32 * (ROW_H + ROW_GAP)
            } else {
                size[1] - MARGIN - ROW_H - offset_y - idx as f32 * (ROW_H + ROW_GAP)
            };

            if show_bg {
                draw.fill([x, y, row_w, ROW_H], with_alpha(alpha, 0x7000_0000));
            }
            draw.item_stack(&entry.stack, [x + 3.0, y + 1.0], 16.0);
            draw.text(
                &count_str,
                [x + 23.0, y + 5.0],
                with_alpha(alpha, 0xFF55_FF55),
                true,
            );
            draw.text(
                &name_str,
                [x + 23.0 + count_w, y + 5.0],
                with_alpha(alpha, 0xFFFF_FFFF),
                true,
            );
        }
    }
}