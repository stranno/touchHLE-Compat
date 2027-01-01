/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Parsing and management of user-configurable options, e.g. for input methods.

use crate::gles::GLESImplementation;
use crate::window::{DeviceFamily, DeviceOrientation};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::net::{SocketAddr, ToSocketAddrs};
use std::num::NonZeroU32;
use std::path::PathBuf;

pub const OPTIONS_HELP: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/OPTIONS_HELP.txt"));

/// Game controller button for `--button-to-touch=` option.
#[derive(Copy, Clone, Hash, PartialEq, Eq, Debug)]
pub enum Button {
    DPadLeft,
    DPadUp,
    DPadRight,
    DPadDown,
    Start,
    A,
    B,
    X,
    Y,
    LeftShoulder,
}

/// Struct containing all user-configurable options.
#[derive(Clone)]
pub struct Options {
    pub fullscreen: bool,
    pub device_family: Option<DeviceFamily>,
    pub initial_orientation: DeviceOrientation,
    pub auto_orientation: bool,
    pub scale_hack: NonZeroU32,
    pub deadzone: f32,
    pub analog_stick_tilt_controls: bool,
    pub x_tilt_range: f32,
    pub y_tilt_range: f32,
    pub x_tilt_offset: f32,
    pub y_tilt_offset: f32,
    pub button_to_touch: HashMap<Button, (f32, f32)>,
    pub dpad_to_touch: Option<(f32, f32, f32, f32)>,
    pub stick_to_touch: Option<(f32, f32, f32, f32)>,
    pub stabilize_virtual_cursor: Option<(f32, f32)>,
    pub gles1_implementation: Option<GLESImplementation>,
    pub direct_memory_access: bool,
    pub gdb_listen_addrs: Option<Vec<SocketAddr>>,
    pub preferred_languages: Option<Vec<String>>,
    pub headless: bool,
    pub print_fps: bool,
    pub print_distinct_fps: bool,
    pub frame_generation: bool,
    pub compat_trace: bool,
    pub compat_trace_detailed: bool,
    pub legacy_ui_layout: bool,
    pub legacy_bundle_resource_paths: bool,
    pub legacy_frame_pacing: bool,
    pub isolated_fullscreen: bool,
    pub legacy_gpu_composition: bool,
    pub legacy_objc_cache: bool,
    pub legacy_2d_audio: bool,
    pub trism_menu_sound: bool,
    pub vibration: bool,
    pub thps2_rumble: bool,
    pub thps2_rumble_scale: f32,
    pub thps2_rumble_intensity: f32,
    pub native_movies: bool,
    pub legacy_movie_late_stop: bool,
    pub legacy_movie_stop_notify: bool,
    pub legacy_zero_length_png: bool,
    pub movie_rotation_file: Option<String>,
    pub movie_rotation: u16,
    pub fps_limit: Option<f64>,
    pub record: Option<PathBuf>,
    pub replay: Option<PathBuf>,
    pub replay_loop: bool,
    pub demo_frames: bool,
    pub force_composition: bool,
    pub network_access: bool,
    pub moonlight_name: Option<String>,
    pub moonlight_lan: Option<std::net::Ipv4Addr>,
    pub popup_errors: bool,
    pub dumping_options: DumpingOptions,
    pub dumping_file: PathBuf,
    pub ignore_gl_errors: bool,
    pub zero_stack_after_guest_to_host_call: Option<u32>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            fullscreen: false,
            device_family: None,
            initial_orientation: DeviceOrientation::Portrait,
            auto_orientation: false,
            scale_hack: NonZeroU32::new(1).unwrap(),
            analog_stick_tilt_controls: true,
            deadzone: 0.1,
            x_tilt_range: 60.0,
            y_tilt_range: 60.0,
            x_tilt_offset: 0.0,
            y_tilt_offset: 0.0,
            button_to_touch: HashMap::new(),
            dpad_to_touch: None,
            stick_to_touch: None,
            stabilize_virtual_cursor: None,
            gles1_implementation: None,
            direct_memory_access: true,
            gdb_listen_addrs: None,
            preferred_languages: None,
            headless: false,
            print_fps: false,
            print_distinct_fps: false,
            frame_generation: false,
            compat_trace: false,
            compat_trace_detailed: true,
            legacy_ui_layout: false,
            legacy_bundle_resource_paths: false,
            legacy_frame_pacing: false,
            isolated_fullscreen: false,
            legacy_gpu_composition: false,
            legacy_objc_cache: false,
            legacy_2d_audio: false,
            trism_menu_sound: false,
            vibration: true,
            thps2_rumble: false,
            thps2_rumble_scale: 1.0,
            thps2_rumble_intensity: 1.0,
            native_movies: true,
            legacy_movie_late_stop: false,
            legacy_movie_stop_notify: false,
            legacy_zero_length_png: false,
            movie_rotation_file: None,
            movie_rotation: 0,
            fps_limit: Some(60.0), // Original iPhone is 60Hz and uses v-sync,
            record: None,
            replay: None,
            replay_loop: false,
            demo_frames: false,
            force_composition: false,
            network_access: false,
            moonlight_name: None,
            moonlight_lan: None,
            popup_errors: true,
            dumping_options: Default::default(),
            dumping_file: crate::paths::user_data_base_path().join("DUMP.txt"),
            ignore_gl_errors: false,
            zero_stack_after_guest_to_host_call: None,
        }
    }
}

