//! Pure, game-independent configuration for Pick Up Notifier.
//!
//! Serializes to and parses from TOML without external crates so WASM builds
//! stay minimal, deterministic, and independent of third-party lockfile drift.

/// Default config filename inside Horizon's `config/` directory.
/// Matches Horizon's `<mod_id>-<kind>.toml` convention for `ConfigKind::Client`.
pub const CONFIG_FILE_NAME: &str = "pickup_notifier-client.toml";

/// Minimum allowed HUD scale multiplier.
pub const MIN_SCALE: f32 = 0.5;
/// Maximum allowed HUD scale multiplier.
pub const MAX_SCALE: f32 = 3.0;
/// Minimum allowed max visible notification count.
pub const MIN_MAX_ENTRIES: usize = 1;
/// Maximum allowed max visible notification count.
pub const MAX_MAX_ENTRIES: usize = 20;
/// Maximum allowed display duration in seconds.
pub const MAX_DISPLAY_SECS: f32 = 30.0;
/// Maximum allowed fade-out duration in seconds.
pub const MAX_FADE_SECS: f32 = 10.0;

/// Screen corner to anchor the notification stack to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Anchor {
    /// Canonical TOML string value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TopLeft => "top_left",
            Self::TopRight => "top_right",
            Self::BottomLeft => "bottom_left",
            Self::BottomRight => "bottom_right",
        }
    }

    /// Parse a corner name (case-insensitive, `-` and `_` interchangeable).
    pub fn parse(raw: &str) -> Option<Self> {
        let normalized = raw.trim().to_ascii_lowercase().replace('-', "_");
        match normalized.as_str() {
            "top_left" | "tl" => Some(Self::TopLeft),
            "top_right" | "tr" => Some(Self::TopRight),
            "bottom_left" | "bl" => Some(Self::BottomLeft),
            "bottom_right" | "br" => Some(Self::BottomRight),
            _ => None,
        }
    }

    /// Whether this anchor aligns entries to the right edge of the screen.
    pub fn is_right(self) -> bool {
        matches!(self, Self::TopRight | Self::BottomRight)
    }

    /// Whether this anchor aligns entries to the bottom edge of the screen.
    pub fn is_bottom(self) -> bool {
        matches!(self, Self::BottomLeft | Self::BottomRight)
    }
}

/// User-configurable options for Pick Up Notifier.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Screen corner where notifications stack.
    pub anchor: Anchor,
    /// Horizontal margin in GUI pixels from the anchored edge.
    pub offset_x: i32,
    /// Vertical margin in GUI pixels from the anchored edge.
    pub offset_y: i32,
    /// Scale multiplier applied to the notification list (0.5..=3.0).
    pub scale: f32,
    /// Seconds each entry remains visible before starting fade-out.
    pub display_duration_secs: f32,
    /// Seconds each entry takes to fade out after holding.
    pub fade_duration_secs: f32,
    /// Maximum number of visible entries kept on screen at once (1..=20).
    pub max_entries: usize,
    /// Show picked-up items.
    pub show_items: bool,
    /// Show picked-up experience (XP) orbs.
    pub show_xp: bool,
    /// Show recovered arrows/tridents.
    pub show_arrows: bool,
    /// Merge repeated pickups of the same item/type into one entry.
    pub merge_pickups: bool,
    /// Draw a subtle dark backdrop pill behind each entry.
    pub show_background: bool,
    /// Draw item icons when the host drawing context exposes them.
    pub show_icons: bool,
    /// Item IDs to suppress (e.g. `"minecraft:cobblestone"` or `"dirt"`).
    pub ignore_items: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            anchor: Anchor::BottomRight,
            offset_x: 10,
            offset_y: 28,
            scale: 1.0,
            display_duration_secs: 4.0,
            fade_duration_secs: 0.5,
            max_entries: 6,
            show_items: true,
            show_xp: true,
            show_arrows: true,
            merge_pickups: true,
            show_background: true,
            show_icons: true,
            ignore_items: Vec::new(),
        }
    }
}

/// Outcome of parsing a TOML config string.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigLoadResult {
    pub config: Config,
    pub warnings: Vec<String>,
}

impl Config {
    /// Default TOML text written when the config file does not exist yet.
    pub fn default_toml() -> String {
        Self::default().to_toml()
    }

