/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `UIDevice`.

use crate::dyld::ConstantExports;
use crate::dyld::HostConstant;
use crate::environment::Environment;
use crate::frameworks::foundation::ns_string::get_static_str;
use crate::frameworks::foundation::{ns_string, NSInteger};
use crate::msg_class;
use crate::objc::{
    id, msg, objc_classes, todo_objc_setter, ClassExports, NSZonePtr, TrivialHostObject,
};
use crate::window::{get_battery_status, BatteryState, DeviceFamily, DeviceOrientation};

use std::time::{Duration, Instant};

pub const UIDeviceOrientationDidChangeNotification: &str =
    "UIDeviceOrientationDidChangeNotification";

pub type UIDeviceOrientation = NSInteger;
#[allow(dead_code)]
pub const UIDeviceOrientationUnknown: UIDeviceOrientation = 0;
pub const UIDeviceOrientationPortrait: UIDeviceOrientation = 1;
pub const UIDeviceOrientationPortraitUpsideDown: UIDeviceOrientation = 2;
pub const UIDeviceOrientationLandscapeLeft: UIDeviceOrientation = 3;
pub const UIDeviceOrientationLandscapeRight: UIDeviceOrientation = 4;
#[allow(dead_code)]
pub const UIDeviceOrientationFaceUp: UIDeviceOrientation = 5;
#[allow(dead_code)]
pub const UIDeviceOrientationFaceDown: UIDeviceOrientation = 6;

pub type UIDeviceBatteryState = NSInteger;
pub const UIDeviceBatteryStateUnknown: UIDeviceBatteryState = 0;
pub const UIDeviceBatteryStateUnplugged: UIDeviceBatteryState = 1;
pub const UIDeviceBatteryStateCharging: UIDeviceBatteryState = 2;
pub const UIDeviceBatteryStateFull: UIDeviceBatteryState = 3;

type UIUserInterfaceIdiom = NSInteger;
#[allow(dead_code)]
const UIUserInterfaceIdiomUnspecified: UIUserInterfaceIdiom = -1;
const UIUserInterfaceIdiomPhone: UIUserInterfaceIdiom = 0;
const UIUserInterfaceIdiomPad: UIUserInterfaceIdiom = 1;

#[derive(Default)]
pub struct State {
    current_device: Option<id>,
    is_generating_device_orientation_notifications: bool,
    next_sample: Option<Instant>,
    tilt: TiltTracker,
}
impl State {
    pub fn is_generating_device_orientation_notifications(&self) -> bool {
        self.is_generating_device_orientation_notifications
    }
}

pub const CONSTANTS: ConstantExports = &[(
    "_UIDeviceOrientationDidChangeNotification",
    HostConstant::NSString(UIDeviceOrientationDidChangeNotification),
)];

