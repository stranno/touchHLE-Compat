/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Helpers for the opt-in legacy frame pacing profile.
use std::time::{Duration, Instant};

pub(crate) fn bounded_wait(ordinary: Duration, deadline: Instant, now: Instant) -> Duration {
    ordinary.min(deadline.saturating_duration_since(now))
}

/// Schedule periodic refreshes at least one display interval after a forced
/// fresh-frame composition has finished, without holding up new forced frames.
pub(crate) fn coalesced_deadline(next: Instant, completed: Instant, interval: Duration) -> Instant {
    next.max(completed.checked_add(interval).unwrap_or(next))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_cf_wait_is_limited_and_expired_wait_does_not_sleep() {
        let now = Instant::now();
        let ordinary = Duration::from_millis(16);
        assert_eq!(bounded_wait(ordinary, now + Duration::from_millis(2), now), Duration::from_millis(2));
        assert_eq!(bounded_wait(ordinary, now, now), Duration::ZERO);
        assert_eq!(bounded_wait(ordinary, now + Duration::from_millis(2), now + Duration::from_millis(3)), Duration::ZERO);
        assert_eq!(bounded_wait(ordinary, now + Duration::from_secs(1), now), ordinary);
    }

    #[test]
    fn periodic_refresh_is_deferred_after_forced_frame() {
        let now = Instant::now();
        let interval = Duration::from_millis(16);
        assert_eq!(coalesced_deadline(now + Duration::from_millis(1), now, interval), now + interval);
        let later = now + Duration::from_millis(20);
        assert_eq!(coalesced_deadline(later, now, interval), later);
    }
}