impl Options {
    /// Parse the command-line argument syntax for an option. Returns `Ok(true)`
    /// if the option was valid and has been applied, or `Ok(false)` if the
    /// option was not recognized.
    pub fn parse_argument(&mut self, arg: &str) -> Result<bool, String> {
        fn rumble_multiplier(value: &str) -> Result<f32, String> {
            value
                .parse::<f32>()
                .ok()
                .filter(|v| (0.1..=4.0).contains(v))
                .ok_or_else(|| format!("Expected a rumble multiplier from 0.1 to 4.0, got {value}"))
        }

        fn parse_degrees(arg: &str, name: &str) -> Result<f32, String> {
            let arg: f32 = arg
                .parse()
                .map_err(|_| format!("Value for {name} is invalid"))?;
            if !arg.is_finite() || !(-360.0..=360.0).contains(&arg) {
                return Err(format!("Value for {name} is out of range"));
            }
            Ok(arg)
        }

        if arg == "--fullscreen" {
            self.fullscreen = true;
        } else if arg == "--auto-orientation" {
            self.auto_orientation = true;
        } else if arg == "--no-auto-orientation" {
            self.auto_orientation = false;
        } else if arg == "--upside-down" {
            self.initial_orientation = DeviceOrientation::PortraitUpsideDown;
        } else if arg == "--landscape-left" {
            self.initial_orientation = DeviceOrientation::LandscapeLeft;
        } else if arg == "--landscape-right" {
            self.initial_orientation = DeviceOrientation::LandscapeRight;
        } else if let Some(value) = arg.strip_prefix("--device-family=") {
            let parsed =
                DeviceFamily::try_from(value).map_err(|_| "Invalid device family".to_string())?;
            self.device_family = Some(parsed);
        } else if let Some(value) = arg.strip_prefix("--scale-hack=") {
            self.scale_hack = value
                .parse()
                .map_err(|_| "Invalid scale hack factor".to_string())?;
        } else if arg == "--disable-analog-stick-tilt-controls" {
            self.analog_stick_tilt_controls = false;
        } else if let Some(value) = arg.strip_prefix("--deadzone=") {
            self.deadzone = parse_degrees(value, "deadzone")?;
        } else if let Some(value) = arg.strip_prefix("--x-tilt-range=") {
            self.x_tilt_range = parse_degrees(value, "X tilt range")?;
        } else if let Some(value) = arg.strip_prefix("--y-tilt-range=") {
            self.y_tilt_range = parse_degrees(value, "Y tilt range")?;
        } else if let Some(value) = arg.strip_prefix("--x-tilt-offset=") {
            self.x_tilt_offset = parse_degrees(value, "X tilt offset")?;
        } else if let Some(value) = arg.strip_prefix("--y-tilt-offset=") {
            self.y_tilt_offset = parse_degrees(value, "Y tilt offset")?;
        } else if let Some(values) = arg.strip_prefix("--button-to-touch=") {
            let (button, coords) = values
                .split_once(',')
                .ok_or_else(|| "--button-to-touch= requires three values".to_string())?;
            let (x, y) = coords
                .split_once(',')
                .ok_or_else(|| "--button-to-touch= requires three values".to_string())?;
            let button = match button {
                "DPadLeft" => Ok(Button::DPadLeft),
                "DPadUp" => Ok(Button::DPadUp),
                "DPadRight" => Ok(Button::DPadRight),
                "DPadDown" => Ok(Button::DPadDown),
                "Start" => Ok(Button::Start),
                "A" => Ok(Button::A),
                "B" => Ok(Button::B),
                "X" => Ok(Button::X),
                "Y" => Ok(Button::Y),
                "LeftShoulder" => Ok(Button::LeftShoulder),
                _ => Err("Invalid button for --button-to-touch=".to_string()),
            }?;
            let x: f32 = x
                .parse()
                .map_err(|_| "Invalid X co-ordinate for --button-to-touch=".to_string())?;
            let y: f32 = y
                .parse()
                .map_err(|_| "Invalid Y co-ordinate for --button-to-touch=".to_string())?;
            self.button_to_touch.insert(button, (x, y));
        } else if let Some(values) = arg.strip_prefix("--stick-to-touch=") {
            let nums: [f32; 4] = values
                .split(',')
                .map(|s| s.parse::<f32>())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| "invalid --stick-to-touch".to_string())?
                .try_into()
                .map_err(|_| "--stick-to-touch= requires four values".to_string())?;

            self.stick_to_touch = Some((nums[0], nums[1], nums[2], nums[3]));
        } else if let Some(values) = arg.strip_prefix("--dpad-to-touch=") {
            let nums: [f32; 4] = values
                .split(',')
                .map(|s| s.parse::<f32>())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| "invalid --dpad-to-touch".to_string())?
                .try_into()
                .map_err(|_| "--dpad-to-touch= requires four values".to_string())?;

