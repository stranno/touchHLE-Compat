/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Native movie overlay. The guest supplies a local file; neither backend
//! fetches URLs or requires a separately distributed decoder.

use std::io::{self, Read};
use std::path::{Path, PathBuf};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum Status {
    Loading,
    Playing,
    Paused,
    Ended,
    Skipped,
    Error,
}

pub(crate) struct TempMovie(PathBuf);

impl TempMovie {
    /// Stream from the guest filesystem (including compressed IPA entries).
    /// Use a unique file and never overwrite an existing host file.
    pub(crate) fn copy_from(
        base: &Path,
        extension: &str,
        reader: impl Read,
    ) -> io::Result<Self> {
        let path = std::path::absolute(base.join(format!(
            "touchHLE-movie-{}.{}",
            uuid::Uuid::new_v4(),
            extension
        )))?;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        let temp = Self(path);
        // Avoid exhausting storage if a malformed/oversized guest file is used.
        const LIMIT: u64 = 512 * 1024 * 1024;
        let size = io::copy(&mut reader.take(LIMIT + 1), &mut file);
        // Close before returning an error (Windows cannot unlink open files).
        drop(file);
        let size = size?;
        if size == 0 || size > LIMIT {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "empty movie or movie exceeds 512 MiB"));
        }
        Ok(temp)
    }
}

impl Drop for TempMovie {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.0) {
            log!("Unable to remove temporary movie {:?}: {e}", self.0);
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "android"))]
mod backend {
    use super::*;
    use std::ffi::c_void;
    use std::ptr::NonNull;

    extern "C" {
        fn touchhle_movie_start(
            window: *mut sdl2_sys::SDL_Window,
            path: *const u16,
            path_len: usize,
        ) -> *mut c_void;
        fn touchhle_movie_poll(handle: *mut c_void) -> i32;
        fn touchhle_movie_pause(handle: *mut c_void, paused: i32);
        fn touchhle_movie_stop(handle: *mut c_void);
    }

    pub(crate) struct Movie {
        handle: NonNull<c_void>,
        // Keep the copied resource alive until the host player has closed it.
        _file: TempMovie,
    }

    impl Movie {
        pub(crate) fn start(window: &sdl2::video::Window, file: TempMovie) -> Result<Self, String> {
            #[cfg(target_os = "windows")]
            use std::os::windows::ffi::OsStrExt;
            #[cfg(target_os = "windows")]
            let mut path: Vec<u16> = file.0.as_os_str().encode_wide().collect();
            #[cfg(target_os = "android")]
            let mut path: Vec<u16> = file.0.to_string_lossy().encode_utf16().collect();

            path.push(0);
            let handle = unsafe {
                touchhle_movie_start(window.raw(), path.as_ptr(), path.len() - 1)
            };
            let handle = NonNull::new(handle).ok_or("native movie player could not start")?;
            Ok(Self { handle, _file: file })
        }

        pub(crate) fn poll(&self) -> Status {
            match unsafe { touchhle_movie_poll(self.handle.as_ptr()) } {
                0 => Status::Loading,
                1 => Status::Playing,
                2 => Status::Paused,
                3 => Status::Ended,
                4 => Status::Skipped,
                _ => Status::Error,
            }
        }

        pub(crate) fn pause(&self, paused: bool) {
            unsafe { touchhle_movie_pause(self.handle.as_ptr(), i32::from(paused)) }
        }
    }

    impl Drop for Movie {
        fn drop(&mut self) {
            unsafe { touchhle_movie_stop(self.handle.as_ptr()) };
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "android")))]
mod backend {
    use super::*;
    pub(crate) struct Movie;
    impl Movie {
        pub(crate) fn start(_: &sdl2::video::Window, _: TempMovie) -> Result<Self, String> {
            Err("native movies are not supported on this platform".into())
        }
        pub(crate) fn poll(&self) -> Status {
            Status::Error
        }
        pub(crate) fn pause(&self, _: bool) {}
    }
}

pub(crate) use backend::Movie;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temporary_movie_is_removed_after_drop() {
        let temp = TempMovie::copy_from(&std::env::temp_dir(), "mp4", &b"test"[..]).unwrap();
        let path = temp.0.clone();
        assert_eq!(std::fs::read(&path).unwrap(), b"test");
        drop(temp);
        assert!(!path.exists());
    }
}
