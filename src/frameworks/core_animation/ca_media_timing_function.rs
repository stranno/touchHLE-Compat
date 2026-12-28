/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `CAMediaTimingFunction`

use std::collections::HashMap;

use crate::dyld::{ConstantExports, HostConstant};
use crate::frameworks::foundation::ns_string::to_rust_string;
use crate::objc::{autorelease, id, objc_classes, retain, ClassExports, HostObject, NSZonePtr};
use crate::{msg, msg_class};

#[derive(Default)]
pub(super) struct State {
    named_functions: HashMap<&'static str, id>,
}

pub type CAMediaTimingFunctionName = id; // NSString*

pub const kCAMediaTimingFunctionDefault: &str = "default";
pub const kCAMediaTimingFunctionEaseIn: &str = "easeIn";
pub const kCAMediaTimingFunctionEaseInEaseOut: &str = "easeInEaseOut";
pub const kCAMediaTimingFunctionEaseOut: &str = "easeOut";
pub const kCAMediaTimingFunctionLinear: &str = "linear";

pub const CONSTANTS: ConstantExports = &[
    (
        "_kCAMediaTimingFunctionDefault",
        HostConstant::NSString(kCAMediaTimingFunctionDefault),
    ),
    (
        "_kCAMediaTimingFunctionEaseIn",
        HostConstant::NSString(kCAMediaTimingFunctionEaseIn),
    ),
    (
        "_kCAMediaTimingFunctionEaseInEaseOut",
        HostConstant::NSString(kCAMediaTimingFunctionEaseInEaseOut),
    ),
    (
        "_kCAMediaTimingFunctionEaseOut",
        HostConstant::NSString(kCAMediaTimingFunctionEaseOut),
    ),
    (
        "_kCAMediaTimingFunctionLinear",
        HostConstant::NSString(kCAMediaTimingFunctionLinear),
    ),
];

#[derive(Default)]
struct CAMediaTimingFunctionHostObject {
    control_points: [[f32; 2]; 2],
}
impl HostObject for CAMediaTimingFunctionHostObject {}
impl CAMediaTimingFunctionHostObject {
    fn solve_for_input(&self, input: f32) -> f32 {
        // A timing function has a normalized input. Do not feed NaN to
        // comparisons in the inversion below (e.g. invalid animation timing).
        if input.is_nan() {
            return 0.0;
        }
        let input = input.clamp(0.0, 1.0);
        if input == 0.0 || input == 1.0 {
            return input;
        }

        // X must be a valid timing curve; Y may overshoot [0, 1].
        // Fall back to linear interpolation for non-finite controls or
        // invalid X coordinates instead of propagating an invalid value.
        if self.control_points.iter().flatten().any(|v| !v.is_finite())
            || self.control_points.iter().any(|p| !(0.0..=1.0).contains(&p[0]))
        {
            return input;
        }
        if self.control_points.iter().all(|p| p[0] == p[1]) {
            return input;
        }

        // Invert the monotonic X coordinate of the cubic Bezier. The old
        // f32 search could stall once the midpoint rounded to an endpoint
        // while the X error still exceeded f32::EPSILON. Use f64 internally
        // and a fixed iteration budget so even flat curves always terminate.
        let input = f64::from(input);
        let mut lower = 0.0;
        let mut upper = 1.0;
        for _ in 0..40 {
            let t = (lower + upper) * 0.5;
            let x = self.coord_in_curve(t, 0);
            if x == input {
                return self.coord_in_curve(t, 1) as f32;
            }
            if input > x {
                lower = t;
            } else {
                upper = t;
            }
        }
        self.coord_in_curve((lower + upper) * 0.5, 1) as f32
    }

    fn coord_in_curve(&self, t: f64, x_or_y: usize) -> f64 {
        // Four-point cubic Bezier with fixed endpoints (0,0) and (1,1).
        let u = 1.0 - t;
        3.0 * u * u * t * f64::from(self.control_points[0][x_or_y])
            + 3.0 * u * t * t * f64::from(self.control_points[1][x_or_y])
            + t * t * t
    }
}

