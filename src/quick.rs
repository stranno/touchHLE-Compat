// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Persistent picker overrides. Keep the two existing options files intact.
use crate::{options::Options, paths, window::DeviceOrientation};
use std::collections::BTreeMap;
use std::path::Path;

pub const GLOBAL: &str = "global";
pub fn scope(app: &str, version: &str) -> String {
    format!("app:{}:{app}:{version}", app.len())
}
pub type Profiles = BTreeMap<String, BTreeMap<String, String>>;
fn file() -> std::path::PathBuf {
    paths::user_data_base_path().join("touchHLE_quick_options.plist")
}
pub fn load() -> Result<Profiles, String> {
    let path = file();
    match std::fs::File::open(path) {
        Ok(f) => plist::from_reader(f).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Profiles::new()),
        Err(e) => Err(e.to_string()),
    }
}
pub fn save(data: &Profiles) -> Result<(), String> {
    write_file(&file(), data)
}
fn write_file(path: &Path, data: &Profiles) -> Result<(), String> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    plist::to_writer_xml(&mut f, data).map_err(|e| e.to_string())?;
    f.sync_all().map_err(|e| e.to_string())?;
    drop(f);
    std::fs::rename(tmp, path).map_err(|e| e.to_string())
}

pub struct Setting {
    pub key: &'static str,
    pub label: &'static str,
    pub choices: &'static [&'static str],
    pub edit: Option<&'static str>,
    pub read: fn(&Options) -> String,
    pub set: fn(&mut Options, &str) -> bool,
}
impl Setting {
    pub fn apply(&self, o: &mut Options, s: &str) -> bool {
        (self.choices.contains(&s)
            || (self.edit.is_some()
                && !s.is_empty()
                && s.len() <= 128
                && !s.contains(char::is_control)))
            && (self.set)(o, s)
    }
}
macro_rules! toggle {
    ($field:ident,$label:literal) => {
        Setting {
            key: stringify!($field),
            label: $label,
            choices: &["On", "Off"],
            edit: None,
            read: |o| if o.$field { "On" } else { "Off" }.into(),
            set: |o, s| {
                o.$field = s == "On";
                true
            },
        }
    };
}
macro_rules! number {
    ($field:ident,$label:literal,$values:expr,$flag:literal,$hint:literal,$valid:expr) => {
        Setting {
            key: stringify!($field),
            label: $label,
            choices: $values,
            edit: Some($hint),
            read: |o| o.$field.to_string(),
            set: |o, s| {
                s.parse::<f32>().is_ok_and(|v| v.is_finite() && ($valid)(v))
                    && o.parse_argument(&format!(concat!("--", $flag, "={}"), s)) == Ok(true)
            },
        }
    };
}
pub struct Group(pub &'static str, pub &'static [Setting]);
const MULTIPLIERS: &[&str] = &["0.5", "1", "1.5", "2", "3", "4"];
const RANGE: &[&str] = &["15", "30", "45", "60", "90", "120"];
const OFFSET: &[&str] = &["-45", "-15", "0", "15", "45"];
pub static GROUPS: &[Group] = &[
    Group(
        "Display",
        &[
            Setting {
                key: "scale",
                label: "Resolution",
                choices: &["1x", "2x", "3x", "4x"],
                edit: None,
                read: |o| format!("{}x", o.scale_hack),
                set: |o, s| {
                    o.scale_hack = s[..1].parse().unwrap();
                    true
                },
            },
            Setting {
                key: "orientation",
                label: "Orientation",
                choices: &["Portrait", "Left", "Right", "Inverted"],
                edit: None,
                read: |o| {
                    match o.initial_orientation {
                        DeviceOrientation::Portrait => "Portrait",
                        DeviceOrientation::LandscapeLeft => "Left",
                        DeviceOrientation::LandscapeRight => "Right",
                        DeviceOrientation::PortraitUpsideDown => "Inverted",
                    }
                    .into()
                },
                set: |o, s| {
                    o.initial_orientation = match s {
                        "Left" => DeviceOrientation::LandscapeLeft,
                        "Right" => DeviceOrientation::LandscapeRight,
                        "Inverted" => DeviceOrientation::PortraitUpsideDown,
                        _ => DeviceOrientation::Portrait,
                    };
                    true
                },
            },
            toggle!(fullscreen, "Fullscreen"),
            Setting {
                key: "fps",
                label: "FPS limit",
                choices: &["30", "60", "75", "90", "120", "Off"],
                edit: Some("1 to 1000 FPS"),
                read: |o| o.fps_limit.map_or("Off".into(), |v| v.to_string()),
                set: |o, s| {
                    if s == "Off" {
                        o.fps_limit = None;
                        true
                    } else if let Some(v) = s.parse().ok().filter(|v| (1.0..=1000.0).contains(v)) {
                        o.fps_limit = Some(v);
                        true
                    } else {
                        false
                    }
                },
            },
            toggle!(frame_generation, "Frame generation x2"),
            toggle!(force_composition, "Force composition"),
            toggle!(isolated_fullscreen, "Isolated fullscreen"),
        ],
    ),
    Group(
        "Controls",
        &[
            toggle!(auto_orientation, "Auto orientation"),
            toggle!(analog_stick_tilt_controls, "Stick tilt"),
            number!(
                deadzone,
                "Stick deadzone",
                &["0", "0.05", "0.1", "0.2", "0.3"],
                "deadzone",
                "0 to 0.99",
                |x| (0.0..1.0).contains(&x)
            ),
            number!(
                x_tilt_range,
                "X tilt range",
                RANGE,
                "x-tilt-range",
                "1 to 360 degrees",
                |x| x >= 1.0
            ),
            number!(
                y_tilt_range,
                "Y tilt range",
                RANGE,
                "y-tilt-range",
                "1 to 360 degrees",
                |x| x >= 1.0
            ),
            number!(
                x_tilt_offset,
                "X tilt offset",
                OFFSET,
                "x-tilt-offset",
                "-360 to 360 degrees",
                |_| true
            ),
            number!(
                y_tilt_offset,
                "Y tilt offset",
                OFFSET,
                "y-tilt-offset",
                "-360 to 360 degrees",
                |_| true
            ),
        ],
    ),
    Group(
        "Network",
        &[
            toggle!(network_access, "Network access"),
            Setting {
                key: "lan",
                label: "Moonlight LAN",
                choices: &["Off", "Discover"],
                edit: Some("Private host IPv4"),
                read: |o| match o.moonlight_lan {
                    None => "Off".into(),
                    Some(std::net::Ipv4Addr::BROADCAST) => "Discover".into(),
                    Some(a) => a.to_string(),
                },
                set: |o, s| match s {
                    "Off" => {
                        o.moonlight_lan = None;
                        true
                    }
                    "Discover" => {
                        o.moonlight_lan = Some(std::net::Ipv4Addr::BROADCAST);
                        true
                    }
                    _ => o.parse_argument(&format!("--moonlight-lan={s}")) == Ok(true),
                },
            },
            Setting {
                key: "player",
                label: "Moonlight name",
                choices: &["Automatic"],
                edit: Some("1-14 letters, digits, - or _"),
                read: |o| o.moonlight_name.clone().unwrap_or("Automatic".into()),
                set: |o, s| {
                    if s == "Automatic" {
                        o.moonlight_name = None;
                        true
                    } else {
                        o.parse_argument(&format!("--moonlight-name={s}")) == Ok(true)
                    }
                },
            },
        ],
    ),
    Group(
        "Sound & vibration",
        &[
            toggle!(vibration, "Vibration"),
            toggle!(thps2_rumble, "THPS2 rumble"),
            number!(
                thps2_rumble_scale,
                "THPS2 duration",
                MULTIPLIERS,
                "thps2-rumble-scale",
                "Multiplier from 0.1 to 4",
                |_| true
            ),
            number!(
                thps2_rumble_intensity,
                "THPS2 intensity",
                MULTIPLIERS,
                "thps2-rumble-intensity",
                "Multiplier from 0.1 to 4",
                |_| true
            ),
            toggle!(trism_menu_sound, "Trism menu sounds"),
            toggle!(legacy_2d_audio, "Legacy 2D audio"),
        ],
    ),
    Group(
        "Movies",
        &[
            toggle!(native_movies, "Native playback"),
            Setting {
                key: "rotation",
                label: "Rotation",
                choices: &["0", "90", "180", "270"],
                edit: None,
                read: |o| o.movie_rotation.to_string(),
                set: |o, s| {
                    o.movie_rotation = s.parse().unwrap();
                    true
                },
            },
            Setting {
                key: "movie",
                label: "Rotate only",
                choices: &["All movies"],
                edit: Some("Exact filename with extension"),
                read: |o| o.movie_rotation_file.clone().unwrap_or("All movies".into()),
                set: |o, s| {
                    o.movie_rotation_file = (s != "All movies").then(|| s.into());
                    true
                },
            },
            toggle!(legacy_movie_late_stop, "Late stop"),
            toggle!(legacy_movie_stop_notify, "Notify on stop"),
        ],
    ),
    Group(
        "Diagnostics",
        &[
            Setting {
                key: "counter",
                label: "FPS logging",
                choices: &["Off", "Standard", "Distinct"],
                edit: None,
                read: |o| {
                    if o.print_distinct_fps {
                        "Distinct"
                    } else if o.print_fps {
                        "Standard"
                    } else {
                        "Off"
                    }
                    .into()
                },
                set: |o, s| {
                    o.print_fps = s != "Off";
                    o.print_distinct_fps = s == "Distinct";
                    true
                },
            },
            Setting {
                key: "trace",
                label: "Compat trace",
                choices: &["Off", "Summary", "Detailed"],
                edit: None,
                read: |o| {
                    if !o.compat_trace {
                        "Off"
                    } else if o.compat_trace_detailed {
                        "Detailed"
                    } else {
                        "Summary"
                    }
                    .into()
                },
                set: |o, s| {
                    o.compat_trace = s != "Off";
                    o.compat_trace_detailed = s == "Detailed";
                    true
                },
            },
            toggle!(popup_errors, "Error popups"),
            toggle!(ignore_gl_errors, "Ignore GL errors"),
            toggle!(direct_memory_access, "Direct memory access"),
        ],
    ),
    Group(
        "Compatibility",
        &[
            toggle!(legacy_ui_layout, "Legacy UI layout"),
            toggle!(legacy_bundle_resource_paths, "Bundle path fallback"),
            toggle!(legacy_frame_pacing, "Legacy frame pacing"),
            toggle!(legacy_gpu_composition, "Legacy GPU layers"),
            toggle!(legacy_objc_cache, "Legacy ObjC cache"),
            toggle!(legacy_zero_length_png, "Empty PNG fallback"),
        ],
    ),
];