            self.dpad_to_touch = Some((nums[0], nums[1], nums[2], nums[3]));
        } else if let Some(value) = arg.strip_prefix("--stabilize-virtual-cursor=") {
            let (smoothing_strength, sticky_radius) = value
                .split_once(',')
                .ok_or_else(|| "--stabilize-virtual-cursor= requires two values".to_string())?;
            let smoothing_strength: f32 = smoothing_strength
                .parse()
                .ok()
                .filter(|&s| s >= 0.0)
                .ok_or_else(|| {
                    "Invalid smoothing strength for --stabilize-virtual-cursor=".to_string()
                })?;
            let sticky_radius: f32 = sticky_radius
                .parse()
                .ok()
                .filter(|&s| s >= 0.0)
                .ok_or_else(|| {
                    "Invalid sticky radius for --stabilize-virtual-cursor=".to_string()
                })?;
            self.stabilize_virtual_cursor = Some((smoothing_strength, sticky_radius));
        } else if let Some(value) = arg.strip_prefix("--gles1=") {
            self.gles1_implementation = Some(
                GLESImplementation::from_short_name(value)
                    .map_err(|_| "Unrecognized --gles1= value".to_string())?,
            );
        } else if arg == "--disable-direct-memory-access" {
            self.direct_memory_access = false;
        } else if let Some(address) = arg.strip_prefix("--gdb=") {
            let addrs = address
                .to_socket_addrs()
                .map_err(|e| format!("Could not resolve GDB server listen address: {e}"))?
                .collect();
            self.gdb_listen_addrs = Some(addrs);
        } else if let Some(value) = arg.strip_prefix("--preferred-languages=") {
            self.preferred_languages = Some(value.split(',').map(ToOwned::to_owned).collect());
        } else if arg == "--headless" {
            self.headless = true;
            // Can't show the dialog box when headless!
            self.popup_errors = false;
        } else if arg == "--compat-trace" {
            self.compat_trace = true;
            self.compat_trace_detailed = true;
        } else if arg == "--compat-summary" {
            self.compat_trace = true;
            self.compat_trace_detailed = false;
        } else if arg == "--legacy-bundle-resource-paths" {
            self.legacy_bundle_resource_paths = true;
        } else if arg == "--no-legacy-bundle-resource-paths" {
            self.legacy_bundle_resource_paths = false;
        } else if arg == "--legacy-ui-layout" {
            self.legacy_ui_layout = true;
        } else if arg == "--no-legacy-ui-layout" {
            self.legacy_ui_layout = false;
        } else if arg == "--legacy-frame-pacing" {
            self.legacy_frame_pacing = true;
        } else if arg == "--no-legacy-frame-pacing" {
            self.legacy_frame_pacing = false;
        } else if arg == "--isolated-fullscreen" {
            self.isolated_fullscreen = true;
        } else if arg == "--no-isolated-fullscreen" {
            self.isolated_fullscreen = false;
        } else if arg == "--legacy-gpu-composition" {
            self.legacy_gpu_composition = true;
        } else if arg == "--no-legacy-gpu-composition" {
            self.legacy_gpu_composition = false;
        } else if arg == "--legacy-objc-cache" {
            self.legacy_objc_cache = true;
        } else if arg == "--no-legacy-objc-cache" {
            self.legacy_objc_cache = false;
        } else if arg == "--no-compat-trace" {
            self.compat_trace = false;
        } else if arg == "--legacy-2d-audio" {
            self.legacy_2d_audio = true;
        } else if arg == "--no-legacy-2d-audio" {
            self.legacy_2d_audio = false;
        } else if arg == "--trism-menu-sound" {
            self.trism_menu_sound = true;
        } else if arg == "--no-trism-menu-sound" {
            self.trism_menu_sound = false;
        } else if arg == "--thps2-rumble" {
            self.thps2_rumble = true;
        } else if let Some(value) = arg.strip_prefix("--thps2-rumble-scale=") {
            self.thps2_rumble_scale = rumble_multiplier(value)?;
        } else if let Some(value) = arg.strip_prefix("--thps2-rumble-intensity=") {
            self.thps2_rumble_intensity = rumble_multiplier(value)?;
        } else if arg == "--vibration" {
            self.vibration = true;
        } else if arg == "--no-vibration" {
            self.vibration = false;
        } else if arg == "--native-movies" {
            self.native_movies = true;
        } else if arg == "--no-native-movies" {
            self.native_movies = false;
        } else if arg == "--legacy-zero-length-png" {
            self.legacy_zero_length_png = true;
        } else if arg == "--no-legacy-zero-length-png" {
            self.legacy_zero_length_png = false;
        } else if arg == "--legacy-movie-late-stop" {
            self.legacy_movie_late_stop = true;
        } else if arg == "--no-legacy-movie-late-stop" {
            self.legacy_movie_late_stop = false;
        } else if arg == "--legacy-movie-stop-notify" {
            self.legacy_movie_stop_notify = true;
        } else if arg == "--no-legacy-movie-stop-notify" {
            self.legacy_movie_stop_notify = false;
        } else if let Some(name) = arg.strip_prefix("--movie-rotation-file=") {
            self.movie_rotation_file = (!name.is_empty()).then(|| name.to_owned());
        } else if let Some(value) = arg.strip_prefix("--movie-rotation=") {
            self.movie_rotation = match value {
                "0" => 0,
                "90" => 90,
                "180" => 180,
                "270" => 270,
                _ => return Err("--movie-rotation= must be 0, 90, 180 or 270".to_string()),
            };
        } else if arg == "--frame-generation=2" {
            self.frame_generation = true;
        } else if arg == "--frame-generation=off" {
            self.frame_generation = false;
        } else if arg == "--print-distinct-fps" {
            self.print_distinct_fps = true;
            self.print_fps = true;
        } else if arg == "--print-fps" {
            self.print_fps = true;
        } else if let Some(value) = arg.strip_prefix("--fps-limit=") {
            if value == "off" {
                self.fps_limit = None;
            } else {
                let limit: f64 = value
                    .parse()
                    .ok()
                    .filter(|&v| v > 0.0)
                    .ok_or_else(|| "Invalid value for --fps-limit=".to_string())?;
                self.fps_limit = Some(limit);
            }
        } else if let Some(path) = arg.strip_prefix("--record=") {
            if path.is_empty() { return Err("Missing recording path".into()); }
            self.record = Some(path.into());
        } else if let Some(path) = arg.strip_prefix("--replay=") {
            if path.is_empty() { return Err("Missing replay path".into()); }
            self.replay = Some(path.into());
        } else if arg == "--replay-loop" {
            self.replay_loop = true;
        } else if arg == "--demo-frames" {
            self.demo_frames = true;
        } else if arg == "--force-composition" {
            self.force_composition = true;
        } else if let Some(name) = arg.strip_prefix("--moonlight-name=") {
            if name.is_empty() || name.len() > 14
                || !name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
            {
                return Err("Use 1-14 letters A-Z, digits, hyphens or underscores for the LAN name".into());
            }
            self.moonlight_name = Some(name.to_string());
        } else if arg == "--moonlight-lan" {
            self.moonlight_lan = Some(std::net::Ipv4Addr::BROADCAST);
        } else if let Some(value) = arg.strip_prefix("--moonlight-lan=") {
            let ip: std::net::Ipv4Addr = value.parse().map_err(|_| "Expected a private IPv4 address")?;
            if !(ip.is_private() || ip.is_link_local() || ip.is_loopback()) { return Err("Expected a private IPv4 address".into()); }
            self.moonlight_lan = Some(ip);
        } else if arg == "--allow-network-access" {
            self.network_access = true;
        } else if arg == "--no-error-popup" {
            self.popup_errors = false;
        } else if let Some(values) = arg.strip_prefix("--dump=") {
            self.dumping_options = parse_dump_options(values)?;
        } else if let Some(path) = arg.strip_prefix("--dump-file=") {
            self.dumping_file = crate::paths::user_data_base_path().join(path);
        } else if arg == "--ignore-gl-errors" {
            self.ignore_gl_errors = true;
        } else if let Some(value) = arg.strip_prefix("--zero-stack-after-guest-to-host-call=") {
            self.zero_stack_after_guest_to_host_call = Some(value.parse().map_err(|_| {
                "Invalid value for --zero-stack-after-guest-to-host-call=".to_string()
            })?);
        } else {
            return Ok(false);
        };
        Ok(true)
    }
}

