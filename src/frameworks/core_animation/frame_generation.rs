/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Experimental midpoint presentation on existing compositor refreshes.
//! The guest keeps its own clock. Never wait here for a future frame.

use crate::gles::{gles11_raw as gl, GLES};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Generator {
    size: (u32, u32),
    capture: Vec<u8>,
    previous: Vec<u8>,
    middle: Vec<u8>,
    old_luma: Vec<u8>,
    new_luma: Vec<u8>,
    last_change: Option<Instant>,
    until: Option<Instant>,
    history: History,
    stats: Stats,
}

#[derive(Default)]
struct Stats {
    start: Option<Instant>,
    changes: u32,
    generated: u32,
    cost: Duration,
    samples: u32,
}

impl Generator {
    /// The caller binds the compositor's RGBA framebuffer in the internal context.
    pub(super) unsafe fn process(
        &mut self,
        gl: &mut dyn GLES,
        width: u32,
        height: u32,
        report: bool,
    ) -> Option<&[u8]> {
        // Bound readback and motion search cost, especially with scale hacks.
        if !(64..=1024).contains(&width)
            || !(64..=1024).contains(&height)
            || width * height > 512 * 512
        {
            self.last_change = None;
            self.until = None;
            self.history.reset();
            log_once!(
                "Frame generation bypassed for unsupported dimensions. Try native resolution."
            );
            return None;
        }
        let now = Instant::now();
        if self.size != (width, height) {
            *self = Self {
                size: (width, height),
                capture: vec![0; (width * height * 4) as usize],
                ..Self::default()
            };
            log!(
                "Experimental frame generation x2: {}x{} compositor",
                width,
                height
            );
        }
        // Internal context only. Each RGBA row is a multiple of four.
        gl.PixelStorei(gl::PACK_ALIGNMENT, 4);
        gl.ReadPixels(
            0,
            0,
            width as _,
            height as _,
            gl::RGBA,
            gl::UNSIGNED_BYTE,
            self.capture.as_mut_ptr().cast(),
        );
        if gl.GetError() != gl::NO_ERROR {
            self.last_change = None;
            self.until = None;
            self.history.reset();
            log_once!("Frame generation capture failed");
            return None;
        }
        let show = self.advance(now);
        if report {
            let stats = &mut self.stats;
            stats.cost += now.elapsed();
            stats.samples += 1;
            let seconds = now
                .duration_since(*stats.start.get_or_insert(now))
                .as_secs_f32();
            if seconds >= 3.0 {
                echo!(
                    "touchHLE FG: {:.1} source changes/s, {:.1} midpoints/s, {:.2} ms/pass (readback + CPU)",
                    stats.changes as f32 / seconds,
                    stats.generated as f32 / seconds,
                    stats.cost.as_secs_f32() * 1000.0 / stats.samples as f32
                );
                *stats = Stats::default();
            }
        }
        show.then_some(&self.middle)
    }

    fn advance(&mut self, now: Instant) -> bool {
        if self.capture == self.previous {
            if self.until.is_some_and(|due| now < due) {
                return true;
            }
            self.until = None;
            return false;
        }
        self.stats.changes += 1;
        let elapsed = self.last_change.replace(now).map(|t| now.duration_since(t));
        // A new source always wins over a pending midpoint. At 60 Hz
        // there is no spare refresh for content already arriving at 60 fps.
        let busy = self.until.take().is_some();
        if let Some(dt) = elapsed.filter(|dt| {
            !busy && (Duration::from_millis(25)..=Duration::from_millis(110)).contains(dt)
        }) {
            luma(&self.previous, &mut self.old_luma);
            luma(&self.capture, &mut self.new_luma);
            let (w, h) = self.size;
            let a = Plane {
                p: &self.old_luma,
                w: w as usize,
                h: h as usize,
            };
            let b = Plane {
                p: &self.new_luma,
                ..a
            };
            self.middle.resize(self.capture.len(), 0);
            if interpolate(
                a,
                b,
                &self.previous,
                &self.capture,
                &mut self.middle,
                &mut self.history,
            ) && self.middle != self.previous
                && self.middle != self.capture
            {
                self.stats.generated += 1;
                // Round to the nearest 60 Hz refresh, allowing for jitter.
                self.until = Some(now + dt / 2 - Duration::from_millis(8));
            }
        } else {
            self.history.reset();
        }
        std::mem::swap(&mut self.previous, &mut self.capture);
        self.capture.resize(self.previous.len(), 0);
        self.until.is_some()
    }
}

