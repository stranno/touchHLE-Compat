/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Optional EGL synchronization for the Android shared-renderbuffer path.
//! No EGL dependency is introduced on desktop. A missing extension, missing
//! entry point or failed fence creation uses the caller's glFinish fallback.

#[cfg(target_os = "android")]
mod implementation {
    use crate::gles::GLES;
    use std::ffi::{c_char, c_void, CStr};

    type Display = *mut c_void;
    type Sync = *mut c_void;
    type EglProc = unsafe extern "C" fn();
    type CreateSync = unsafe extern "C" fn(Display, u32, *const i32) -> Sync;
    type DestroySync = unsafe extern "C" fn(Display, Sync) -> u32;
    type ClientWaitSync = unsafe extern "C" fn(Display, Sync, i32, u64) -> i32;
    type WaitSync = unsafe extern "C" fn(Display, Sync, i32) -> i32;
    const EGL_EXTENSIONS: i32 = 0x3055;
    const EGL_SYNC_FENCE_KHR: u32 = 0x30F9;
    const EGL_NONE: i32 = 0x3038;
    const EGL_CONDITION_SATISFIED_KHR: i32 = 0x30F6;
    const EGL_TRUE: i32 = 1;
    const WAIT_TIMEOUT_NS: u64 = 1_000_000_000;

    #[link(name = "EGL")]
    extern "C" {
        fn eglGetCurrentDisplay() -> Display;
        fn eglQueryString(display: Display, name: i32) -> *const c_char;
        fn eglGetProcAddress(name: *const c_char) -> Option<EglProc>;
    }

    #[derive(Clone, Copy)]
    pub(crate) struct SyncFunctions {
        display: Display,
        create: CreateSync,
        destroy: DestroySync,
        client_wait: ClientWaitSync,
        server_wait: Option<WaitSync>,
    }

    impl SyncFunctions {
        /// Call with the native GLES context current. The extension strings
        /// and proc addresses are display/driver properties, not per-frame.
        pub(crate) fn discover() -> Option<Self> {
            unsafe {
                let display = eglGetCurrentDisplay();
                if display.is_null() {
                    return None;
                }
                let extensions = eglQueryString(display, EGL_EXTENSIONS);
                if extensions.is_null() {
                    return None;
                }
                let extensions = CStr::from_ptr(extensions).to_bytes();
                let has = |name: &[u8]| extensions.split(|&b| b == b' ').any(|e| e == name);
                if !has(b"EGL_KHR_fence_sync") {
                    return None;
                }

                let create = std::mem::transmute::<EglProc, CreateSync>(
                    eglGetProcAddress(c"eglCreateSyncKHR".as_ptr())?,
                );
                let destroy = std::mem::transmute::<EglProc, DestroySync>(
                    eglGetProcAddress(c"eglDestroySyncKHR".as_ptr())?,
                );
                let client_wait = std::mem::transmute::<EglProc, ClientWaitSync>(
                    eglGetProcAddress(c"eglClientWaitSyncKHR".as_ptr())?,
                );
                let server_wait = if has(b"EGL_KHR_wait_sync") {
                    eglGetProcAddress(c"eglWaitSyncKHR".as_ptr())
                        .map(|p| std::mem::transmute::<EglProc, WaitSync>(p))
                } else {
                    None
                };
                Some(Self { display, create, destroy, client_wait, server_wait })
            }
        }

        /// Insert a fence in the current context and flush that context, so
        /// a different context can wait for it without forcing a CPU stall.
        pub(crate) fn insert(self, gles: &mut dyn GLES) -> Option<Fence> {
            unsafe {
                if eglGetCurrentDisplay() != self.display {
                    return None;
                }
                let sync = (self.create)(self.display, EGL_SYNC_FENCE_KHR, [EGL_NONE].as_ptr());
                if sync.is_null() {
                    return None;
                }
                gles.Flush();
                Some(Fence { functions: self, sync })
            }
        }
    }

    /// An EGL fence for a single display. Dropped while that display is alive;
    /// EGL defers deletion when a queued server wait still needs the fence.
    pub(crate) struct Fence {
        functions: SyncFunctions,
        sync: Sync,
    }

    impl Fence {
        /// Queue a GPU-side wait if available, otherwise wait on the CPU.
        /// The latter is also a fallback if the server wait itself fails.
        pub(crate) fn wait_server_or_client(self) -> bool {
            if let Some(wait) = self.functions.server_wait {
                if unsafe {
                    eglGetCurrentDisplay() == self.functions.display
                        && wait(self.functions.display, self.sync, 0) == EGL_TRUE
                } {
                    return true;
                }
            }
            self.wait_client()
        }

        /// The producer already flushed. Client waiting does not require the
        /// producer's (or the consumer's) context to be current.
        pub(crate) fn wait_client(self) -> bool {
            unsafe {
                (self.functions.client_wait)(
                    self.functions.display,
                    self.sync,
                    0,
                    WAIT_TIMEOUT_NS,
                ) == EGL_CONDITION_SATISFIED_KHR
            }
        }
    }

    impl Drop for Fence {
        fn drop(&mut self) {
            unsafe {
                (self.functions.destroy)(self.functions.display, self.sync);
            }
        }
    }
}

#[cfg(not(target_os = "android"))]
mod implementation {
    use crate::gles::GLES;

    #[derive(Clone, Copy)]
    pub(crate) struct SyncFunctions;
    pub(crate) struct Fence;

    impl SyncFunctions {
        pub(crate) fn discover() -> Option<Self> {
            None
        }
        pub(crate) fn insert(self, _gles: &mut dyn GLES) -> Option<Fence> {
            None
        }
    }

    impl Fence {
        pub(crate) fn wait_server_or_client(self) -> bool {
            false
        }
        pub(crate) fn wait_client(self) -> bool {
            false
        }
    }
}

pub(crate) use implementation::{Fence, SyncFunctions};
