/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Optional controller feedback for the iOS port of THPS2.
use crate::{
    dyld::Dyld,
    mach_o::MachO,
    mem::{Mem, MutPtr},
    options::Options,
    Environment,
};

const ON: &str = "__Z18PCINPUT_ActuatorOnhthh";
const OFF: &str = "__Z19PCINPUT_ActuatorOffhh";

pub(crate) fn install(version: &str, bin: &MachO, dyld: &mut Dyld, mem: &mut Mem) {
    let stubs = [(ON, 0x1411ac), (OFF, 0x1411b0)];
    if !matches!(version, "1.02" | "1.2.1")
        || !stubs.iter().all(|&(name, addr)| {
            bin.exported_symbols.get(name) == Some(&addr)
                && bin.sections.iter().any(|s| {
                    s.name == "__text"
                        && s.addr <= addr
                        && addr + 4 <= s.addr.saturating_add(s.size)
                })
                && mem.read(MutPtr::<u32>::from_bits(addr)) == 0xe12fff1e
        })
    {
        log!("THPS2 rumble: unsupported executable, leaving it untouched");
        return;
    }
    dyld.bind_return_stub(
        mem,
        stubs[0].1,
        ON,
        &(on as fn(&mut Environment, u32, u32, u32, u32)),
    );
    log!("THPS2 rumble enabled");
}

// Pad_Update clears both motors on every frame without a console pad.
// Leave the off stub alone and let each finite host pulse expire instead.
// Treat the game's duration as 60 Hz ticks. Bound even malformed requests.
fn pulse(
    options: &Options,
    pad: u32,
    ticks: u32,
    motor: u32,
    power: u32,
) -> Option<(u32, u16, u16)> {
    if pad != 0 || ticks == 0 || !(1..=255).contains(&power) {
        return None;
    }
    // Scale before rounding, so two ticks at 3x last exactly 100 ms.
    let ms = (ticks as f32 * options.thps2_rumble_scale * 1000.0 / 60.0)
        .round()
        .clamp(1.0, 500.0) as u32;
    let amplitude = |power: u32| {
        (power as f32 * options.thps2_rumble_intensity)
            .round()
            .clamp(1.0, 255.0) as u16
            * 257
    };
    match motor {
        // Original small motor is binary, large motor is variable.
        0 => Some((ms, 0, amplitude(255))),
        1 => Some((ms, amplitude(power), 0)),
        _ => None,
    }
}

fn on(env: &mut Environment, pad: u32, ticks: u32, motor: u32, power: u32) {
    let Some((ms, low, high)) = pulse(&env.options, pad, ticks, motor, power) else {
        return;
    };
    if env.window.is_none() || !env.options.vibration {
        return;
    }
    let result = env.on_parent_stack_in_coroutine(|window, _| window.rumble(ms, Some((low, high))));
    static FIRST_PULSE: std::sync::Once = std::sync::Once::new();
    FIRST_PULSE.call_once(|| {
        let output = low.max(high) / 257;
        log!("THPS2 rumble: {result} ({ms} ms, motor {motor}, power {power}, output {output})");
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opt_in() {
        let mut options = crate::options::Options::default();
        assert!(!options.thps2_rumble);
        assert!(options.parse_argument("--no-vibration").unwrap());
        assert!(options.parse_argument("--thps2-rumble").unwrap());
        assert!(options.thps2_rumble && !options.vibration);
    }

    #[test]
    fn tuning() {
        let mut o = Options::default();
        for bad in ["", "NaN", "inf", "0", "-1", "4.01", "abc"] {
            assert!(o
                .parse_argument(&format!("--thps2-rumble-scale={bad}"))
                .is_err());
        }
        assert!(o.parse_argument("--thps2-rumble-scale=3").unwrap());
        assert!(o.parse_argument("--thps2-rumble-intensity=1.5").unwrap());
        assert!(!o.thps2_rumble);
        assert_eq!(pulse(&o, 0, 2, 1, 255), Some((100, 65535, 0)));
        assert_eq!(pulse(&o, 0, 6, 1, 120), Some((300, 180 * 257, 0)));
        assert_eq!(pulse(&o, 0, 12, 1, 255), Some((500, 65535, 0)));
        assert!(o.parse_argument("--thps2-rumble-intensity=0.5").unwrap());
        assert_eq!(pulse(&o, 0, 2, 0, 1), Some((100, 0, 128 * 257)));
    }

    #[test]
    fn game_pulses() {
        let options = Options::default();
        let pulse = |p, t, m, a| super::pulse(&options, p, t, m, a);
        assert_eq!(pulse(0, 2, 1, 255), Some((33, 65535, 0)));
        assert_eq!(pulse(0, 8, 1, 150), Some((133, 38550, 0)));
        assert_eq!(pulse(0, 2, 0, 1), Some((33, 0, 65535)));
        assert_eq!(pulse(0, u32::MAX, 1, 1), Some((500, 257, 0)));
        for args in [
            (1, 2, 1, 255),
            (0, 0, 1, 1),
            (0, 1, 2, 1),
            (0, 1, 1, 0),
            (0, 1, 1, 256),
        ] {
            assert_eq!(pulse(args.0, args.1, args.2, args.3), None);
        }
    }
}