pub const CLASSES: ClassExports = objc_classes! {

(env, this, _cmd);

@implementation UIDevice: NSObject

+ (id)currentDevice {
    if let Some(device) = env.framework_state.uikit.ui_device.current_device {
        device
    } else {
        let new = msg_class![env; _touchHLE_UIDevice_Static alloc];
        env.framework_state.uikit.ui_device.current_device = Some(new);
        new
    }
}

- (())beginGeneratingDeviceOrientationNotifications {
    log_dbg!("[UIDevice beginGeneratingDeviceOrientationNotifications]");
    env.framework_state.uikit.ui_device.is_generating_device_orientation_notifications = true;
}
- (())endGeneratingDeviceOrientationNotifications {
    log_dbg!("[UIDevice endGeneratingDeviceOrientationNotifications]");
    let state = &mut env.framework_state.uikit.ui_device;
    state.is_generating_device_orientation_notifications = false;
    state.tilt = TiltTracker::default();
    state.next_sample = None;
}
- (bool)isGeneratingDeviceOrientationNotifications {
    let res = env.framework_state.uikit.ui_device.is_generating_device_orientation_notifications;
    log_dbg!("[UIDevice isGeneratingDeviceOrientationNotifications] -> {}", res);
    res
}

- (id)model {
    // TODO: Hardcoded to iPhone for now
    ns_string::get_static_str(env, "iPhone")
}
- (id)localizedModel {
    // TODO: localization
    msg![env; this model]
}

- (id)name {
    use crate::frameworks::foundation::ns_net_service_browser as lan;
    if lan::enabled(env) {
        return lan::player(env);
    }
    // TODO: Hardcoded to iPhone for now
    ns_string::get_static_str(env, "iPhone")
}

- (id)systemName {
    ns_string::get_static_str(env, "iPhone OS")
}

// NSString
- (id)systemVersion {
    ns_string::get_static_str(env, "2.0")
}

- (id)uniqueIdentifier {
    // Aspen Simulator returns (null) here
    // A device unique identifier must be 40 characters long
    ns_string::get_static_str(env, "touchHLEdevice..........................")
}

- (bool)isMultitaskingSupported {
    false
}

- (UIDeviceOrientation)orientation {
    match env.window().current_rotation() {
        DeviceOrientation::Portrait => UIDeviceOrientationPortrait,
        DeviceOrientation::PortraitUpsideDown => UIDeviceOrientationPortraitUpsideDown,
        DeviceOrientation::LandscapeLeft => UIDeviceOrientationLandscapeLeft,
        DeviceOrientation::LandscapeRight => UIDeviceOrientationLandscapeRight
    }
}
- (())setOrientation:(UIDeviceOrientation)orientation {
    let prev_orientation = env.window().current_rotation();
    env.on_parent_stack_in_coroutine(|window, _| {window.rotate_device(match orientation {
        UIDeviceOrientationPortrait => DeviceOrientation::Portrait,
        UIDeviceOrientationPortraitUpsideDown => DeviceOrientation::PortraitUpsideDown,
        UIDeviceOrientationLandscapeLeft => DeviceOrientation::LandscapeLeft,
        UIDeviceOrientationLandscapeRight => DeviceOrientation::LandscapeRight,
        _ => unimplemented!("Orientation {} not handled yet", orientation),
    })});
    if prev_orientation != env.window().current_rotation() {
        generate_device_orientation_notification(env);
    }
}

- (bool)isBatteryMonitoringEnabled {
    true
}
- (())setBatteryMonitoringEnabled:(bool)enabled {
    todo_objc_setter!(this, enabled);
    assert!(enabled);
}
- (f32)batteryLevel {
    let pct = get_battery_status().0;
    if pct < 0 {
        log_dbg!("batteryLevel percentage could not be determined, returning 100% for compatibility");
        return 1.0
    }
    pct as f32 / 100.0 // narrow down to 0.0 - 1.0
}
- (UIDeviceBatteryState)batteryState {
    match get_battery_status().1 {
        BatteryState::Unknown => UIDeviceBatteryStateUnknown,
        BatteryState::OnBattery => UIDeviceBatteryStateUnplugged,
        BatteryState::NoBattery | BatteryState::Charging => UIDeviceBatteryStateCharging,
        BatteryState::Full => UIDeviceBatteryStateFull,
    }
}

- (UIUserInterfaceIdiom)userInterfaceIdiom {
    match env.window().device_family() {
        DeviceFamily::iPhone => UIUserInterfaceIdiomPhone,
        DeviceFamily::iPad => UIUserInterfaceIdiomPad,
    }
}

@end

// Private static implementation of UIDevice, used for the current device
@implementation _touchHLE_UIDevice_Static: UIDevice

+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc.alloc_static_object(
        this,
        Box::new(TrivialHostObject),
        &mut env.mem
    )
}

- (id) retain { this }
- (()) release {}
- (id) autorelease { this }

@end

};

pub fn generate_device_orientation_notification(env: &mut Environment) {
    let center: id = msg_class![env; NSNotificationCenter defaultCenter];
    let name = get_static_str(env, UIDeviceOrientationDidChangeNotification);
    let device: id = msg_class![env; UIDevice currentDevice];
    let _: () = msg![env; center postNotificationName:name object:device];
}

