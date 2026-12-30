//! The frontlight state Nickel keeps in its own configuration file.
//!
//! The Kobo frontlight hardware cannot be queried: `/dev/ntx_io`'s `CM_FRONT_LIGHT_SET`
//! (241) ioctl is write-only, so the current brightness is unknowable once Nickel has
//! been stopped. Nickel does persist what it last applied, though, in the
//! `[PowerOptions]` section of its configuration file, which is what this module reads.
//!
//! Writing the keys back keeps Nickel's own view of the world in sync when the user
//! toggles the light from inside this application.

use std::fs;
use std::io::Write;
use std::path::Path;

use anyhow::{Error, Context};

use crate::frontlight::LightLevels;

/// Nickel's configuration file, on the onboard partition.
pub const NICKEL_CONF: &str = "/mnt/onboard/.kobo/Kobo/Kobo eReader.conf";

const POWER_OPTIONS: &str = "[PowerOptions]";
const FRONT_LIGHT_LEVEL: &str = "FrontLightLevel";
const FRONT_LIGHT_STATE: &str = "FrontLightState";
const COLOR_SETTING: &str = "ColorSetting";

/// `ColorSetting` is a color temperature in Kelvin.
const COLOR_MAX: f32 = 6400.0;
const COLOR_MIN: f32 = 1500.0;
/// Kelvin per unit of warmth, i.e. the span divided into a hundred steps.
const COLOR_STEP: f32 = (COLOR_MAX - COLOR_MIN) / 100.0;

/// The frontlight keys Nickel persists, as found in `[PowerOptions]`.
///
/// A missing key is `None`; in particular `state` is absent on devices that have no
/// hardware light button, where Nickel represents "off" as a level of zero.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PowerOptions {
    /// `FrontLightLevel`, 0-100.
    pub level: Option<u8>,
    /// `FrontLightState`.
    pub state: Option<bool>,
    /// `ColorSetting`, in Kelvin. Only present on comfort light devices.
    pub color: Option<u32>,
}

impl PowerOptions {
    /// Whether Nickel considers the light to be on.
    pub fn is_on(&self) -> bool {
        match self.state {
            Some(state) => state,
            None => self.level.unwrap_or(0) > 0,
        }
    }
}

/// Reads Nickel's frontlight state, or a default (all keys absent) if the file can't
/// be read. A missing or unreadable file is not fatal: the caller then simply starts
/// without knowing the level, which is the same as not touching the light at all.
pub fn read_power_options() -> PowerOptions {
    read_power_options_from(NICKEL_CONF)
        .unwrap_or_default()
}

/// Reads Nickel's frontlight state from an explicit path.
pub fn read_power_options_from<P: AsRef<Path>>(path: P) -> Result<PowerOptions, Error> {
    let text = fs::read_to_string(path.as_ref())
        .with_context(|| format!("Can't read {}", path.as_ref().display()))?;
    Ok(parse_power_options(&text))
}

fn parse_power_options(text: &str) -> PowerOptions {
    let mut options = PowerOptions::default();
    let mut in_section = false;

    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_section = line.eq_ignore_ascii_case(POWER_OPTIONS);
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim();
            let value = value.trim();
            match key {
                FRONT_LIGHT_LEVEL => options.level = value.parse().ok(),
                FRONT_LIGHT_STATE => options.state = match value {
                    "true" => Some(true),
                    "false" => Some(false),
                    _ => None,
                },
                COLOR_SETTING => options.color = value.parse().ok(),
                _ => (),
            }
        }
    }

    options
}

/// Writes the given frontlight keys back to Nickel's configuration file.
///
/// Only the keys that are `Some` are written, so a `None` state never creates a
/// `FrontLightState` key on a device that doesn't have one. Every other key and section
/// in the file is preserved verbatim.
pub fn write_power_options(level: u8, state: Option<bool>, color: Option<u32>) {
    if let Err(e) = write_power_options_to(NICKEL_CONF, level, state, color) {
        eprintln!("Can't update {}: {:#}.", NICKEL_CONF, e);
    }
}

