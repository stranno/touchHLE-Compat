/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Native movie overlay. The guest supplies a local file; neither backend
//! fetches URLs or requires a separately distributed decoder.

use std::io::{self, Read, Seek, SeekFrom, Write};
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

    /// Adjust the copied ISO BMFF/QuickTime video track's presentation matrix.
    /// No sample data, timing, audio or original guest file is changed.
    pub(crate) fn apply_rotation(&self, rotation: u16) -> io::Result<bool> {
        let mut file = std::fs::OpenOptions::new().read(true).write(true).open(&self.0)?;
        let len = file.metadata()?.len();
        let Some((offset, matrix)) = rotation_patch(&mut file, len, rotation)? else {
            return Ok(false);
        };
        file.seek(SeekFrom::Start(offset))?;
        file.write_all(&matrix)?;
        Ok(true)
    }
}

// ISO BMFF atoms use a big-endian size (including the header). Do not read
// the possibly large mdat into memory. Each walk is bounded by its parent.
#[derive(Clone, Copy)]
struct Atom {
    kind: [u8; 4],
    payload: u64,
    end: u64,
}

fn invalid_movie() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid movie atom or track header")
}

fn atom_at(file: &mut (impl Read + Seek), start: u64, end: u64) -> io::Result<Atom> {
    if end.checked_sub(start).filter(|&n| n >= 8).is_none() {
        return Err(invalid_movie());
    }
    file.seek(SeekFrom::Start(start))?;
    let mut header = [0; 8];
    file.read_exact(&mut header)?;
    let size = u32::from_be_bytes(header[..4].try_into().unwrap());
    let (size, header_size) = match size {
        0 => (end - start, 8),
        1 => {
            if end - start < 16 {
                return Err(invalid_movie());
            }
            let mut large = [0; 8];
            file.read_exact(&mut large)?;
            (u64::from_be_bytes(large), 16)
        }
        n => (u64::from(n), 8),
    };
    if size < header_size || size > end - start {
        return Err(invalid_movie());
    }
    Ok(Atom {
        kind: header[4..].try_into().unwrap(),
        payload: start + header_size,
        end: start + size,
    })
}

fn find_atom(
    file: &mut (impl Read + Seek), mut start: u64, end: u64, kind: &[u8; 4],
) -> io::Result<Option<Atom>> {
    while start < end {
        let atom = atom_at(file, start, end)?;
        if atom.kind == *kind {
            return Ok(Some(atom));
        }
        start = atom.end;
    }
    Ok(None)
}