fn luma(rgba: &[u8], out: &mut Vec<u8>) {
    out.clear();
    out.extend(
        rgba.chunks_exact(4)
            .map(|p| ((p[0] as u16 * 77 + p[1] as u16 * 150 + p[2] as u16 * 29) >> 8) as u8),
    );
}

#[derive(Clone, Copy)]
struct Plane<'a> {
    p: &'a [u8],
    w: usize,
    h: usize,
}
type Motion = (i32, i32);

impl Plane<'_> {
    fn index(self, x: i32, y: i32) -> usize {
        y.clamp(0, self.h as i32 - 1) as usize * self.w + x.clamp(0, self.w as i32 - 1) as usize
    }
    // Split a full displacement around the midpoint. Symmetric
    // matching avoids forward scattering holes in the output.
    fn cost(self, b: Self, x: i32, y: i32, v: Motion, step: i32) -> u32 {
        let mut sum = 0;
        // For interior patches both sample grids are contiguous within each row.
        let left = x - v.0 / 2 - 2 * step;
        let top = y - v.1 / 2 - 2 * step;
        if left.min(left + v.0) >= 0
            && top.min(top + v.1) >= 0
            && left.max(left + v.0) + 4 * step < self.w as i32
            && top.max(top + v.1) + 4 * step < self.h as i32
        {
            let start = (top * self.w as i32 + left) as usize;
            let other = ((top + v.1) * self.w as i32 + left + v.0) as usize;
            for j in 0..5 {
                for i in 0..5 {
                    let offset = (j * self.w + i) * step as usize;
                    sum += self.p[start + offset].abs_diff(b.p[other + offset]) as u32;
                }
            }
            return sum;
        }
        for j in -2..=2 {
            for i in -2..=2 {
                let (x, y) = (x + i * step, y + j * step);
                sum += self.p[self.index(x - v.0 / 2, y - v.1 / 2)]
                    .abs_diff(b.p[self.index(x + (v.0 - v.0 / 2), y + (v.1 - v.1 / 2))])
                    as u32;
            }
        }
        sum
    }
}

#[derive(Default)]
struct History {
    pan: Option<Motion>,
    patches: Vec<Motion>,
}

impl History {
    fn reset(&mut self) {
        self.pan = None;
        self.patches.clear();
    }
}