pub const CLASSES: ClassExports = objc_classes! {

(env, this, _cmd);

@implementation CAMediaTimingFunction: NSObject

+ (id)allocWithZone:(NSZonePtr)_zone {
    let host_object = Box::<CAMediaTimingFunctionHostObject>::default();
    env.objc.alloc_object(this, host_object, &mut env.mem)
}

+ (id)functionWithName:(CAMediaTimingFunctionName)name {
    let name_string = to_rust_string(env, name);
    let object: Option<id> = env.framework_state.core_animation.ca_media_timing_function.named_functions.get(name_string.as_ref()).copied();
    let object = if let Some(object) = object {
        object
    } else {
        let (name_str, object) = match &*name_string {
            kCAMediaTimingFunctionDefault => (kCAMediaTimingFunctionDefault, msg_class![env; CAMediaTimingFunction functionWithControlPoints: 0.25f32 : 0.10f32 : 0.25f32 : 1.00f32]),
            kCAMediaTimingFunctionEaseIn => (kCAMediaTimingFunctionEaseIn, msg_class![env; CAMediaTimingFunction functionWithControlPoints: 0.42f32 : 0.0f32 : 1.0f32 : 1.0f32]),
            kCAMediaTimingFunctionEaseInEaseOut => (kCAMediaTimingFunctionEaseInEaseOut, msg_class![env; CAMediaTimingFunction functionWithControlPoints: 0.42f32 : 0.0f32 : 0.58f32 : 1.0f32]),
            kCAMediaTimingFunctionEaseOut => (kCAMediaTimingFunctionEaseOut, msg_class![env; CAMediaTimingFunction functionWithControlPoints: 0.0f32 : 0.0f32 : 0.58f32 : 1.0f32]),
            kCAMediaTimingFunctionLinear => (kCAMediaTimingFunctionLinear, msg_class![env; CAMediaTimingFunction functionWithControlPoints: 0.0f32 : 0.0f32 : 1.0f32 : 1.0f32]),
            _ => panic!("Attempted to instance CAMediaTimingFunction with unknown name {name_string}"),
        };
        env.framework_state.core_animation.ca_media_timing_function.named_functions.insert(name_str, object);
        retain(env, object)
    };
    log_dbg!("[CAMediaTimingFunction functionWithName:{:?} ({:?})] -> {:?}", name, name_string, object);
    object
}

+ (id)functionWithControlPoints:(f32) c1x
                               :(f32) c1y
                               :(f32) c2x
                               :(f32) c2y {
    let object = msg![env; this alloc];
    let object = msg![env; object initWithControlPoints:c1x : c1y : c2x : c2y];
    autorelease(env, object)
}

- (id)initWithControlPoints:(f32) c1x
                           :(f32) c1y
                           :(f32) c2x
                           :(f32) c2y {
    let host_object = env.objc.borrow_mut::<CAMediaTimingFunctionHostObject>(this);
    host_object.control_points = [
        [c1x, c1y],
        [c2x, c2y],
    ];
    this
}

// Private method, undocumented.
// Using the original name from the header files in case an app overrides it
- (f32)_solveForInput:(f32) input {
    env.objc.borrow::<CAMediaTimingFunctionHostObject>(this).solve_for_input(input)
}

@end

};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_solve_for_input_rounding_regression() {
        let ease_in = CAMediaTimingFunctionHostObject {
            control_points: [[0.42, 0.0], [1.0, 1.0]],
        };
        // This input can leave the old f32 bisection stuck at a midpoint
        // with an X residual equal to f32::EPSILON.
        let value = ease_in.solve_for_input(f32::from_bits(0x3f3d25e8));
        assert!((value - 0.60668624).abs() < 0.0001, "{value}");

        let linear = CAMediaTimingFunctionHostObject {
            control_points: [[0.0, 0.0], [1.0, 1.0]],
        };
        let input = f32::from_bits(0x3f03ef12);
        assert_eq!(linear.solve_for_input(input), input);
    }

    #[test]
    fn test_solve_for_input_degenerate_and_invalid_values() {
        let timing = CAMediaTimingFunctionHostObject {
            control_points: [[1.0, 0.0], [0.0, 1.0]],
        };
        for input in [0.0, 0.49999997, 0.5, 0.50000006, 1.0] {
            let output = timing.solve_for_input(input);
            assert!(output.is_finite() && (0.0..=1.0).contains(&output));
        }
        assert_eq!(timing.solve_for_input(0.5), 0.5);
        assert_eq!(timing.solve_for_input(f32::NAN), 0.0);
        assert_eq!(timing.solve_for_input(f32::NEG_INFINITY), 0.0);
        assert_eq!(timing.solve_for_input(f32::INFINITY), 1.0);

        let invalid = CAMediaTimingFunctionHostObject {
            control_points: [[f32::NAN, 0.0], [0.5, 1.0]],
        };
        assert_eq!(invalid.solve_for_input(0.25), 0.25);
        let overshooting = CAMediaTimingFunctionHostObject {
            control_points: [[0.25, 2.0], [0.75, 2.0]],
        };
        assert!(overshooting.solve_for_input(0.5) > 1.0);
    }

    #[test]
    fn test_linear_solve_for_input() {
        let linear = CAMediaTimingFunctionHostObject {
            control_points: [[0.0, 0.0], [1.0, 1.0]],
        };
        {
            let input = 0.0;
            let solution = linear.solve_for_input(input);
            let expected = 0.0;
            assert!(
                (solution - expected).abs() < 0.0001,
                "For input {} value {}, expected {}",
                input,
                solution,
                expected
            );
        }
        {
            let input = 0.25;
            let solution = linear.solve_for_input(input);
            let expected = 0.25;
            assert!(
                (solution - expected).abs() < 0.0001,
                "For input {} value {}, expected {}",
                input,
                solution,
                expected
            );
        }
        {
            let input = 0.50;
            let solution = linear.solve_for_input(input);
            let expected = 0.50;
            assert!(
                (solution - expected).abs() < 0.0001,
                "For input {} value {}, expected {}",
                input,
                solution,
                expected
            );
        }
        {
            let input = 0.75;
            let solution = linear.solve_for_input(input);
            let expected = 0.75;
            assert!(
                (solution - expected).abs() < 0.0001,
                "For input {} value {}, expected {}",
                input,
                solution,
                expected
            );
        }
        {
            let input = 1.00;
            let solution = linear.solve_for_input(input);
            let expected = 1.00;
            assert!(
                (solution - expected).abs() < 0.0001,
                "For input {} value {}, expected {}",
                input,
                solution,
                expected
            );
        }
    }

    #[test]
    fn test_ease_in_ease_out_solve_for_input() {
        let easeInEaseOut = CAMediaTimingFunctionHostObject {
            control_points: [[0.42, 0.0], [0.58, 1.0]],
        };
        {
            let input = 0.00;
            let solution = easeInEaseOut.solve_for_input(input);
            let expected = 0.0000;
            assert!(
                (solution - expected).abs() < 0.0001,
                "For input {} value {}, expected {}",
                input,
                solution,
                expected
            );
        }
        {
            let input = 0.25;
            let solution = easeInEaseOut.solve_for_input(input);
            let expected = 0.1291;
            assert!(
                (solution - expected).abs() < 0.0001,
                "For input {} value {}, expected {}",
                input,
                solution,
                expected
            );
        }
        {
            let input = 0.50;
            let solution = easeInEaseOut.solve_for_input(input);
            let expected = 0.5000;
            assert!(
                (solution - expected).abs() < 0.0001,
                "For input {} value {}, expected {}",
                input,
                solution,
                expected
            );
        }
        {
            let input = 0.75;
            let solution = easeInEaseOut.solve_for_input(input);
            let expected = 0.8708;
            assert!(
                (solution - expected).abs() < 0.0001,
                "For input {} value {}, expected {}",
                input,
                solution,
                expected
            );
        }
        {
            let input = 1.00;
            let solution = easeInEaseOut.solve_for_input(input);
            let expected = 1.000;
            assert!(
                (solution - expected).abs() < 0.0001,
                "For input {} value {}, expected {}",
                input,
                solution,
                expected
            );
        }
    }
}
