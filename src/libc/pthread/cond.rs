/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Conditional variables.

use super::mutex::pthread_mutex_t;
use crate::dyld::FunctionExports;
use crate::libc::errno::{EINVAL, ETIMEDOUT};
use crate::libc::pthread::mutex::pthread_mutex_unlock;
use crate::mem::{ConstPtr, MutPtr, Ptr, SafeRead};
use crate::{export_c_func, Environment};
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use crate::environment::{ConditionDeadline, MutexId, ThreadBlock, ThreadId};
use crate::libc::time::timespec;

#[repr(C, packed)]
pub struct pthread_condattr_t {}
unsafe impl SafeRead for pthread_condattr_t {}

/// Arbitrarily-chosen magic number for `pthread_cond_t` (not Apple's).
const MAGIC_COND: u32 = u32::from_be_bytes(*b"COND");
/// Magic number used by `PTHREAD_COND_INITIALIZER`. This is part of the ABI!
const MAGIC_COND_STATIC: u32 = 0x3CB0B1BB;

/// Apple's implementation is a 4-byte magic number followed by an 24-byte
/// opaque region. We only have to match the size theirs has.
#[repr(C, packed)]
pub struct pthread_cond_t {
    /// Magic number (must be [MAGIC_COND])
    magic: u32,
    _unused: [u32; 6],
}
unsafe impl SafeRead for pthread_cond_t {}

#[derive(Default)]
pub struct State {
    pub condition_variables: HashMap<MutPtr<pthread_cond_t>, CondHostObject>,
}
impl State {
    fn get(env: &Environment) -> &Self {
        &env.libc_state.pthread.cond
    }
    fn get_mut(env: &mut Environment) -> &mut Self {
        &mut env.libc_state.pthread.cond
    }
}

pub struct CondHostObject {
    pub(crate) waiting: VecDeque<ThreadId>,
    pub(crate) waking: VecDeque<ThreadId>,
    pub(crate) curr_mutex: Option<MutexId>,
    pub(crate) timed_out: HashSet<ThreadId>,
}

impl CondHostObject {
    /// Move an expired waiter to the mutex-reacquisition queue. A waiter
    /// already signalled must keep its successful wakeup, even if the mutex
    /// is still held by another thread when its deadline passes.
    pub(crate) fn expire_waiter(&mut self, thread: ThreadId) {
        let Some(index) = self.waiting.iter().position(|&id| id == thread) else {
            return;
        };
        self.waiting.remove(index);
        self.timed_out.insert(thread);
        self.waking.push_back(thread);
    }
}

pub fn pthread_cond_init(
    env: &mut Environment,
    cond: MutPtr<pthread_cond_t>,
    attr: ConstPtr<pthread_condattr_t>,
) -> i32 {
    assert!(attr.is_null());
    let opaque = pthread_cond_t {
        magic: MAGIC_COND,
        _unused: [0; 6],
    };
    env.mem.write(cond, opaque);

    assert!(!State::get(env).condition_variables.contains_key(&cond));
    State::get_mut(env).condition_variables.insert(
        cond,
        CondHostObject {
            waiting: VecDeque::new(),
            waking: VecDeque::new(),
            curr_mutex: None,
            timed_out: Default::default(),
        },
    );
    0 // success
}

fn check_or_register_cond(env: &mut Environment, cond: MutPtr<pthread_cond_t>) -> Result<(), i32> {
    let magic: u32 = env.mem.read(cond.cast());
    // This is a statically-initialized cond, we need to register it, and
    // change the magic number in the process.
    if magic == MAGIC_COND_STATIC {
        log_dbg!(
            "Detected statically-initialized cond at {:?}, registering.",
            cond
        );
        pthread_cond_init(env, cond, Ptr::null());
        Ok(())
    } else if magic == MAGIC_COND {
        Ok(())
    } else {
        Err(EINVAL)
    }
}

fn timespec_duration(time: timespec) -> Result<Duration, i32> {
    let seconds = time.tv_sec;
    let nanos = time.tv_nsec;
    if seconds < 0 || !(0..1_000_000_000).contains(&nanos) {
        return Err(EINVAL);
    }
    Ok(Duration::new(seconds as u64, nanos as u32))
}