/// Try to get app-specific options from a file.
///
/// Returns [Ok] if there is no error when reading the file, otherwise [Err].
/// The [Ok] value is a [Some] with the options if they could be found, or
/// [None] if no options were found for this app.
pub fn get_options_from_file<F: Read>(
    file: F,
    app_id: &str,
    version: &str,
) -> Result<Option<String>, String> {
    let file = BufReader::new(file);
    for (line_no, line) in BufRead::lines(file).enumerate() {
        // Line numbering usually starts from 1
        let line_no = line_no + 1;

        let line = line.map_err(|e| format!("Error while reading line {line_no}: {e}"))?;

        // # for single-line comments
        let line = if let Some((rest, _)) = line.split_once('#') {
            rest
        } else {
            &line
        };

        // Empty/all-comment lines ignored
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        let (line_app_id, line_options) = line.split_once(':').ok_or_else(|| format!("Line {line_no} is not a comment and is missing a colon (:) to separate the app ID from the options"))?;
        let line_app_id = line_app_id.trim();

        // Keep first-match semantics. Put version overrides before a general entry.
        if line_app_id != app_id && line_app_id.split_once('@') != Some((app_id, version)) {
            continue;
        }

        let line_options = line_options.trim();
        if line_options.is_empty() {
            return Ok(None);
        } else {
            return Ok(Some(line_options.to_string()));
        }
    }
    Ok(None)
}