    /// Return a copy with numeric values clamped and `ignore_items` normalized.
    pub fn normalized(&self) -> Self {
        let mut normalized_ignore = Vec::with_capacity(self.ignore_items.len());
        for raw in &self.ignore_items {
            let id = normalize_item_id(raw);
            if !id.is_empty() && !normalized_ignore.contains(&id) {
                normalized_ignore.push(id);
            }
        }

        let scale = if self.scale.is_finite() {
            self.scale.clamp(MIN_SCALE, MAX_SCALE)
        } else {
            Self::default().scale
        };
        let display_duration_secs = if self.display_duration_secs.is_finite() {
            self.display_duration_secs.clamp(0.0, MAX_DISPLAY_SECS)
        } else {
            Self::default().display_duration_secs
        };
        let fade_duration_secs = if self.fade_duration_secs.is_finite() {
            self.fade_duration_secs.clamp(0.0, MAX_FADE_SECS)
        } else {
            Self::default().fade_duration_secs
        };

        Self {
            anchor: self.anchor,
            offset_x: self.offset_x.clamp(-1000, 1000),
            offset_y: self.offset_y.clamp(-1000, 1000),
            scale,
            display_duration_secs,
            fade_duration_secs,
            max_entries: self.max_entries.clamp(MIN_MAX_ENTRIES, MAX_MAX_ENTRIES),
            show_items: self.show_items,
            show_xp: self.show_xp,
            show_arrows: self.show_arrows,
            merge_pickups: self.merge_pickups,
            show_background: self.show_background,
            show_icons: self.show_icons,
            ignore_items: normalized_ignore,
        }
    }

    /// Returns `true` if `item_id` matches an entry in `ignore_items`.
    pub fn is_item_ignored(&self, item_id: &str) -> bool {
        let target = normalize_item_id(item_id);
        if target.is_empty() {
            return false;
        }
        self.ignore_items
            .iter()
            .any(|entry| normalize_item_id(entry) == target)
    }

    /// Serialize this config into commented TOML.
    pub fn to_toml(&self) -> String {
        let cfg = self.normalized();
        let mut out = String::new();
        out.push_str("# Pick Up Notifier configuration\n");
        out.push_str("# Screen anchor: \"top_left\", \"top_right\", \"bottom_left\", or \"bottom_right\"\n");
        out.push_str(&format!("anchor = \"{}\"\n", cfg.anchor.as_str()));
        out.push_str(&format!("offset_x = {}\n", cfg.offset_x));
        out.push_str(&format!("offset_y = {}\n", cfg.offset_y));
        out.push_str(&format!("scale = {:.2}\n", cfg.scale));
        out.push_str(&format!(
            "display_duration_secs = {:.2}\n",
            cfg.display_duration_secs
        ));
        out.push_str(&format!(
            "fade_duration_secs = {:.2}\n",
            cfg.fade_duration_secs
        ));
        out.push_str(&format!("max_entries = {}\n", cfg.max_entries));
        out.push_str(&format!("show_items = {}\n", cfg.show_items));
        out.push_str(&format!("show_xp = {}\n", cfg.show_xp));
        out.push_str(&format!("show_arrows = {}\n", cfg.show_arrows));
        out.push_str(&format!("merge_pickups = {}\n", cfg.merge_pickups));
        out.push_str(&format!("show_background = {}\n", cfg.show_background));
        out.push_str(&format!("show_icons = {}\n", cfg.show_icons));
        out.push_str("\n# Suppress specific item IDs (e.g. [\"minecraft:dirt\", \"cobblestone\"])\n");
        if cfg.ignore_items.is_empty() {
            out.push_str("ignore_items = []\n");
        } else {
            let escaped: Vec<String> = cfg
                .ignore_items
                .iter()
                .map(|id| format!("\"{}\"", escape_toml_string(id)))
                .collect();
            out.push_str(&format!("ignore_items = [{}]\n", escaped.join(", ")));
        }
        out
    }