fn pthread_cond_timedwait(
    env: &mut Environment,
    cond: MutPtr<pthread_cond_t>,
    mutex: MutPtr<pthread_mutex_t>,
    abs_time: ConstPtr<timespec>,
) -> i32 {
    if abs_time.is_null() {
        return pthread_cond_wait(env, cond, mutex);
    }
    let deadline = match timespec_duration(env.mem.read(abs_time)) {
        Ok(time) => ConditionDeadline::Absolute(time),
        Err(error) => return error,
    };
    pthread_cond_wait_impl(env, cond, mutex, Some(deadline))
}

/// Darwin extension: the timespec is a relative interval, not a calendar
/// timestamp. Use a monotonic deadline so host clock changes do not affect it.
fn pthread_cond_timedwait_relative_np(
    env: &mut Environment,
    cond: MutPtr<pthread_cond_t>,
    mutex: MutPtr<pthread_mutex_t>,
    rel_time: ConstPtr<timespec>,
) -> i32 {
    if rel_time.is_null() {
        return pthread_cond_wait(env, cond, mutex);
    }
    let interval = match timespec_duration(env.mem.read(rel_time)) {
        Ok(time) => time,
        Err(error) => return error,
    };
    if crate::diagnostics::enabled() {
        crate::diagnostics::note("cond-relative", format_args!(
            "tid={} cond={cond:?} mutex={mutex:?} interval={interval:?}",
            env.current_thread
        ));
    }
    let Some(deadline) = Instant::now().checked_add(interval) else {
        return EINVAL;
    };
    pthread_cond_wait_impl(env, cond, mutex, Some(ConditionDeadline::Relative(deadline)))
}

pub fn pthread_cond_wait(
    env: &mut Environment,
    cond: MutPtr<pthread_cond_t>,
    mutex: MutPtr<pthread_mutex_t>,
) -> i32 {
    pthread_cond_wait_impl(env, cond, mutex, None)
}

fn pthread_cond_wait_impl(
    env: &mut Environment,
    cond: MutPtr<pthread_cond_t>,
    mutex: MutPtr<pthread_mutex_t>,
    deadline: Option<ConditionDeadline>,
) -> i32 {
    if let Err(error) = check_or_register_cond(env, cond) {
        return error;
    }
    let started = crate::diagnostics::time_start();
    crate::diagnostics::note("cond-wait", format_args!(
        "tid={} cond={cond:?} mutex={mutex:?} deadline={deadline:?}",
        env.current_thread
    ));
    let res = pthread_mutex_unlock(env, mutex);
    assert_eq!(res, 0);
    log_dbg!(
        "Thread {} is blocking on condition variable {:?} with deadline {:?}",
        env.current_thread,
        cond,
        deadline
    );

    let current_thread = env.current_thread;
    let mutex = env.mem.read(mutex).mutex_id;
    let host_object = State::get_mut(env)
        .condition_variables
        .get_mut(&cond)
        .unwrap();
    // The mutex used must be the same as the currently waiting mutex, or there
    // must be no other waiters.
    assert!(
        host_object.curr_mutex == Some(mutex)
            || host_object.waking.is_empty() && host_object.waiting.is_empty()
    );
    host_object.curr_mutex = Some(mutex);
    host_object.waiting.push_back(current_thread);

    // Guest threads are cooperatively scheduled: no other guest thread can
    // signal between unlocking, enqueueing and yielding here.
    env.yield_thread(ThreadBlock::Condition(cond, deadline));

    // The scheduler has reacquired the guest mutex before returning here.
    let host_object = State::get_mut(env)
        .condition_variables
        .get_mut(&cond)
        .unwrap();
    let result = if host_object.timed_out.remove(&current_thread) {
        ETIMEDOUT
    } else {
        0
    };
    if let Some(started) = started {
        crate::diagnostics::count(if result == ETIMEDOUT { "cond_timeout" } else { "cond_wake" });
        crate::diagnostics::note("cond-return", format_args!(
            "tid={current_thread} cond={cond:?} result={result} elapsed_ms={:.3}",
            started.elapsed().as_secs_f64() * 1000.0
        ));
    }
    result
}

