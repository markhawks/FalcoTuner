//! Local preferences under XDG (`~/.config/falcotuner/settings`): the last
//! input and, for each port, alias, instrument and preset. Ports are keyed by
//! `node.name#POSITION` (persistent), never by the graph's temporary ids.
//!
//! Plain text, one `key = value` per line, a `[port KEY]` header per port:
//! readable, diffable and without extra dependencies.
use falco_tuner_core::{Instrument, Preset};
use falco_tuner_ui::DisplayTheme;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct PortPrefs {
    pub alias: Option<String>,
    pub instrument: Instrument,
    pub preset: Preset,
}

impl PortPrefs {
    /// First channel of a device → bass, the others → guitar: the main test
    /// case (M-Track Duo, bass on Input 1, guitar on Input 2). Changeable.
    pub fn default_for(channel: u32) -> Self {
        Self {
            alias: None,
            instrument: if channel == 0 {
                Instrument::Bass
            } else {
                Instrument::Guitar
            },
            preset: Preset::EStandard,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub last: Option<String>,
    /// Tuner on (listening) or off (input released, nothing analysed).
    pub enabled: bool,
    pub theme: DisplayTheme,
    pub ports: BTreeMap<String, PortPrefs>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            last: None,
            enabled: true,
            theme: DisplayTheme::Studio,
            ports: BTreeMap::new(),
        }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        gtk4::glib::user_config_dir().join("falcotuner/settings")
    }

    pub fn parse(text: &str) -> Self {
        let mut s = Settings::default();
        let mut current: Option<String> = None;
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(key) = line
                .strip_prefix("[port ")
                .and_then(|l| l.strip_suffix(']'))
            {
                let key = key.trim().to_string();
                s.ports
                    .entry(key.clone())
                    .or_insert_with(|| PortPrefs::default_for(0));
                current = Some(key);
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            match &current {
                None if k == "last" && !v.is_empty() => s.last = Some(v.to_string()),
                None if k == "enabled" => s.enabled = v != "false",
                None if k == "theme" => {
                    if let Some(t) = DisplayTheme::from_key(v) {
                        s.theme = t;
                    }
                }
                Some(port) => {
                    let p = s.ports.get_mut(port).expect("inserted above");
                    match k {
                        "alias" if !v.is_empty() => p.alias = Some(v.to_string()),
                        "instrument" => {
                            if let Some(i) = Instrument::from_key(v) {
                                p.instrument = i;
                            }
                        }
                        "preset" => {
                            if let Some(x) = Preset::from_key(v) {
                                p.preset = x;
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        s
    }

    pub fn serialize(&self) -> String {
        let mut out = String::from("# Falco Tuner preferences\n");
        if let Some(l) = &self.last {
            out += &format!("last = {l}\n");
        }
        out += &format!("enabled = {}\n", self.enabled);
        out += &format!("theme = {}\n", self.theme.key());
        for (k, p) in &self.ports {
            out += &format!("\n[port {k}]\n");
            if let Some(a) = &p.alias {
                // One line: newlines in an alias would break the format.
                out += &format!("alias = {}\n", a.replace(['\n', '\r'], " "));
            }
            out += &format!("instrument = {}\n", p.instrument.key());
            out += &format!("preset = {}\n", p.preset.key());
        }
        out
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .map(|t| Self::parse(&t))
            .unwrap_or_default()
    }

    /// Atomic write (temporary file and rename).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, self.serialize())?;
        std::fs::rename(tmp, path)
    }

    /// Preferences of a port, created with defaults on first use.
    pub fn port(&mut self, key: &str, channel: u32) -> &mut PortPrefs {
        self.ports
            .entry(key.to_string())
            .or_insert_with(|| PortPrefs::default_for(channel))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut s = Settings {
            last: Some("alsa_input.usb-M-Audio#FL".into()),
            enabled: false,
            theme: DisplayTheme::Orange,
            ..Default::default()
        };
        s.port("alsa_input.usb-M-Audio#FL", 0).alias = Some("Basso\nJazz".into());
        let g = s.port("alsa_input.usb-M-Audio#FR", 1);
        assert_eq!(g.instrument, Instrument::Guitar);
        g.preset = Preset::DropD;
        let text = s.serialize();
        let back = Settings::parse(&text);
        assert_eq!(back.last, s.last);
        assert!(!back.enabled);
        assert_eq!(back.theme, DisplayTheme::Orange);
        // Missing keys: on, Studio theme.
        let old = Settings::parse("last = x#FL\n");
        assert!(old.enabled);
        assert_eq!(old.theme, DisplayTheme::Studio);
        assert_eq!(
            back.ports["alsa_input.usb-M-Audio#FL"].alias.as_deref(),
            Some("Basso Jazz")
        );
        assert_eq!(
            back.ports["alsa_input.usb-M-Audio#FL"].instrument,
            Instrument::Bass
        );
        assert_eq!(
            back.ports["alsa_input.usb-M-Audio#FR"].preset,
            Preset::DropD
        );
    }

    #[test]
    fn tolerates_garbage_and_saves_atomically() {
        let s = Settings::parse("junk\n[port x#FL]\ninstrument = tuba\npreset=drop-d\n=\n");
        assert_eq!(s.ports["x#FL"].instrument, Instrument::Bass);
        assert_eq!(s.ports["x#FL"].preset, Preset::DropD);
        let dir = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../target/settings-test"
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let p = dir.join("falcotuner/settings");
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
        assert_eq!(Settings::load(&dir.join("missing")), Settings::default());
    }
}