    /// Parse TOML text into a [`Config`], keeping defaults for missing or invalid keys.
    pub fn from_toml(input: &str) -> ConfigLoadResult {
        let mut config = Self::default();
        let mut warnings = Vec::new();
        let statements = collect_toml_statements(input);

        for (line_no, statement) in statements {
            let Some((raw_key, raw_val)) = statement.split_once('=') else {
                warnings.push(format!("line {line_no}: expected `key = value`"));
                continue;
            };
            let key = raw_key.trim();
            let val = raw_val.trim();

            match key {
                "anchor" => match parse_toml_string(val).and_then(|s| Anchor::parse(&s)) {
                    Some(anchor) => config.anchor = anchor,
                    None => warnings.push(format!("line {line_no}: invalid anchor `{val}`")),
                },
                "offset_x" => match val.replace('_', "").parse::<i32>() {
                    Ok(v) => config.offset_x = v,
                    Err(_) => warnings.push(format!("line {line_no}: invalid offset_x `{val}`")),
                },
                "offset_y" => match val.replace('_', "").parse::<i32>() {
                    Ok(v) => config.offset_y = v,
                    Err(_) => warnings.push(format!("line {line_no}: invalid offset_y `{val}`")),
                },
                "scale" => match val.replace('_', "").parse::<f32>() {
                    Ok(v) if v.is_finite() => config.scale = v,
                    _ => warnings.push(format!("line {line_no}: invalid scale `{val}`")),
                },
                "display_duration_secs" => match val.replace('_', "").parse::<f32>() {
                    Ok(v) if v.is_finite() && v >= 0.0 => config.display_duration_secs = v,
                    _ => warnings.push(format!(
                        "line {line_no}: invalid display_duration_secs `{val}`"
                    )),
                },
                "fade_duration_secs" => match val.replace('_', "").parse::<f32>() {
                    Ok(v) if v.is_finite() && v >= 0.0 => config.fade_duration_secs = v,
                    _ => warnings.push(format!(
                        "line {line_no}: invalid fade_duration_secs `{val}`"
                    )),
                },
                "max_entries" => match val.replace('_', "").parse::<usize>() {
                    Ok(v) => config.max_entries = v,
                    Err(_) => warnings.push(format!("line {line_no}: invalid max_entries `{val}`")),
                },
                "show_items" => match parse_bool(val) {
                    Some(v) => config.show_items = v,
                    None => warnings.push(format!("line {line_no}: invalid show_items `{val}`")),
                },
                "show_xp" => match parse_bool(val) {
                    Some(v) => config.show_xp = v,
                    None => warnings.push(format!("line {line_no}: invalid show_xp `{val}`")),
                },
                "show_arrows" => match parse_bool(val) {
                    Some(v) => config.show_arrows = v,
                    None => warnings.push(format!("line {line_no}: invalid show_arrows `{val}`")),
                },
                "merge_pickups" => match parse_bool(val) {
                    Some(v) => config.merge_pickups = v,
                    None => {
                        warnings.push(format!("line {line_no}: invalid merge_pickups `{val}`"))
                    }
                },
                "show_background" => match parse_bool(val) {
                    Some(v) => config.show_background = v,
                    None => warnings.push(format!(
                        "line {line_no}: invalid show_background `{val}`"
                    )),
                },
                "show_icons" => match parse_bool(val) {
                    Some(v) => config.show_icons = v,
                    None => warnings.push(format!("line {line_no}: invalid show_icons `{val}`")),
                },
                "ignore_items" => match parse_string_array(val) {
                    Ok(items) => config.ignore_items = items,
                    Err(err) => {
                        warnings.push(format!("line {line_no}: invalid ignore_items ({err})"))
                    }
                },
                other => warnings.push(format!("line {line_no}: unknown key `{other}`")),
            }
        }

        ConfigLoadResult {
            config: config.normalized(),
            warnings,
        }
    }
}

/// Normalize an item ID to lowercase `namespace:path`, defaulting to `minecraft:`.
pub fn normalize_item_id(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.contains(':') {
        trimmed
    } else {
        format!("minecraft:{trimmed}")
    }
}

fn parse_bool(raw: &str) -> Option<bool> {
    match raw {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn escape_toml_string(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn parse_toml_string(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    if bytes.len() < 2 {
        return None;
    }
    let quote = bytes[0];
    if (quote != b'"' && quote != b'\'') || bytes[bytes.len() - 1] != quote {
        return None;
    }
    let inner = &raw[1..raw.len() - 1];
    if quote == b'\'' {
        return Some(inner.to_string());
    }

    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => return None,
            }
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

fn parse_string_array(raw: &str) -> Result<Vec<String>, &'static str> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('[') || !trimmed.ends_with(']') {
        return Err("expected `[` ... `]`");
    }
    let inner = trimmed[1..trimmed.len() - 1].trim();
    if inner.is_empty() {
        return Ok(Vec::new());
    }

    let mut items = Vec::new();
    let mut start = 0usize;
    let mut in_quote: Option<char> = None;
    let mut escaped = false;

    for (idx, ch) in inner.char_indices() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' && q == '"' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
        } else if ch == ',' {
            let segment = inner[start..idx].trim();
            if !segment.is_empty() {
                let parsed = parse_toml_string(segment).ok_or("expected quoted item ID")?;
                items.push(parsed);
            }
            start = idx + 1;
        }
    }
    if in_quote.is_some() {
        return Err("unterminated string");
    }
    let tail = inner[start..].trim();
    if !tail.is_empty() {
        let parsed = parse_toml_string(tail).ok_or("expected quoted item ID")?;
        items.push(parsed);
    }
    Ok(items)
}

/// Strip `#` comments outside quoted strings.
fn strip_inline_comment(line: &str) -> &str {
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' && q == '"' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
        } else if ch == '#' {
            return &line[..idx];
        }
    }
    line
}