/// Writes the given frontlight keys to an explicit path.
pub fn write_power_options_to<P: AsRef<Path>>(path: P, level: u8, state: Option<bool>, color: Option<u32>) -> Result<(), Error> {
    let text = fs::read_to_string(path.as_ref())
        .with_context(|| format!("Can't read {}", path.as_ref().display()))?;

    let mut seen: Vec<&str> = Vec::new();
    let mut in_section = false;
    let mut found_section = false;
    let mut rewritten = String::with_capacity(text.len() + 64);

    for line in text.lines() {
        let trimmed = line.trim();
        let is_header = trimmed.starts_with('[');

        if is_header {
            if in_section {
                // Leaving `[PowerOptions]`: emit the keys that were missing from it.
                rewritten.push_str(&missing_keys(&seen, level, state, color));
            }
            in_section = trimmed.eq_ignore_ascii_case(POWER_OPTIONS);
            found_section |= in_section;
            rewritten.push_str(line);
            rewritten.push('\n');
            continue;
        }

        if in_section {
            if let Some((key, _)) = trimmed.split_once('=') {
                let key = key.trim();
                if let Some(replacement) = replacement_for(key, level, state, color) {
                    seen.push(key);
                    rewritten.push_str(&replacement);
                    rewritten.push('\n');
                    continue;
                }
            }
        }

        rewritten.push_str(line);
        rewritten.push('\n');
    }
    if in_section {
        // `[PowerOptions]` was the last section: emit the keys still missing from it.
        rewritten.push_str(&missing_keys(&seen, level, state, color));
    } else if !found_section {
        // There was no `[PowerOptions]` section at all.
        if !rewritten.ends_with('\n') {
            rewritten.push('\n');
        }
        rewritten.push_str(POWER_OPTIONS);
        rewritten.push('\n');
        rewritten.push_str(&missing_keys(&[], level, state, color));
    }
    let mut file = fs::File::create(path.as_ref())
        .with_context(|| format!("Can't write {}", path.as_ref().display()))?;
    file.write_all(rewritten.as_bytes())
        .with_context(|| format!("Can't write {}", path.as_ref().display()))?;
    Ok(())
}

fn replacement_for(key: &str, level: u8, state: Option<bool>, color: Option<u32>) -> Option<String> {
    match key {
        FRONT_LIGHT_LEVEL => Some(format!("{}={}", FRONT_LIGHT_LEVEL, level)),
        FRONT_LIGHT_STATE => state.map(|s| format!("{}={}", FRONT_LIGHT_STATE, s)),
        COLOR_SETTING => color.map(|c| format!("{}={}", COLOR_SETTING, c)),
        _ => None,
    }
}

fn missing_keys(seen: &[&str], level: u8, state: Option<bool>, color: Option<u32>) -> String {
    let mut buf = String::new();
    if !seen.contains(&FRONT_LIGHT_LEVEL) {
        buf.push_str(&format!("{}={}\n", FRONT_LIGHT_LEVEL, level));
    }
    if !seen.contains(&FRONT_LIGHT_STATE) {
        if let Some(s) = state {
            buf.push_str(&format!("{}={}\n", FRONT_LIGHT_STATE, s));
        }
    }
    if !seen.contains(&COLOR_SETTING) {
        if let Some(c) = color {
            buf.push_str(&format!("{}={}\n", COLOR_SETTING, c));
        }
    }
    buf
}

/// Converts Nickel's color temperature to the 0-100 warmth scale used by the frontlight.
pub fn color_to_warmth(color: u32) -> f32 {
    ((COLOR_MAX - color as f32) / COLOR_STEP).clamp(0.0, 100.0)
}

/// The inverse of [`color_to_warmth`].
pub fn warmth_to_color(warmth: f32) -> u32 {
    (COLOR_MIN + (100.0 - warmth.clamp(0.0, 100.0)) * COLOR_STEP).round() as u32
}

