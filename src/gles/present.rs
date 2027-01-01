/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Utilities for presenting frames to the window using an abstract OpenGL ES
//! implementation.

use super::gles11_raw as gles11; // constants and types only
use super::GLES;
use crate::matrix::Matrix;
use std::time::{Duration, Instant};

pub struct FpsCounter {
    time: std::time::Instant,
    frames: u32,
}
impl FpsCounter {
    pub fn start() -> Self {
        FpsCounter {
            time: Instant::now(),
            frames: 0,
        }
    }

    pub fn count_frame(&mut self, label: std::fmt::Arguments<'_>) {
        self.frames += 1;
        let now = Instant::now();
        let duration = now - self.time;
        if duration >= Duration::from_secs(1) {
            self.time = now;
            echo!(
                "touchHLE: {} FPS: {:.2}",
                label,
                std::mem::take(&mut self.frames) as f32 / duration.as_secs_f32()
            );
        }
    }
}

/// Present the the latest frame (e.g. the app's splash screen or rendering
/// output), provided as a texture bound to `GL_TEXTURE_2D`, by drawing it on
/// the window. It may be rotated, scaled and/or letterboxed as necessary. The
/// virtual cursor is also drawn if it should be currently visible.
///
/// The provided context must be current.
pub unsafe fn present_frame(
    gles: &mut dyn GLES,
    viewport: (u32, u32, u32, u32),
    rotation_matrix: Matrix<2>,
    virtual_cursor_visible_at: Option<(f32, f32, bool)>,
) {
    // While this is a generic utility, it is closely tied to
    // crate::frameworks::opengles::eagl::present_renderbuffer, which handles
    // backing up and restoring OpenGL ES state that this function might touch,
    // so these need to be updated in tandem.

    use gles11::types::*;

    // Draw the quad
    gles.Viewport(
        viewport.0 as _,
        viewport.1 as _,
        viewport.2 as _,
        viewport.3 as _,
    );
    gles.ClearColor(0.0, 0.0, 0.0, 1.0);
    gles.Clear(gles11::COLOR_BUFFER_BIT | gles11::DEPTH_BUFFER_BIT | gles11::STENCIL_BUFFER_BIT);
    gles.BindBuffer(gles11::ARRAY_BUFFER, 0);
    let vertices: [f32; 12] = [
        -1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0,
    ];
    gles.EnableClientState(gles11::VERTEX_ARRAY);
    gles.VertexPointer(2, gles11::FLOAT, 0, vertices.as_ptr() as *const GLvoid);
    let tex_coords: [f32; 12] = [0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    gles.EnableClientState(gles11::TEXTURE_COORD_ARRAY);
    gles.TexCoordPointer(2, gles11::FLOAT, 0, tex_coords.as_ptr() as *const GLvoid);
    let matrix = Matrix::<4>::from(&rotation_matrix);
    gles.MatrixMode(gles11::TEXTURE);
    gles.LoadMatrixf(matrix.columns().as_ptr() as *const _);
    gles.Enable(gles11::TEXTURE_2D);
    gles.DrawArrays(gles11::TRIANGLES, 0, 6);
    // clean this up so we don't need to worry about it in e.g. Core Animation
    gles.LoadIdentity();

    // Display virtual cursor
    if let Some((x, y, pressed)) = virtual_cursor_visible_at {
        let (vx, vy, vw, vh) = viewport;
        let x = x - vx as f32;
        let y = y - vy as f32;

        gles.DisableClientState(gles11::TEXTURE_COORD_ARRAY);
        gles.Disable(gles11::TEXTURE_2D);

        gles.Enable(gles11::BLEND);
        gles.BlendFunc(gles11::ONE, gles11::ONE_MINUS_SRC_ALPHA);
        gles.Color4f(0.0, 0.0, 0.0, if pressed { 2.0 / 3.0 } else { 1.0 / 3.0 });

        let radius = 10.0;

        let mut vertices = vertices;
        for i in (0..vertices.len()).step_by(2) {
            vertices[i] = (vertices[i] * radius + x) / (vw as f32 / 2.0) - 1.0;
            vertices[i + 1] = 1.0 - (vertices[i + 1] * radius + y) / (vh as f32 / 2.0);
        }
        gles.VertexPointer(2, gles11::FLOAT, 0, vertices.as_ptr() as *const GLvoid);
        gles.DrawArrays(gles11::TRIANGLES, 0, 6);
    }
}

/// Optional diagnostic shared by the direct, isolated and composed paths.
/// Compare the host viewport after drawing, before swapping buffers.
#[derive(Default)]
pub(crate) struct OutputCounter {
    size: (u32, u32),
    previous: Vec<u8>,
    current: Vec<u8>,
    start: Option<Instant>,
    changes: u32,
}

impl OutputCounter {
    /// The caller must have the window framebuffer bound for reading.
    pub(crate) unsafe fn sample(&mut self, gl: &mut dyn GLES, (x, y, w, h): (u32, u32, u32, u32)) {
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 4096 * 2160 {
            log_once!("Output FPS sampling requires a nonempty viewport up to 4096x2160 pixels");
            *self = Self::default();
            return;
        }
        self.current.resize(w as usize * h as usize * 4, 0);
        // Direct presentation borrows the guest context. Restore its row alignment.
        let mut alignment = 4;
        gl.GetIntegerv(gles11::PACK_ALIGNMENT, &mut alignment);
        gl.PixelStorei(gles11::PACK_ALIGNMENT, 4);
        gl.ReadPixels(
            x as _,
            y as _,
            w as _,
            h as _,
            gles11::RGBA,
            gles11::UNSIGNED_BYTE,
            self.current.as_mut_ptr().cast(),
        );
        gl.PixelStorei(gles11::PACK_ALIGNMENT, alignment);
        self.record((w, h), Instant::now());
    }

    fn record(&mut self, size: (u32, u32), now: Instant) {
        if self.size != size {
            self.size = size;
            self.changes = 0;
            self.start = Some(now);
        } else if self
            .current
            .chunks_exact(4)
            .zip(self.previous.chunks_exact(4))
            .any(|(a, b)| a[..3] != b[..3])
        {
            self.changes += 1;
        }
        std::mem::swap(&mut self.current, &mut self.previous);
        let seconds = now
            .duration_since(*self.start.get_or_insert(now))
            .as_secs_f32();
        if seconds >= 1.0 {
            echo!(
                "touchHLE: Output RGB changes/s: {:.2}",
                self.changes as f32 / seconds
            );
            self.changes = 0;
            self.start = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_consecutive_visible_changes_count() {
        let mut counter = OutputCounter::default();
        let now = Instant::now();
        for (r, alpha, changes) in [
            (0, 255, 0),
            (0, 0, 0),
            (1, 255, 1),
            (1, 255, 1),
            (0, 255, 2),
        ] {
            counter.current = vec![r, 0, 0, alpha];
            counter.record((1, 1), now);
            assert_eq!(counter.changes, changes);
        }
        counter.current = vec![1; 8];
        counter.record((2, 1), now);
        assert_eq!(counter.changes, 0);
    }
}