pub fn pthread_cond_signal(env: &mut Environment, cond: MutPtr<pthread_cond_t>) -> i32 {
    match check_or_register_cond(env, cond) {
        Ok(_) => {}
        Err(e) => {
            return e;
        }
    };
    let current_thread = env.current_thread;
    let host_object = State::get_mut(env)
        .condition_variables
        .get_mut(&cond)
        .unwrap();
    crate::diagnostics::note("cond-signal", format_args!(
        "tid={current_thread} cond={cond:?} waiting={}", host_object.waiting.len()
    ));
    if let Some(tid) = host_object.waiting.pop_front() {
        host_object.waking.push_back(tid);
        log_dbg!(
            "Thread {} unblocks one thread ({}) waiting on condition variable {:?}",
            env.current_thread,
            tid,
            cond
        );
    } else {
        log_dbg!(
            "Thread {} signals condition variable {:?}, no waiters",
            env.current_thread,
            cond
        );
    }
    0 // success
}

pub fn pthread_cond_broadcast(env: &mut Environment, cond: MutPtr<pthread_cond_t>) -> i32 {
    match check_or_register_cond(env, cond) {
        Ok(_) => {}
        Err(e) => {
            return e;
        }
    };
    log_dbg!(
        "Thread {} unblocks all threads waiting on condition variable {:?}",
        env.current_thread,
        cond
    );
    let host_object = State::get_mut(env)
        .condition_variables
        .get_mut(&cond)
        .unwrap();
    host_object.waking.extend(host_object.waiting.drain(..));
    0 // success
}

pub fn pthread_cond_destroy(env: &mut Environment, cond: MutPtr<pthread_cond_t>) -> i32 {
    match check_or_register_cond(env, cond) {
        Ok(_) => {}
        Err(e) => {
            return e;
        }
    };
    let old_object = State::get_mut(env)
        .condition_variables
        .remove(&cond)
        .unwrap();
    assert!(old_object.waiting.is_empty() && old_object.waking.is_empty());
    0 // success
}

pub const FUNCTIONS: FunctionExports = &[
    export_c_func!(pthread_cond_init(_, _)),
    export_c_func!(pthread_cond_wait(_, _)),
    export_c_func!(pthread_cond_timedwait(_, _, _)),
    export_c_func!(pthread_cond_timedwait_relative_np(_, _, _)),
    export_c_func!(pthread_cond_signal(_)),
    export_c_func!(pthread_cond_broadcast(_)),
    export_c_func!(pthread_cond_destroy(_)),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_timespec() {
        assert_eq!(
            timespec_duration(timespec { tv_sec: 1, tv_nsec: 500_000_000 }),
            Ok(Duration::from_millis(1500))
        );
        assert_eq!(
            timespec_duration(timespec { tv_sec: 0, tv_nsec: 0 }),
            Ok(Duration::ZERO)
        );
        assert_eq!(
            timespec_duration(timespec { tv_sec: -1, tv_nsec: 0 }),
            Err(EINVAL)
        );
        assert_eq!(
            timespec_duration(timespec { tv_sec: 0, tv_nsec: 1_000_000_000 }),
            Err(EINVAL)
        );
        assert_eq!(
            timespec_duration(timespec { tv_sec: 0, tv_nsec: -1 }),
            Err(EINVAL)
        );
    }

    #[test]
    fn timeout_waits_for_mutex_without_overwriting_signalled_waiters() {
        let mut cond = CondHostObject {
            waiting: VecDeque::from([1, 2]),
            waking: VecDeque::from([3]),
            curr_mutex: Some(0),
            timed_out: HashSet::new(),
        };
        cond.expire_waiter(2);
        cond.expire_waiter(3);
        cond.expire_waiter(2);
        assert_eq!(cond.waiting, VecDeque::from([1]));
        assert_eq!(cond.waking, VecDeque::from([3, 2]));
        assert_eq!(cond.timed_out, HashSet::from([2]));
    }
}
