/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `cxxabi.h`
//!
//! Resources:
//! - [Itanium C++ ABI specification](https://itanium-cxx-abi.github.io/cxx-abi/abi.html#dso-dtor-runtime-api)

use crate::abi::GuestFunction;
use crate::dyld::{export_c_func, FunctionExports};
use crate::mem::MutVoidPtr;
use crate::Environment;

mod sjlj;

#[derive(Default)]
pub struct State {
    sjlj: sjlj::Registrations,
}

/// Register a guest ARM function's exception context. This implements the
/// normal entry/exit path, not SJLJ exception throwing or stack unwinding.
fn _Unwind_SjLj_Register(env: &mut Environment, context: MutVoidPtr) {
    let thread = env.current_thread;
    let mem = &mut env.mem;
    env.libc_state.cxxabi.sjlj.register(thread, context.to_bits(), |previous| {
        mem.write(context.cast::<u32>(), previous);
    }).unwrap_or_else(|error| panic!("SJLJ register {context:?} on thread {thread}: {error}"));
}

fn _Unwind_SjLj_Unregister(env: &mut Environment, context: MutVoidPtr) {
    let thread = env.current_thread;
    let mem = &env.mem;
    env.libc_state.cxxabi.sjlj.unregister(thread, context.to_bits(), || {
        mem.read(context.cast::<u32>())
    }).unwrap_or_else(|error| panic!("SJLJ unregister {context:?} on thread {thread}: {error}"));
}

fn __cxa_atexit(
    _env: &mut Environment,
    func: GuestFunction, // void (*func)(void *)
    p: MutVoidPtr,
    d: MutVoidPtr,
) -> i32 {
    // TODO: when this is implemented, make sure it's properly compatible with
    // C atexit.
    log!(
        "TODO: __cxa_atexit({:?}, {:?}, {:?}) (unimplemented)",
        func,
        p,
        d
    );
    0 // success
}

fn __cxa_finalize(_env: &mut Environment, d: MutVoidPtr) {
    log!("TODO: __cxa_finalize({:?}) (unimplemented)", d);
}

pub const FUNCTIONS: FunctionExports = &[
    export_c_func!(_Unwind_SjLj_Register(_)),
    export_c_func!(_Unwind_SjLj_Unregister(_)),
    export_c_func!(__cxa_atexit(_, _, _)),
    export_c_func!(__cxa_finalize(_)),
];
