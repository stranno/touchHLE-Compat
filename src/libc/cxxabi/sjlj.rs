/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Registration bookkeeping for the 32-bit SJLJ exception ABI.
//! It deliberately does not implement exception propagation, personalities,
//! landing pads, or non-local control transfers.

use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Registrations {
    // Guest ARM pointers, indexed by guest thread (not host thread).
    // Keep a shadow stack to validate the guest's linked list.
    stacks: HashMap<usize, Vec<u32>>,
}

impl Registrations {
    pub(crate) fn register(
        &mut self,
        thread: usize,
        context: u32,
        write_previous: impl FnOnce(u32),
    ) -> Result<(), &'static str> {
        if context == 0 || context & 3 != 0 {
            return Err("null or misaligned SJLJ context");
        }
        let previous = match self.stacks.get(&thread) {
            Some(stack) => {
                if stack.contains(&context) {
                    return Err("SJLJ context already registered on this thread");
                }
                stack.last().copied().unwrap_or(0)
            }
            None => 0,
        };

        // The ABI's first word is the link to the previous context.
        // Write it through the caller's checked guest memory interface
        // before publishing the new top. No guest code runs in between.
        write_previous(previous);
        self.stacks.entry(thread).or_default().push(context);
        Ok(())
    }

    pub(crate) fn unregister(
        &mut self,
        thread: usize,
        context: u32,
        read_previous: impl FnOnce() -> u32,
    ) -> Result<(), &'static str> {
        let stack = self.stacks.get_mut(&thread).ok_or("no SJLJ contexts on this thread")?;
        if stack.last() != Some(&context) {
            return Err("SJLJ unregister did not match the current context");
        }
        let expected = if stack.len() >= 2 { stack[stack.len() - 2] } else { 0 };
        if read_previous() != expected {
            return Err("SJLJ previous context link was modified");
        }
        stack.pop();
        if stack.is_empty() {
            self.stacks.remove(&thread);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Registrations;
    use std::collections::HashMap;

    #[test]
    fn nested_contexts_and_thread_isolation() {
        let mut state = Registrations::default();
        let mut mem = HashMap::new();
        for (thread, context) in [(0, 0x1000), (1, 0x2000), (0, 0x1100), (1, 0x2100)] {
            state.register(thread, context, |prev| { mem.insert(context, prev); }).unwrap();
        }
        assert_eq!(mem[&0x1000], 0);
        assert_eq!(mem[&0x1100], 0x1000);
        assert_eq!(mem[&0x2000], 0);
        assert_eq!(mem[&0x2100], 0x2000);
        for (thread, context) in [(0, 0x1100), (1, 0x2100), (1, 0x2000), (0, 0x1000)] {
            state.unregister(thread, context, || mem[&context]).unwrap();
        }
        assert!(state.stacks.is_empty());
        state.register(0, 0x1000, |prev| assert_eq!(prev, 0)).unwrap();
    }

    #[test]
    fn rejects_invalid_and_out_of_order_without_accessing_guest_memory() {
        let mut state = Registrations::default();
        for bad in [0, 0x1001] {
            assert!(state.register(0, bad, |_| panic!("unexpected write")).is_err());
        }
        assert!(state.unregister(0, 0x1000, || panic!("unexpected read")).is_err());
        state.register(0, 0x1000, |prev| assert_eq!(prev, 0)).unwrap();
        state.register(0, 0x1100, |prev| assert_eq!(prev, 0x1000)).unwrap();
        assert!(state.register(0, 0x1000, |_| panic!("unexpected write")).is_err());
        assert!(state.unregister(0, 0x1000, || panic!("unexpected read")).is_err());
        assert!(state.unregister(1, 0x1100, || panic!("unexpected read")).is_err());
        assert!(state.unregister(0, 0x1100, || 0xdeadbeef).is_err());
        // A failed operation must not pop a registration.
        state.unregister(0, 0x1100, || 0x1000).unwrap();
        state.unregister(0, 0x1000, || 0).unwrap();
        assert!(state.stacks.is_empty());
    }
}