/// Join multi-line `[...]` array assignments into single logical statements.
fn collect_toml_statements(input: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut pending: Option<(usize, String)> = None;
    let mut bracket_depth: i32 = 0;

    for (idx, raw_line) in input.lines().enumerate() {
        let line_no = idx + 1;
        let clean = strip_inline_comment(raw_line).trim();
        if clean.is_empty() {
            continue;
        }
        // Ignore section headers like `[general]` if a user adds one.
        if pending.is_none() && clean.starts_with('[') && clean.ends_with(']') {
            continue;
        }

        bracket_depth += bracket_delta(clean);
        if let Some((start_line, mut buf)) = pending.take() {
            buf.push(' ');
            buf.push_str(clean);
            if bracket_depth <= 0 {
                bracket_depth = 0;
                out.push((start_line, buf));
            } else {
                pending = Some((start_line, buf));
            }
        } else if bracket_depth > 0 {
            pending = Some((line_no, clean.to_string()));
        } else {
            bracket_depth = 0;
            out.push((line_no, clean.to_string()));
        }
    }

    if let Some((start_line, buf)) = pending {
        out.push((start_line, buf));
    }
    out
}

fn bracket_delta(segment: &str) -> i32 {
    let mut delta = 0i32;
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    for ch in segment.chars() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' && q == '"' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
        } else if ch == '[' {
            delta += 1;
        } else if ch == ']' {
            delta -= 1;
        }
    }
    delta
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip_without_warnings() {
        let default = Config::default();
        let toml = default.to_toml();
        let parsed = Config::from_toml(&toml);
        assert!(parsed.warnings.is_empty(), "warnings: {:?}", parsed.warnings);
        assert_eq!(parsed.config, default);
    }

    #[test]
    fn parses_custom_values_and_multiline_ignore_list() {
        let raw = r#"
            # User overrides
            anchor = "top-left"
            offset_x = 16
            offset_y = 20
            scale = 1.5
            display_duration_secs = 6.0
            fade_duration_secs = 0.75
            max_entries = 8
            show_items = true
            show_xp = false
            show_arrows = false
            merge_pickups = false
            show_background = false
            show_icons = true
            ignore_items = [
                "cobblestone", # spam block
                "minecraft:dirt",
                "DIRT",
            ]
        "#;
        let parsed = Config::from_toml(raw);
        assert!(parsed.warnings.is_empty(), "warnings: {:?}", parsed.warnings);
        let cfg = parsed.config;
        assert_eq!(cfg.anchor, Anchor::TopLeft);
        assert_eq!(cfg.offset_x, 16);
        assert_eq!(cfg.offset_y, 20);
        assert!((cfg.scale - 1.5).abs() < 1e-5);
        assert!((cfg.display_duration_secs - 6.0).abs() < 1e-5);
        assert!((cfg.fade_duration_secs - 0.75).abs() < 1e-5);
        assert_eq!(cfg.max_entries, 8);
        assert!(cfg.show_items);
        assert!(!cfg.show_xp);
        assert!(!cfg.show_arrows);
        assert!(!cfg.merge_pickups);
        assert!(!cfg.show_background);
        assert!(cfg.show_icons);
        assert_eq!(
            cfg.ignore_items,
            vec!["minecraft:cobblestone", "minecraft:dirt"]
        );
        assert!(cfg.is_item_ignored("cobblestone"));
        assert!(cfg.is_item_ignored("minecraft:COBBLESTONE"));
        assert!(!cfg.is_item_ignored("minecraft:diamond"));
    }

    #[test]
    fn clamps_out_of_range_values_and_warns_on_bad_entries() {
        let raw = r#"
            anchor = "center"
            scale = 99.0
            max_entries = 0
            display_duration_secs = -3.0
            unknown_option = true
        "#;
        let parsed = Config::from_toml(raw);
        assert_eq!(parsed.warnings.len(), 3);
        assert_eq!(parsed.config.anchor, Anchor::BottomRight);
        assert!((parsed.config.scale - MAX_SCALE).abs() < 1e-5);
        assert_eq!(parsed.config.max_entries, MIN_MAX_ENTRIES);
        assert!((parsed.config.display_duration_secs - 4.0).abs() < 1e-5);
    }

    #[test]
    fn anchor_helpers_match_screen_edges() {
        assert!(!Anchor::TopLeft.is_right());
        assert!(!Anchor::TopLeft.is_bottom());
        assert!(Anchor::TopRight.is_right());
        assert!(!Anchor::TopRight.is_bottom());
        assert!(!Anchor::BottomLeft.is_right());
        assert!(Anchor::BottomLeft.is_bottom());
        assert!(Anchor::BottomRight.is_right());
        assert!(Anchor::BottomRight.is_bottom());
    }
}