/// The levels to start the frontlight cache at, given what Nickel last applied.
///
/// `fallback` is used when Nickel reports the light as off, in which case there is no
/// level-before-off to return to.
pub fn light_levels(options: &PowerOptions, fallback: f32) -> LightLevels {
    let level = options.level.unwrap_or(0) as f32;
    let warmth = options.color.map_or(0.0, |c| color_to_warmth(c));

    if options.is_on() && level > 0.0 {
        LightLevels { intensity: level, warmth }
    } else {
        LightLevels { intensity: fallback, warmth }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_conf(name: &str, contents: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join("ao3reader-nickel-conf-tests");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        fs::write(&path, contents).unwrap();
        path
    }

    const SAMPLE: &str = "[OtherSettings]\nPreferredLocale=en\n\n[PowerOptions]\nFrontLightLevel=42\nFrontLightState=true\nColorSetting=3000\n\n[ReadingSettings]\nFontSize=1\n";

    #[test]
    fn reads_level_state_and_color() {
        let options = parse_power_options(SAMPLE);
        assert_eq!(options.level, Some(42));
        assert_eq!(options.state, Some(true));
        assert_eq!(options.color, Some(3000));
        assert!(options.is_on());
    }

    #[test]
    fn treats_absent_state_as_off_when_level_is_zero() {
        let options = parse_power_options("[PowerOptions]\nFrontLightLevel=0\n");
        assert_eq!(options.state, None);
        assert!(!options.is_on());
    }

    #[test]
    fn treats_absent_state_as_on_when_level_is_set() {
        let options = parse_power_options("[PowerOptions]\nFrontLightLevel=12\n");
        assert!(options.is_on());
    }

    #[test]
    fn ignores_keys_outside_the_section() {
        let options = parse_power_options("[OtherSettings]\nFrontLightLevel=99\n");
        assert_eq!(options.level, None);
    }

    #[test]
    fn missing_file_is_an_error() {
        assert!(read_power_options_from("/nonexistent/ao3reader.conf").is_err());
    }

    #[test]
    fn write_preserves_unrelated_sections_and_keys() {
        let path = temp_conf("preserve.conf", SAMPLE);
        write_power_options_to(&path, 7, Some(false), Some(2500)).unwrap();
        let after = fs::read_to_string(&path).unwrap();

        assert!(after.contains("FrontLightLevel=7"));
        assert!(after.contains("FrontLightState=false"));
        assert!(after.contains("ColorSetting=2500"));
        assert!(after.contains("PreferredLocale=en"), "unrelated section kept");
        assert!(after.contains("FontSize=1"), "later section kept");
        assert_eq!(after.matches("FrontLightLevel=").count(), 1, "no duplicate key");
    }

    #[test]
    fn write_does_not_create_state_key_on_devices_without_one() {
        let path = temp_conf("nostate.conf", "[PowerOptions]\nFrontLightLevel=0\n");
        write_power_options_to(&path, 30, None, None).unwrap();
        let after = fs::read_to_string(&path).unwrap();

        assert!(after.contains("FrontLightLevel=30"));
        assert!(!after.contains("FrontLightState"));
    }

    #[test]
    fn write_creates_a_missing_section() {
        let path = temp_conf("nosection.conf", "[OtherSettings]\nPreferredLocale=en\n");
        write_power_options_to(&path, 5, Some(true), None).unwrap();
        let after = fs::read_to_string(&path).unwrap();

        assert!(after.contains("[PowerOptions]"));
        assert!(after.contains("FrontLightLevel=5"));
        assert!(after.contains("FrontLightState=true"));
        assert!(after.contains("PreferredLocale=en"));
    }

    #[test]
    fn write_only_touches_the_given_keys() {
        let path = temp_conf("partial.conf", SAMPLE);
        write_power_options_to(&path, 42, None, None).unwrap();
        let after = fs::read_to_string(&path).unwrap();

        assert!(after.contains("FrontLightState=true"), "state untouched");
        assert!(after.contains("ColorSetting=3000"), "color untouched");
    }

    #[test]
    fn warmth_and_color_round_trip() {
        for warmth in [0.0, 25.0, 50.0, 75.0, 100.0] {
            let color = warmth_to_color(warmth);
            let back = color_to_warmth(color);
            assert!((back - warmth).abs() < 1.0, "{} -> {} -> {}", warmth, color, back);
        }
    }

    #[test]
    fn levels_fall_back_when_the_light_is_off() {
        let options = PowerOptions { level: Some(0), state: None, color: None };
        assert_eq!(light_levels(&options, 20.0).intensity, 20.0);

        let options = PowerOptions { level: Some(37), state: Some(true), color: Some(3000) };
        let levels = light_levels(&options, 20.0);
        assert_eq!(levels.intensity, 37.0);
        assert!((levels.warmth - color_to_warmth(3000)).abs() < f32::EPSILON);
    }
}
