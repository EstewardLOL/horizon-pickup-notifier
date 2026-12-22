# Pick Up Notifier for Horizon

Clean, customizable pickup notifications for **Horizon (Minecraft 26.3 in Rust)**—tracks collected items, experience, and recovered arrows with icons, rarity colors, and smooth animations right in the corner of your screen.

Built as a **sandboxed WebAssembly `.hmod`**

- **Horizon target:** Nightly 2026-12-20 (`c666da0`)
- **Side:** Client-side only
- **Mod ID:** `pickup_notifier`
- **Inspired by:** [Pick Up Notifier](https://modrinth.com/mod/pick-up-notifier) by Fuzs

## Features

- Tracks picked-up **items**, **experience (XP)**, and **recovered arrows**
- **Real item icons** with glint, dyed armor, potions, and trimmed armor support
- **Live rarity colors** (including enchanted upgrades) and custom anvil-renamed item names
- **Smart merging**—repeated pickups stack into one row and refresh the timer
- **Smooth slide & fade** animations anchored to any screen corner (bottom-right by default)
- **In-game config menu** (`Options → Mods → pickup_notifier → Config`) synced with `config/pickup_notifier-client.toml`
- **In-game blacklist command** to hide unwanted items on the fly (persisted across restarts)
- Configurable corner, X/Y offset, scale, max height, display/fade timing, icon & background style, colors, and item filtering

## Installation

1. Download **`pickup_notifier.hmod`** from the latest [GitHub Release](../../releases) or **Actions → Artifacts** (unzip if downloaded as a `.zip`).
2. Move **`pickup_notifier.hmod`** into your Horizon instance's `horizon-mods/` folder.
3. Launch Horizon and enable **`pickup_notifier`** under **Options → Mods** (or add `mod.pickup_notifier:true` to `horizon-mods.txt`).

## Configuration

- **In-game:** Open **Options → Mods → pickup_notifier → Config**.
- **File:** Edit `config/pickup_notifier-client.toml` inside your Horizon instance folder for advanced options like item allow/ignore lists.

## Commands

Hide or unhide items without editing files (also works alongside `ignore_items` in the config file):

- `/pun blacklist add <item_id|held>` — hide an item (use `held` to blacklist what you're holding, if supported)
- `/pun blacklist remove <item_id|held>` — stop hiding an item
- `/pun blacklist list` — show all blacklisted items
- `/pun blacklist clear` — remove everything from the blacklist

*(If your build uses the long alias, `/pickupnotifier` works the same way.)*

## Credits

Inspired by [Pick Up Notifier](https://modrinth.com/mod/pick-up-notifier) by Fuzs. This is an independent Horizon WebAssembly recreation and is not affiliated with Fuzs, Mojang, or Microsoft.