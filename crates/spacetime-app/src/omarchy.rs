//! On Omarchy, look like the rest of the desktop: its theme's colours, and the
//! corners Hyprland gives windows. Both are only ever read. Elsewhere there's no
//! theme to find, and nothing changes. (The text size needs nothing from us:
//! the webview follows GTK's, which Omarchy sets.)

use serde::Serialize;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Look {
    /// By Omarchy's names for them, as `#rrggbb`. Always has a background, a
    /// foreground and an accent.
    colors: BTreeMap<String, String>,
    /// Of a window's corners, in pixels.
    rounding: Option<u32>,
}

/// As it is now. `None` if this isn't Omarchy.
pub fn look() -> Option<Look> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let theme = home.join(".local/state/omarchy/current/theme/colors.toml");
    let colors = colors(&std::fs::read_to_string(theme).ok()?)?;
    Some(Look {
        colors,
        rounding: rounding(),
    })
}

/// `key = value` lines, whether or not the value is quoted or followed by a
/// comment, up to the first section.
fn colors(toml: &str) -> Option<BTreeMap<String, String>> {
    let mut found: BTreeMap<_, _> = toml
        .lines()
        .map(str::trim)
        .take_while(|line| !line.starts_with('['))
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            let value = value.trim().trim_start_matches(['"', '\'']).get(..7)?;
            let hex = value.strip_prefix('#')?;
            hex.bytes()
                .all(|b| b.is_ascii_hexdigit())
                .then(|| (key.trim().to_string(), value.to_lowercase()))
        })
        .collect();
    // Older and hand-made themes use a terminal's names.
    for (name, others) in [
        ("background", ["bg", "color0"]),
        ("foreground", ["fg", "color7"]),
        ("accent", ["blue", "color4"]),
    ] {
        if !found.contains_key(name) {
            let other = others.iter().find_map(|o| found.get(*o))?.clone();
            found.insert(name.into(), other);
        }
    }
    Some(found)
}

/// Themes and people's own settings can both change it, so ask Hyprland.
fn rounding() -> Option<u32> {
    let socket = Path::new(&std::env::var_os("XDG_RUNTIME_DIR")?)
        .join("hypr")
        .join(std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?)
        .join(".socket.sock");
    let mut hyprland = UnixStream::connect(socket).ok()?;
    let wait = Some(Duration::from_millis(200));
    hyprland.set_read_timeout(wait).ok()?;
    hyprland.set_write_timeout(wait).ok()?;
    hyprland
        .write_all(b"j/getoption decoration:rounding")
        .ok()?;
    let mut answer = String::new();
    hyprland.take(4096).read_to_string(&mut answer).ok()?;
    #[derive(serde::Deserialize)]
    struct Answer {
        int: u32,
    }
    Some(serde_json::from_str::<Answer>(&answer).ok()?.int)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_read_however_they_are_written() {
        let found = colors(
            "mode = \"dark\"\n# accent = \"#000000\"\naccent = \"#FF9F0A\" # orange\n\
             background = #1c1c1e\nforeground='#f5f5f7'\nwrong = \"#12\"\n\
             [other]\naccent = \"#111111\"\n",
        )
        .unwrap();
        assert_eq!(found["accent"], "#ff9f0a");
        assert_eq!(found["background"], "#1c1c1e");
        assert_eq!(found["foreground"], "#f5f5f7");
        assert_eq!(found.len(), 3);
    }

    #[test]
    fn a_terminals_names_will_do_and_nonsense_wont() {
        let old = "color0 = \"#000000\"\ncolor4 = \"#0000ff\"\ncolor7 = \"#ffffff\"";
        let found = colors(old).unwrap();
        assert_eq!(found["background"], "#000000");
        assert_eq!(found["foreground"], "#ffffff");
        assert_eq!(found["accent"], "#0000ff");
        assert_eq!(colors(""), None);
        assert_eq!(colors("background = \"é#12345\"\n=\n[\naccent ="), None);
    }
}