pub fn apply(data: &Profiles, scope: &str, o: &mut Options) {
    if let Some(profile) = data.get(scope) {
        for setting in GROUPS.iter().flat_map(|g| g.1) {
            if let Some(value) = profile.get(setting.key) {
                if !setting.apply(o, value) {
                    echo!("Ignoring invalid quick setting {}", setting.key);
                }
            }
        }
    }
}

pub fn launch(app: &str, version: &str, o: &mut Options, args: &[String]) {
    match load() {
        Ok(data) => {
            apply(&data, GLOBAL, o);
            let key = scope(app, version);
            apply(&data, &key, o);
            if !args
                .iter()
                .any(|a| a.starts_with("--replay=") || a.starts_with("--record="))
            {
                if let Some(mode) = data.get(&key).and_then(|p| p.get("demo")) {
                    crate::demo::apply_picker(o, app, version, mode);
                }
            }
            if data.contains_key(GLOBAL) || data.contains_key(&key) {
                echo!(
                    "Quick options: {app} {version}, network={}, Moonlight LAN={}",
                    o.network_access,
                    o.moonlight_lan.is_some()
                );
            }
        }
        Err(e) => echo!("Cannot read Quick options: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presets_round_trip_and_keys_are_unique() {
        let mut keys = std::collections::HashSet::new();
        for setting in GROUPS.iter().flat_map(|g| g.1) {
            assert!(keys.insert(setting.key));
            for &value in setting.choices {
                let mut o = Options::default();
                assert!(setting.apply(&mut o, value), "{} {value}", setting.key);
                assert_eq!((setting.read)(&o), value, "{}", setting.key);
            }
        }
    }

    #[test]
    fn profiles_survive_restart_and_isolate_network() {
        let file = std::env::temp_dir().join(format!("quick-test-{}.plist", std::process::id()));
        let mut p = Profiles::new();
        let mahjong = scope("com.midnightmartian.moonlightmahjong", "2.0.1");
        p.entry(GLOBAL.into())
            .or_default()
            .insert("vibration".into(), "Off".into());
        write_file(&file, &p).unwrap();
        let game = p.entry(mahjong.clone()).or_default();
        game.insert("lan".into(), "Discover".into());
        game.insert("player".into(), "Wing".into());
        game.insert("vibration".into(), "On".into());
        write_file(&file, &p).unwrap();
        let loaded: Profiles = plist::from_file(&file).unwrap();
        std::fs::remove_file(file).unwrap();
        assert_eq!(p, loaded);
        for key in [
            scope("com.midnightmartian.moonlightmahjong", "1.3"),
            scope("other", "2.0.1"),
            mahjong.clone(),
        ] {
            let mut opts = Options::default();
            apply(&loaded, GLOBAL, &mut opts);
            apply(&loaded, &key, &mut opts);
            assert!(!opts.network_access);
            assert_eq!(opts.moonlight_lan.is_some(), key == mahjong);
            assert_eq!(opts.moonlight_name.is_some(), key == mahjong);
            assert_eq!(opts.vibration, key == mahjong);
        }
    }

    #[test]
    fn reject_invalid_custom_values() {
        for (key, value) in [
            ("player", "bad name"),
            ("lan", "8.8.8.8"),
            ("fps", "NaN"),
            ("thps2_rumble_scale", "0"),
            ("network_access", "yes"),
            ("scale", "0x"),
        ] {
            let setting = GROUPS
                .iter()
                .flat_map(|g| g.1)
                .find(|s| s.key == key)
                .unwrap();
            assert!(!setting.apply(&mut Options::default(), value));
        }
    }
}