// UIDevice notifications work even when no UIAccelerometer delegate exists.
#[derive(Default)]
struct TiltTracker {
    pending: Option<(DeviceOrientation, Instant)>,
}

impl TiltTracker {
    fn update(
        &mut self,
        now: Instant,
        current: DeviceOrientation,
        gravity: Option<(f32, f32, f32)>,
    ) -> Option<DeviceOrientation> {
        use DeviceOrientation::*;
        let candidate = gravity.and_then(|(x, y, z)| {
            // Reject shocks, near-flat readings and ambiguous diagonals.
            let g2 = x * x + y * y + z * z;
            if !(0.64..=1.44).contains(&g2)
                || x.abs().max(y.abs()) < 0.60
                || (x.abs() - y.abs()).abs() < 0.20
            {
                return None;
            }
            if x.abs() > y.abs() {
                Some(if x < 0.0 {
                    LandscapeLeft
                } else {
                    LandscapeRight
                })
            } else if y < 0.0 {
                Some(Portrait)
            } else {
                // Leave upside-down handling to the app.
                None
            }
        });
        let Some(next) = candidate.filter(|&o| o != current) else {
            self.pending = None;
            return None;
        };
        if let Some((previous, since)) = self.pending {
            if previous == next {
                if now.duration_since(since) >= Duration::from_millis(250) {
                    self.pending = None;
                    return Some(next);
                }
                return None;
            }
        }
        self.pending = Some((next, now));
        None
    }
}

pub(super) fn poll_orientation(env: &mut Environment) -> Option<Instant> {
    let state = &env.framework_state.uikit.ui_device;
    if !env.options.auto_orientation || !state.is_generating_device_orientation_notifications {
        return None;
    }
    let now = Instant::now();
    if let Some(due) = state.next_sample {
        if now < due {
            return Some(due);
        }
    }
    let current = env.window().current_rotation();
    let gravity = env.window().orientation_gravity(&env.options);
    let state = &mut env.framework_state.uikit.ui_device;
    let due = now + Duration::from_millis(50);
    state.next_sample = Some(due);
    if let Some(next) = state.tilt.update(now, current, gravity) {
        log!("Device tilt: {:?} -> {:?}", current, next);
        env.on_parent_stack_in_coroutine(|window, _| window.rotate_device(next));
        generate_device_orientation_notification(env);
    }
    Some(due)
}

#[cfg(test)]
mod tests {
    use super::*;
    use DeviceOrientation::*;

    #[test]
    fn stable_tilt_switches_once_in_each_direction() {
        let mut tracker = TiltTracker::default();
        let mut now = Instant::now();
        for (from, sample, to) in [
            (Portrait, (-0.9, 0.1, -0.3), LandscapeLeft),
            (LandscapeLeft, (0.9, 0.1, -0.3), LandscapeRight),
            (LandscapeRight, (0.0, -0.8, -0.6), Portrait),
        ] {
            assert_eq!(tracker.update(now, from, Some(sample)), None);
            now += Duration::from_millis(249);
            assert_eq!(tracker.update(now, from, Some(sample)), None);
            now += Duration::from_millis(1);
            assert_eq!(tracker.update(now, from, Some(sample)), Some(to));
            assert_eq!(tracker.update(now, to, Some(sample)), None);
        }
    }

    #[test]
    fn uncertain_readings_cancel_pending_rotation() {
        let mut tracker = TiltTracker::default();
        let mut now = Instant::now();
        for interrupted in [
            None,
            Some((0.0, 0.0, -1.0)),
            Some((0.71, -0.70, 0.0)),
            Some((2.0, 0.0, 0.0)),
            Some((0.0, -1.0, 0.0)),
            Some((0.0, 1.0, 0.0)),
        ] {
            let left = Some((-1.0, 0.0, 0.0));
            assert_eq!(tracker.update(now, Portrait, left), None);
            now += Duration::from_millis(150);
            assert_eq!(tracker.update(now, Portrait, interrupted), None);
            now += Duration::from_millis(150);
            assert_eq!(tracker.update(now, Portrait, left), None);
        }
    }
}