fn rotation_patch(
    file: &mut (impl Read + Seek), len: u64, rotation: u16,
) -> io::Result<Option<(u64, [u8; 36])>> {
    if rotation == 0 {
        return Ok(None);
    }
    let Some(moov) = find_atom(file, 0, len, b"moov")? else {
        return Ok(None);
    };
    let mut start = moov.payload;
    while let Some(trak) = find_atom(file, start, moov.end, b"trak")? {
        start = trak.end;
        let Some(mdia) = find_atom(file, trak.payload, trak.end, b"mdia")? else {
            continue;
        };
        let Some(hdlr) = find_atom(file, mdia.payload, mdia.end, b"hdlr")? else {
            continue;
        };
        if hdlr.end - hdlr.payload < 12 {
            return Err(invalid_movie());
        }
        file.seek(SeekFrom::Start(hdlr.payload + 8))?;
        let mut handler = [0; 4];
        file.read_exact(&mut handler)?;
        if &handler != b"vide" {
            continue;
        }
        let Some(tkhd) = find_atom(file, trak.payload, trak.end, b"tkhd")? else {
            continue;
        };
        if tkhd.payload == tkhd.end {
            return Err(invalid_movie());
        }
        file.seek(SeekFrom::Start(tkhd.payload))?;
        let mut version = [0];
        file.read_exact(&mut version)?;
        let offset = tkhd.payload + match version[0] {
            0 => 40,
            1 => 52,
            _ => return Err(invalid_movie()),
        };
        // Matrix (9 words), followed by 16.16 display width and height.
        if tkhd.end.checked_sub(offset).filter(|&n| n >= 44).is_none() {
            return Err(invalid_movie());
        }
        file.seek(SeekFrom::Start(offset))?;
        let mut data = [0; 44];
        file.read_exact(&mut data)?;
        const ONE: i32 = 1 << 16;
        const W: i32 = 1 << 30;
        let identity = [ONE, 0, 0, 0, ONE, 0, 0, 0, W];
        let current: [i32; 9] = std::array::from_fn(|i| {
            i32::from_be_bytes(data[i * 4..i * 4 + 4].try_into().unwrap())
        });
        if current != identity {
            // Do not compose a second transform onto an already oriented file.
            return Ok(None);
        }
        let width = i32::from_be_bytes(data[36..40].try_into().unwrap());
        let height = i32::from_be_bytes(data[40..44].try_into().unwrap());
        if width <= 0 || height <= 0 {
            return Err(invalid_movie());
        }
        // Matrix stored as a,b,u,c,d,v,x,y,w. Translate the rotated picture
        // into positive display coordinates; dimensions remain coded dimensions.
        let values = match rotation {
            90 => [0, ONE, 0, -ONE, 0, 0, height, 0, W],
            180 => [-ONE, 0, 0, 0, -ONE, 0, width, height, W],
            270 => [0, -ONE, 0, ONE, 0, 0, 0, width, W],
            _ => return Err(invalid_movie()),
        };
        let mut matrix = [0; 36];
        for (i, value) in values.iter().enumerate() {
            matrix[i * 4..i * 4 + 4].copy_from_slice(&value.to_be_bytes());
        }
        return Ok(Some((offset, matrix)));
    }
    Ok(None)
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

    fn atom(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut bytes = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
        bytes.extend_from_slice(kind);
        bytes.extend_from_slice(payload);
        bytes
    }

    fn test_track(version: u8, handler: &[u8; 4], identity: bool) -> Vec<u8> {
        let mut tkhd = vec![0; if version == 0 { 40 } else { 52 }];
        tkhd[0] = version;
        const ONE: i32 = 1 << 16;
        let matrix = [
            if identity { ONE } else { -ONE }, 0, 0,
            0, ONE, 0, 0, 0, 1 << 30,
            480 * ONE, 320 * ONE,
        ];
        for value in matrix {
            tkhd.extend_from_slice(&value.to_be_bytes());
        }
        let mut hdlr = vec![0; 8];
        hdlr.extend_from_slice(handler);
        let mut track = atom(b"tkhd", &tkhd);
        track.extend_from_slice(&atom(b"mdia", &atom(b"hdlr", &hdlr)));
        atom(b"trak", &track)
    }

    #[test]
    fn rotation_updates_only_video_matrix_and_preserves_existing_rotation() {
        for version in [0, 1] {
            let mut tracks = test_track(version, b"soun", true);
            tracks.extend_from_slice(&test_track(version, b"vide", true));
            let original = atom(b"moov", &tracks);
            let mut movie = io::Cursor::new(original.clone());
            assert!(rotation_patch(&mut movie, original.len() as u64, 0).unwrap().is_none());
            let (offset, matrix) =
                rotation_patch(&mut movie, original.len() as u64, 90).unwrap().unwrap();
            let offset = offset as usize;
            assert_eq!(offset, 8 + test_track(version, b"soun", true).len() + 16
                + if version == 0 { 40 } else { 52 });
            let expected: [i32; 9] = [0, 65536, 0, -65536, 0, 0, 320 << 16, 0, 1 << 30];
            for (i, value) in expected.iter().enumerate() {
                assert_eq!(&matrix[i * 4..i * 4 + 4], &value.to_be_bytes());
            }
            movie.get_mut()[offset..offset + 36].copy_from_slice(&matrix);
            assert!(rotation_patch(&mut movie, original.len() as u64, 90).unwrap().is_none());
            assert_eq!(&movie.get_ref()[..offset], &original[..offset]);
            assert_eq!(&movie.get_ref()[offset + 36..], &original[offset + 36..]);
        }
    }

    #[test]
    fn rotation_rejects_truncated_atom() {
        let mut movie = io::Cursor::new(b"\0\0\0\x20moov".to_vec());
        assert!(rotation_patch(&mut movie, 8, 90).is_err());
    }

    #[test]
    fn temporary_movie_is_removed_after_drop() {
        let temp = TempMovie::copy_from(&std::env::temp_dir(), "mp4", &b"test"[..]).unwrap();
        let path = temp.0.clone();
        assert_eq!(std::fs::read(&path).unwrap(), b"test");
        drop(temp);
        assert!(!path.exists());
    }
}
