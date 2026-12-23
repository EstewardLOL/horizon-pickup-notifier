> **Archived — Moved to [Hud Utils](https://github.com/EstewardLOL/horizon-hud-utils)**
>
> This repository is no longer maintained. All features now live inside **[horizon-hud-utils](https://github.com/EstewardLOL/horizon-hud-utils)** (`hud_utils`), alongside ArmorHUD, AppleSkin, and Pick Up Notifier in one mod.

# Pick Up Notifier (Horizon WebAssembly Mod)

A client-side **Horizon (Minecraft 26.3 in Rust)** mod that shows subtle, animated on-screen notifications whenever you pick up items, experience orbs, or arrows—packaged as a **sandboxed WebAssembly `.hmod`** (`kind = "mod"`, `mod.wasm`).

Because GitHub Actions compiles `mod.wasm` and packs the `.hmod` in the cloud, **you do not need Rust or any compiler installed on your PC**. Just download the finished `.hmod` and drop it into your Horizon instance.

> **Pinned Horizon SDK:** `c666da0ce8ba97d5542e9d321d40f9df10455e29` (Nightly 2026-12-20 · `c666da0` · Minecraft `26.3` · API `0.2`)

---

## What It Does

- **Client-Side Pickup Tracking:** Detects picked-up **items**, **experience (XP)**, and **recovered arrows/tridents** in singleplayer and on vanilla/multiplayer servers.
- **Smart Merging & Isolation:** Combines repeated pickups of the same item within the active window, increments counts, and refreshes lifetime without ever merging distinct items together.
- **Clean Edge-of-Screen HUD:** Renders item icons (`ItemStack` with glint/dyes/trims, plus name-based registry fallback and a custom XP orb badge), live enchanted rarity colors, custom anvil item names, and smooth ease-out slide-in / fade-out / slide-out animations.
- **F3-Safe Placement:** Automatically hides when the F3 debug screen occupies the same corner (`hide_under_debug`) and caps stack height to `max_height_ratio`.
- **In-Game Config Menu:** Full **Options → Mods → Pick Up Notifier → Config** screen organized into **Behavior**, **Display**, **Appearance**, and **Filters**, backed by `config/pickup_notifier-client.toml`.
- **In-Game Blacklist Command (`/pun`):** Add, remove, list, or clear blacklisted items live in chat (including your held item), saved across restarts.

---

## Download & Install (No Local Build Required)

1. **Download the `.hmod` file:**
   - **From Releases:** Open **Releases** and download `pickup_notifier-<version>.hmod`.
   - **From GitHub Actions:** Open **Actions** → latest green **Build WASM .hmod** run → download the **`horizon-pickup-notifier-wasm`** artifact and unzip it to get the `.hmod` file.
2. **Copy into your Horizon instance:**
   - Drop the `.hmod` file into your instance's `horizon-mods/` folder (beside `options.txt`).
   - *(Do not place it in `horizon-native-mods/`.)*
3. **Enable the mod:**
   - Open (or create) `horizon-mods.txt` beside `options.txt` and add:
     ```text
     mod.pickup_notifier:true
     ```
4. **Launch Horizon:**
   - Open **Options → Mods** to confirm **Pick Up Notifier** shows as `WebAssembly • Ready` and click **Config** to customize it in-game.

---

## In-Game Commands

Root command: `/pun` (alias: `/pickupnotifier`, group shorthand: `bl`)

| Command | Action |
| --- | --- |
| `/pun blacklist add <item_id>` | Add an item ID (e.g. `cobblestone` or `minecraft:dirt`) to your blacklist |
| `/pun blacklist add held` | Blacklist the item currently held in your main hand (or off-hand) |
| `/pun blacklist remove <item_id\|held>` | Remove an item from your command blacklist |
| `/pun blacklist list` | Show all command-blacklisted items and config `ignore_items` |
| `/pun blacklist clear` | Clear all command-blacklisted items |

Command-blacklisted items persist in `horizon-mod-data/pickup_notifier/blacklist.txt` and work alongside `ignore_items` in `config/pickup_notifier-client.toml`.

---

## Configuration

Most settings can be edited live inside **Options → Mods → Pick Up Notifier → Config** (persisted by Horizon across restarts). Item filter lists (`ignore_items`, `allow_items`) and defaults live in `config/pickup_notifier-client.toml`:

```toml
[behavior]
combine_entries = true
add_experience_values = true
disable_in_creative = false
display_time_secs = 4.00
fade_duration_secs = 0.50
move_duration_secs = 0.20
move_out_of_screen = true
fade_away = true
max_entries = 10
max_height_ratio = 0.45
hide_under_debug = true

[display]
anchor = "bottom_right"       # top_left | top_right | bottom_left | bottom_right
offset_x = 8
offset_y = 20
scale = 1.00
row_spacing = 2
draw_icons = true
icon_size = 12.0
display_item_name = true
display_amount = "text"       # text | off
display_single_count = true
amount_prefix = true

[appearance]
entry_background = "none"     # none | chat | pill
background_opacity = 0.45
text_shadow = true
default_color = "WHITE"       # Minecraft color name or "#RRGGBB"
ignore_rarity = false
xp_color = "#80FF20"

[filters]
show_items = true
show_xp = true
show_arrows = true
ignore_items = []
allow_items = []
```

---

## Building from Source (Codespaces & GitHub Actions)

### GitHub Codespaces / Linux Terminal
Run unit tests, strict Clippy lints, WASM build, and `.hmod` verification in one command:

```bash
cargo test && cargo clippy --all-targets -- -D warnings && cargo horizon-mod build --wasm && cargo horizon-mod check target/horizon-mod/*.hmod
```

> **Note:** `cargo horizon-mod build --wasm` writes a `[wasm]` section to `horizon-mod.toml` and generates `mod.wasm` locally (which is `.gitignore`d). CI automatically strips any leftover `[wasm]` section if `mod.wasm` is absent before building.

### GitHub Actions & Releases
- **Manual build:** Open **Actions** → **Build WASM .hmod** → **Run workflow**.
- **Automatic Release:** Push a matching version tag (after bumping `version` in `horizon-mod.toml`), e.g.:
  ```bash
  git tag v3.0.0
  git push origin v3.0.0
  ```
- **Updating the pinned Horizon Nightly SHA:**
  1. Update `sdk = "<40-char-sha>"` under `[package.metadata.horizon]` in `Cargo.toml`.
  2. Update `HORIZON_REV: <40-char-sha>` in `.github/workflows/build.yml`.
  3. Commit and push—CI refreshes `cargo-horizon-mod` and `.horizon/sdk/` caches automatically.

---

## Project Layout

```text
horizon-mod.toml                        # Mod manifest (id = "pickup_notifier", api = "0.2", side = "client")
Cargo.toml                              # Dependencies & pinned Horizon SDK commit SHA
.gitignore                              # Ignores .horizon/, target/, mod.wasm, layouts.json
.github/workflows/build.yml             # Cached tests, clippy, WASM build, artifact upload & v* releases
assets/pickup_notifier/lang/en_us.json  # Translations for Options > Mods > Config categories & settings
src/
  lib.rs                                # #[mod_api::horizon_mod] hooks, /pun command, settings sync & HUD draw
  config.rs                             # Pure TOML parser/serializer, defaults, colors & unit tests
  tracker.rs                            # Pure pickup queue, merging, animations, rarity lookup & unit tests
```

---

## Credits

- Inspired by **[Pick Up Notifier](https://modrinth.com/mod/pick-up-notifier)** by Fuzs on Modrinth.