#[derive(Default, Clone)]
pub struct DumpingOptions {
    pub linking_info: bool,
    pub symbols: bool,
}

impl DumpingOptions {
    /// Check if any of the dumping options are active.
    pub fn any(&self) -> bool {
        self.linking_info || self.symbols
    }
}

fn parse_dump_options(options: &str) -> Result<DumpingOptions, String> {
    let mut dumping_options = DumpingOptions::default();
    for opt in options.split(",") {
        if opt == "linking-info" {
            // Dumps linked symbols, classes and selectors for the given app
            dumping_options.linking_info = true;
        } else if opt == "symbols" {
            // Dumps touchHLE provided symbols and exits
            dumping_options.symbols = true;
        } else {
            return Err(format!("Unrecognized option {opt} for --dump=..."));
        }
    }
    Ok(dumping_options)
}

#[cfg(test)]
mod presentation_tests {
    use super::*;

    #[test]
    fn diagnostics_and_frame_generation_are_independent() {
        let mut options = Options::default();
        assert!(!options.frame_generation && !options.print_fps && !options.print_distinct_fps);
        assert!(options.parse_argument("--frame-generation=2").unwrap());
        assert!(options.frame_generation && !options.print_fps);
        assert!(options.parse_argument("--frame-generation=off").unwrap());
        assert!(options.parse_argument("--print-fps").unwrap());
        assert!(!options.frame_generation && !options.print_distinct_fps);
        assert!(options.parse_argument("--print-distinct-fps").unwrap());
        assert!(options.print_distinct_fps && !options.frame_generation);
    }
}

#[test]
fn versioned_profiles_match_exactly() {
    let profiles = b"game@1.3: --landscape-right\ngame: --auto-orientation\n";
    for (version, expected) in [("1.3", "--landscape-right"), ("1.30", "--auto-orientation")] {
        assert_eq!(
            get_options_from_file(&profiles[..], "game", version)
                .unwrap()
                .as_deref(),
            Some(expected)
        );
    }
}