fn interpolate(
    a: Plane,
    b: Plane,
    old: &[u8],
    new: &[u8],
    out: &mut [u8],
    history: &mut History,
) -> bool {
    // Estimate a common scroll vector first. Use sparse interior samples
    // so fixed HUD elements at the screen edges have less influence.
    let global_cost = |(dx, dy): Motion, stride: usize| {
        let mut sum = 0u32;
        for y in (18..a.h - 18).step_by(stride) {
            for x in (18..a.w - 18).step_by(stride) {
                let p = (y * a.w + x) as i32;
                let d = (dy / 2) * a.w as i32 + dx / 2;
                let other = dy * a.w as i32 + dx - d;
                sum += a.p[(p - d) as usize].abs_diff(b.p[(p + other) as usize]) as u32;
            }
        }
        sum
    };
    // A repeating background can give the wrong direction a good coarse
    // score. Refine several candidates, then compare them on a denser grid
    // that also samples foreground objects between the repeated patterns.
    let mut shortlist = [(u32::MAX, (0, 0)); 5];
    for dy in (-32..=32).step_by(4) {
        for dx in (-32..=32).step_by(4) {
            let cost = global_cost((dx, dy), 17);
            if cost < shortlist[4].0 {
                shortlist[4] = (cost, (dx, dy));
                shortlist.sort_unstable_by_key(|entry| entry.0);
            }
        }
    }
    let mut camera = (0, 0);
    let stationary = global_cost(camera, 6);
    let mut best = stationary;
    for (_, base) in shortlist {
        let mut candidate = base;
        let mut error = u32::MAX;
        for dy in base.1 - 2..=base.1 + 2 {
            for dx in base.0 - 2..=base.0 + 2 {
                let score = global_cost((dx, dy), 13);
                if score < error {
                    error = score;
                    candidate = (dx, dy);
                }
            }
        }
        let cost = global_cost(candidate, 6);
        if cost < best {
            best = cost;
            camera = candidate;
        }
    }
    let samples = (a.w - 36).div_ceil(6) * (a.h - 36).div_ceil(6);
    // Large residuals after alignment suggest a cut.
    if best > samples as u32 * 36 {
        history.reset();
        return false;
    }

    // Bias ambiguous tiles towards the common scroll. A stationary
    // foreground still wins when its residual is substantially lower.
    let pan = best * 3 < stationary * 2;
    // A repeating texture can give opposite displacements identical
    // scores. Keep the prior pan only if it still wins or ties on two
    // sampling grids. A clear reversal takes effect on this pair.
    if let (Some(prior), true) = (history.pan, pan) {
        if prior != camera
            && global_cost(prior, 6) <= best
            && global_cost(prior, 5) <= global_cost(camera, 5)
        {
            camera = prior;
        }
    }
    let cols = a.w.div_ceil(16);
    let mut field = vec![(0, 0); cols * a.h.div_ceil(16)];
    for ty in (0..a.h).step_by(16) {
        for tx in (0..a.w).step_by(16) {
            let (x, y) = (tx as i32 + 8, ty as i32 + 8);
            let mut v = (0, 0);
            let mut score = a.cost(b, x, y, v, 3);
            // Prefer a stationary tile or the common motion unless a
            // local candidate improves the match by a useful margin.
            let shared = a.cost(b, x, y, camera, 3);
            if (pan && shared <= score + 5) || shared + 25 < score {
                score = shared;
                v = camera;
            }
            if score > 100 && !pan {
                for step in [8, 4, 2, 1] {
                    let center = v;
                    for j in -1..=1 {
                        for i in -1..=1 {
                            let test = (center.0 + i * step, center.1 + j * step);
                            let error = a.cost(b, x, y, test, 3);
                            if error + 40 < score {
                                score = error;
                                v = test;
                            }
                        }
                    }
                }
            }
            if !pan && score > 25 * 24 {
                v = (0, 0);
            }
            field[ty / 16 * cols + tx / 16] = v;
        }
    }

    let stride = a.w.div_ceil(8);
    let mut refined = vec![(0, 0); stride * a.h.div_ceil(8)];
    // Ignore local hints across pan transitions and abrupt speed changes.
    let current = pan.then_some(camera);
    let reuse = history.patches.len() == refined.len()
        && match (history.pan, current) {
            (None, None) => true,
            (Some((x, y)), Some((u, v))) => x * u + y * v > 0 && (x - u).abs() + (y - v).abs() <= 5,
            _ => false,
        };
    history.pan = current;
    history.patches.resize(refined.len(), (0, 0));
    // Reconsider each quadrant using matches from the surrounding
    // blocks. Select an actual vector instead of averaging across an edge.
    for ty in (0..a.h).step_by(8) {
        for tx in (0..a.w).step_by(8) {
            let bx = tx / 16;
            let by = ty / 16;
            let nx = if tx % 16 == 0 {
                bx.saturating_sub(1)
            } else {
                (bx + 1).min(cols - 1)
            };
            let ny = if ty % 16 == 0 {
                by.saturating_sub(1)
            } else {
                (by + 1).min((a.h - 1) / 16)
            };
            let parent = field[by * cols + bx];
            let mut v = parent;
            let mut score = u32::MAX;
            let (x, y) = (tx as i32 + 4, ty as i32 + 4);
            for candidate in [(0, 0), camera, field[by * cols + nx], field[ny * cols + bx]] {
                if candidate == parent || candidate == v {
                    continue;
                }
                if score == u32::MAX {
                    score = a.cost(b, x, y, v, 2);
                }
                if score < 25 {
                    break;
                }
                let error = a.cost(b, x, y, candidate, 2);
                if error + 20 < score {
                    v = candidate;
                    score = error;
                }
            }
            // Parallax can shift roof and ground textures at different
            // speeds. Refine only uncertain moving patches in a coherent pan.
            if pan && score > 75 && v != (0, 0) {
                for step in [4, 2, 1] {
                    let base = v;
                    for (i, j) in [(-step, 0), (step, 0), (0, -step), (0, step)] {
                        let test = (base.0 + i, base.1 + j);
                        let e = a.cost(b, x, y, test, 2);
                        if e + 25 < score {
                            score = e;
                            v = test;
                        }
                    }
                    if score < 50 {
                        break;
                    }
                }
            }
            let k = ty / 8 * stride + tx / 8;
            // Save the independent estimate before applying the hint. A
            // local tie cannot perpetuate an old choice indefinitely.
            let prior = std::mem::replace(&mut history.patches[k], v);
            if reuse && prior != v && score >= 25 && prior.0 * v.0 + prior.1 * v.1 >= 0 {
                if score == u32::MAX {
                    score = a.cost(b, x, y, v, 2);
                }
                if score >= 25 {
                    let cost = a.cost(b, x, y, prior, 2);
                    // Allow less than one extra luminance level on average
                    // across 25 samples. Reject poor and opposing matches.
                    if cost <= score + 20 && cost < 400 {
                        v = prior;
                    }
                }
            }
            refined[k] = v;
        }
    }

    for ty in (0..a.h).step_by(8) {
        for tx in (0..a.w).step_by(8) {
            let k = ty / 8 * stride + tx / 8;
            let v = refined[k];
            let left = if tx > 0 { refined[k - 1] } else { v };
            let right = if tx + 8 < a.w { refined[k + 1] } else { v };
            let up = if ty > 0 { refined[k - stride] } else { v };
            let down = if ty + 8 < a.h { refined[k + stride] } else { v };
            let (dx, dy) = (v.0 / 2, v.1 / 2);
            let (ex, ey) = (v.0 - dx, v.1 - dy);
            for y in ty..(ty + 8).min(a.h) {
                let row = y * a.w;
                if v == (0, 0) {
                    let span = (row + tx) * 4..(row + (tx + 8).min(a.w)) * 4;
                    if old[span.clone()] == new[span.clone()] {
                        out[span.clone()].copy_from_slice(&new[span]);
                        continue;
                    }
                }
                let before = a.index(0, y as i32 - dy);
                let after = b.index(0, y as i32 + ey);
                for x in tx..(tx + 8).min(a.w) {
                    let p = row + x;
                    let mut i = before + (x as i32 - dx).clamp(0, a.w as i32 - 1) as usize;
                    let mut j = after + (x as i32 + ex).clamp(0, a.w as i32 - 1) as usize;
                    let dst = &mut out[p * 4..p * 4 + 4];
                    let mut chosen = v;
                    let mut error = a.p[i].abs_diff(b.p[j]);
                    // Overlap predictions across a two-pixel seam. Use the
                    // neighbor only if its aligned endpoints agree better.
                    if error > 8 && (!pan || v != camera) {
                        let other = match (x - tx, y - ty) {
                            (0 | 1, _) if left != v => left,
                            (6 | 7, _) if right != v => right,
                            (_, 0 | 1) => up,
                            (_, 6 | 7) => down,
                            _ => v,
                        };
                        if other != v {
                            let ox = x as i32 - other.0 / 2;
                            let oy = y as i32 - other.1 / 2;
                            let l = a.index(ox, oy);
                            let r = b.index(ox + other.0, oy + other.1);
                            let alternative = a.p[l].abs_diff(b.p[r]);
                            if alternative.saturating_add(8) < error {
                                chosen = other;
                                i = l;
                                j = r;
                                error = alternative;
                            }
                        }
                    }
                    // An unchanged pixel can belong to a thin overlay. Preserve
                    // it on disagreement, but allow a matching moving object to
                    // cross an otherwise unchanged background.
                    if old[p * 4..p * 4 + 4] == new[p * 4..p * 4 + 4]
                        && (error != 0
                            || (x > 0 && a.p[p] != a.p[p - 1])
                            || (x + 1 < a.w && a.p[p] != a.p[p + 1]))
                    {
                        dst.copy_from_slice(&new[p * 4..p * 4 + 4]);
                    } else if error > 32 {
                        // An unreliable local warp can pull a road marking
                        // into unrelated scenery. Trust a coherent pan more,
                        // but never extend a clamped border into a reveal.
                        let nx = x as i32 + chosen.0 - chosen.0 / 2;
                        let ny = y as i32 + chosen.1 - chosen.1 / 2;
                        if !(0..a.w as i32).contains(&nx) || !(0..a.h as i32).contains(&ny) {
                            dst.copy_from_slice(&old[i * 4..i * 4 + 4]);
                        } else {
                            let src = if pan { j } else { p };
                            dst.copy_from_slice(&new[src * 4..src * 4 + 4]);
                        }
                    } else {
                        for c in 0..4 {
                            dst[c] =
                                ((old[i * 4 + c] as u16 + new[j * 4 + c] as u16 + 1) >> 1) as u8;
                        }
                    }
                }
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foreground_moves_faster_than_camera() {
        let scene = |t: usize| {
            let mut pixels = frame(4 * t);
            for y in 36..56 {
                for x in 0..96 {
                    let p = (y * 96 + x) * 4;
                    let level = (((x + 96 - 6 * t) % 32) * 7) as u8;
                    pixels[p..p + 3].fill(level);
                }
            }
            pixels
        };
        let mut fg = Generator {
            size: (96, 96),
            capture: scene(0),
            ..Default::default()
        };
        let t = Instant::now();
        assert!(!fg.advance(t));
        fg.capture = scene(2);
        assert!(fg.advance(t + Duration::from_millis(60)));
        let expected = scene(1);
        // Check a foreground stripe across a tile boundary and a background row.
        for y in [20, 44] {
            let span = (y * 96 + 32) * 4..(y * 96 + 64) * 4;
            assert_eq!(fg.middle[span.clone()], expected[span]);
        }
    }

    fn frame(shift: usize) -> Vec<u8> {
        (0..96 * 96)
            .flat_map(|i: usize| {
                let x = (i % 96 + 96 - shift) % 96;
                let v = ((x * 43 + (i / 96) * 19 + x * x * 7) % 256) as u8;
                [v, v, v, 255]
            })
            .collect()
    }
    #[test]
    fn pan_midpoint_then_original_without_feedback() {
        let mut fg = Generator {
            size: (96, 96),
            capture: frame(0),
            ..Default::default()
        };
        let t = Instant::now();
        assert!(!fg.advance(t));
        fg.capture = frame(8);
        assert!(fg.advance(t + Duration::from_millis(60)));
        let expected = frame(4);
        for y in 16..80 {
            let r = (y * 96 + 16) * 4..(y * 96 + 80) * 4;
            assert_eq!(fg.middle[r.clone()], expected[r]);
        }
        assert_eq!(fg.previous, frame(8));
        fg.capture = frame(8);
        assert!(fg.advance(t + Duration::from_millis(77)));
        assert!(!fg.advance(t + Duration::from_millis(93)));
        assert_eq!(fg.stats.generated, 1);
    }
    #[test]
    fn fixed_marker_over_a_pan() {
        let mut fg = Generator {
            size: (96, 96),
            ..Default::default()
        };
        let t = Instant::now();
        let marker = (45 * 96 + 43) * 4;
        for shift in [0, 8] {
            fg.capture = frame(shift);
            fg.capture[marker..marker + 4].copy_from_slice(&[255, 0, 0, 255]);
            fg.advance(t + Duration::from_millis(shift as u64 * 8));
        }
        assert_eq!(fg.stats.generated, 1);
        assert_eq!(&fg.middle[marker..marker + 4], &[255, 0, 0, 255]);
        let moving = marker + 8;
        assert_eq!(
            &fg.middle[moving..moving + 4],
            &frame(4)[moving..moving + 4]
        );
    }

    #[test]
    fn odd_pan_and_incomplete_edge_tiles() {
        let (w, h) = (95, 81);
        let mut fg = Generator {
            size: (w, h),
            ..Default::default()
        };
        let t = Instant::now();
        for shift in [0, 15] {
            fg.capture = (0..w * h)
                .flat_map(|i| {
                    let x = (i % w + w - shift) % w;
                    let v = (((x / 8) * 25 + (i / w) * 7) % 256) as u8;
                    [v, v, v, 255]
                })
                .collect();
            fg.advance(t + Duration::from_millis(shift as u64 * 4));
        }
        assert_eq!(fg.stats.generated, 1);
        assert_eq!(fg.middle.len(), (w * h * 4) as usize);
        assert!(fg.middle.chunks_exact(4).all(|p| p[3] == 255));
    }

    #[test]
    fn periodic_scroll_preserves_foreground_direction() {
        // A 32-pixel period makes -15 indistinguishable from +17 unless
        // the search also sees the non-repeating foreground.
        let mut fg = Generator {
            size: (320, 480),
            ..Default::default()
        };
        let t = Instant::now();
        for shift in [0, 15] {
            fg.capture = (0..320 * 480)
                .flat_map(|i| {
                    let x = (i % 320 + shift) % 320;
                    let y = i / 320;
                    let v = if (110..150).contains(&y) && (180..210).contains(&x) {
                        255
                    } else if !(100..380).contains(&y) && x % 32 < 16 {
                        64
                    } else {
                        0
                    };
                    [v, v, v, 255]
                })
                .collect();
            fg.advance(t + Duration::from_millis(shift as u64 * 4));
        }
        assert_eq!(fg.stats.generated, 1);
        assert_eq!(fg.middle[(130 * 320 + 175) * 4], 255);
        assert_eq!(fg.middle[(130 * 320 + 214) * 4], 0);
    }
    #[test]
    fn ambiguous_scroll_retains_direction() {
        let stripes = |shift: usize| {
            (0..96 * 96)
                .flat_map(|i| {
                    let v = (((i % 96 + 96 - shift) % 32) * 7 + i / 96 % 23) as u8;
                    [v, v, v, 255]
                })
                .collect::<Vec<_>>()
        };
        // +16 and -16 produce identical endpoints but different midpoints.
        for dx in [-16, 16] {
            let mut fg = Generator {
                size: (96, 96),
                capture: stripes(0),
                ..Default::default()
            };
            let t = Instant::now();
            assert!(!fg.advance(t));
            fg.history.pan = Some((dx, 0));
            fg.capture = stripes(16);
            assert!(fg.advance(t + Duration::from_millis(60)));
            let expected = stripes((32 + dx / 2) as usize);
            let row = (48 * 96 + 16) * 4..(48 * 96 + 80) * 4;
            assert_eq!(fg.middle[row.clone()], expected[row]);
        }
    }

    #[test]
    fn reverse_without_drag_and_forget_after_gap() {
        let mut fg = Generator {
            size: (96, 96),
            capture: frame(0),
            ..Default::default()
        };
        let t = Instant::now();
        assert!(!fg.advance(t));
        for (ms, shift, dx) in [(60, 8, 8), (120, 16, 8), (180, 8, -8)] {
            fg.capture = frame(shift);
            assert!(fg.advance(t + Duration::from_millis(ms)));
            assert_eq!(fg.history.pan, Some((dx, 0)));
            let expected = frame((shift as i32 - dx / 2) as usize);
            let row = (48 * 96 + 16) * 4..(48 * 96 + 80) * 4;
            assert_eq!(fg.middle[row.clone()], expected[row]);
            fg.capture = frame(shift);
            assert!(!fg.advance(t + Duration::from_millis(ms + 40)));
            assert!(!fg.history.patches.is_empty());
        }
        fg.capture = frame(0);
        assert!(!fg.advance(t + Duration::from_millis(400)));
        assert!(fg.history.patches.is_empty() && fg.history.pan.is_none());
    }

    #[test]
    fn cut_clears_motion() {
        let mut fg = Generator {
            size: (96, 96),
            capture: frame(0),
            ..Default::default()
        };
        let t = Instant::now();
        fg.advance(t);
        fg.capture = frame(8);
        assert!(fg.advance(t + Duration::from_millis(60)));
        fg.capture = frame(8);
        fg.advance(t + Duration::from_millis(100));
        fg.capture = vec![255; 96 * 96 * 4];
        assert!(!fg.advance(t + Duration::from_millis(120)));
        assert!(fg.history.patches.is_empty() && fg.history.pan.is_none());
    }

    #[test]
    fn skip_duplicates_fast_sources_gaps_and_cuts() {
        let mut fg = Generator {
            size: (96, 96),
            ..Default::default()
        };
        let t = Instant::now();
        for (ms, shift) in [(0, 0), (16, 8), (32, 16), (50, 16), (350, 8)] {
            fg.capture = frame(shift);
            assert!(!fg.advance(t + Duration::from_millis(ms)));
        }
        fg.capture = vec![255; 96 * 96 * 4];
        assert!(!fg.advance(t + Duration::from_millis(410)));
        assert_eq!(fg.stats.generated, 0);
    }
}
