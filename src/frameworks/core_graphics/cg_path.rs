/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Straight-line Core Graphics paths and nonzero-winding polygon fills.

use super::cg_affine_transform::CGAffineTransform;
use super::{CGFloat, CGPoint};
use crate::dyld::{export_c_func, FunctionExports};
use crate::frameworks::core_foundation::{CFRelease, CFTypeRef};
use crate::mem::ConstPtr;
use crate::objc::{objc_classes, ClassExports, HostObject};
use crate::Environment;

pub type CGPathRef = CFTypeRef;

#[derive(Clone, Default)]
struct Subpath {
    points: Vec<CGPoint>,
    closed: bool,
}

#[derive(Clone, Default)]
pub(super) struct Path {
    subpaths: Vec<Subpath>,
}
impl Path {
    pub(super) fn move_to(&mut self, point: CGPoint) {
        self.subpaths.push(Subpath {
            points: vec![point],
            closed: false,
        });
    }

    pub(super) fn line_to(&mut self, point: CGPoint) {
        match self.subpaths.last_mut() {
            Some(subpath) if !subpath.closed => subpath.points.push(point),
            Some(subpath) => {
                let first = subpath.points[0];
                self.move_to(first);
                self.line_to(point);
            }
            None => self.move_to(point),
        }
    }

    /// Compute tangency in user space, then transform the sampled arc.
    /// This also handles ellipses under non-uniform scaling.
    pub(super) fn arc_to(
        &mut self,
        corner: CGPoint,
        end: CGPoint,
        radius: CGFloat,
        transform: CGAffineTransform,
    ) {
        let Some(subpath) = self.subpaths.last() else {
            return;
        };
        let current = if subpath.closed {
            subpath.points[0]
        } else {
            *subpath.points.last().unwrap()
        };
        let start = transform.invert().apply_to_point(current);
        let (ax, ay) = (corner.x - start.x, corner.y - start.y);
        let (bx, by) = (end.x - corner.x, end.y - corner.y);
        let cross = ax * by - ay * bx;
        if cross == 0.0 || radius <= 0.0 {
            self.line_to(transform.apply_to_point(corner));
            return;
        }
        let turn = cross.atan2(ax * bx + ay * by);
        let distance = radius * (turn.abs() * 0.5).tan();
        let length = ax.hypot(ay);
        let (ux, uy) = (ax / length, ay / length);
        let (rx, ry) = (uy * radius * turn.signum(), -ux * radius * turn.signum());
        let cx = corner.x - ux * distance - rx;
        let cy = corner.y - uy * distance - ry;
        // Bound both angular step and work for very large radii.
        let steps = (turn.abs() * radius.sqrt().max(8.0))
            .ceil()
            .clamp(1.0, 256.0) as u32;
        for i in 0..=steps {
            let (sin, cos) = (turn * i as f32 / steps as f32).sin_cos();
            self.line_to(transform.apply_to_point(CGPoint {
                x: cx + rx * cos - ry * sin,
                y: cy + rx * sin + ry * cos,
            }));
        }
    }

    pub(super) fn close(&mut self) {
        if let Some(subpath) = self.subpaths.last_mut() {
            subpath.closed = true;
        }
    }

    pub(super) fn append_transformed(&mut self, other: &Path, transform: CGAffineTransform) {
        self.subpaths.extend(other.subpaths.iter().map(|subpath| Subpath {
            points: subpath.points.iter().map(|&point| transform.apply_to_point(point)).collect(),
            closed: subpath.closed,
        }));
    }

    /// Rasterize filled (implicitly closed) subpaths using the nonzero
    /// winding rule, clipped to bitmap bounds. No curves or antialiasing yet.
    /// Use a pixel-center scanline, not a per-pixel point-in-polygon test.
    pub(super) fn fill_spans(&self, width: u32, height: u32, mut span: impl FnMut(i32, i32, i32)) {
        let mut edges = Vec::new();
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for subpath in &self.subpaths {
            if subpath.points.len() < 3 {
                continue;
            }
            for (&a, &b) in subpath.points.iter().zip(subpath.points.iter().cycle().skip(1)) {
                let (ax, ay, bx, by) = (a.x as f64, a.y as f64, b.x as f64, b.y as f64);
                if ![ax, ay, bx, by].iter().all(|v| v.is_finite()) || ay == by {
                    continue;
                }
                min_y = min_y.min(ay).min(by);
                max_y = max_y.max(ay).max(by);
                edges.push((ax, ay, bx, by));
            }
        }
        let row_start = (min_y - 0.5).ceil().clamp(0.0, height as f64) as u32;
        let row_end = (max_y - 0.5).ceil().clamp(0.0, height as f64) as u32;
        let mut intersections = Vec::new();
        for row in row_start..row_end {
            let y = row as f64 + 0.5;
            intersections.clear();
            for &(ax, ay, bx, by) in &edges {
                if (ay <= y && y < by) || (by <= y && y < ay) {
                    let x = ax + (bx - ax) * (y - ay) / (by - ay);
                    intersections.push((x, if by > ay { 1i64 } else { -1i64 }));
                }
            }
            intersections.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0i64;
            let mut left = 0.0f64;
            for (x, change) in intersections.iter().copied() {
                let previous = winding;
                winding += change;
                if previous == 0 && winding != 0 {
                    left = x;
                } else if previous != 0 && winding == 0 {
                    let start = (left - 0.5).ceil().clamp(0.0, width as f64) as i32;
                    let end = (x - 0.5).ceil().clamp(0.0, width as f64) as i32;
                    if start < end {
                        span(row as i32, start, end);
                    }
                }
            }
        }
    }
}

#[derive(Default)]
pub(super) struct CGPathHostObject(pub(super) Path);
impl HostObject for CGPathHostObject {}

pub const CLASSES: ClassExports = objc_classes! {
    (env, this, _cmd);
    @implementation _touchHLE_CGPath: NSObject
    @end
};

fn CGPathCreateMutable(env: &mut Environment) -> CGPathRef {
    let class = env.objc.get_known_class("_touchHLE_CGPath", &mut env.mem);
    env.objc.alloc_object(class, Box::<CGPathHostObject>::default(), &mut env.mem)
}

fn transformed_point(env: &Environment, transform: ConstPtr<CGAffineTransform>, x: CGFloat, y: CGFloat) -> CGPoint {
    let point = CGPoint { x, y };
    if transform.is_null() {
        point
    } else {
        env.mem.read(transform).apply_to_point(point)
    }
}

fn CGPathMoveToPoint(env: &mut Environment, path: CGPathRef, transform: ConstPtr<CGAffineTransform>, x: CGFloat, y: CGFloat) {
    let point = transformed_point(env, transform, x, y);
    env.objc.borrow_mut::<CGPathHostObject>(path).0.move_to(point);
}

fn CGPathAddLineToPoint(env: &mut Environment, path: CGPathRef, transform: ConstPtr<CGAffineTransform>, x: CGFloat, y: CGFloat) {
    let point = transformed_point(env, transform, x, y);
    env.objc.borrow_mut::<CGPathHostObject>(path).0.line_to(point);
}

fn CGPathCloseSubpath(env: &mut Environment, path: CGPathRef) {
    env.objc.borrow_mut::<CGPathHostObject>(path).0.close();
}

fn CGPathRelease(env: &mut Environment, path: CGPathRef) {
    if !path.is_null() {
        CFRelease(env, path);
    }
}

pub const FUNCTIONS: FunctionExports = &[
    export_c_func!(CGPathCreateMutable()),
    export_c_func!(CGPathMoveToPoint(_, _, _, _)),
    export_c_func!(CGPathAddLineToPoint(_, _, _, _)),
    export_c_func!(CGPathCloseSubpath(_)),
    export_c_func!(CGPathRelease(_)),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arc_to_follows_both_turns_and_handles_straight_lines() {
        use crate::frameworks::core_graphics::cg_affine_transform::CGAffineTransformIdentity;
        for sign in [-1.0f32, 0.0, 1.0] {
            let mut path = Path::default();
            path.move_to(CGPoint { x: 0.0, y: 0.0 });
            path.arc_to(
                CGPoint { x: 10.0, y: 0.0 },
                CGPoint {
                    x: 20.0 - 10.0 * sign.abs(),
                    y: sign * 10.0,
                },
                2.0,
                CGAffineTransformIdentity,
            );
            let points = &path.subpaths[0].points;
            if sign == 0.0 {
                assert_eq!(points.len(), 2);
                assert!(points[1].x == 10.0 && points[1].y == 0.0);
            } else {
                assert!((points[1].x - 8.0).abs() < 0.001 && points[1].y.abs() < 0.001);
                let last = points.last().unwrap();
                assert!((last.x - 10.0).abs() < 0.001 && (last.y - sign * 2.0).abs() < 0.001);
            }
        }
    }

    #[test]
    fn clipped_triangle_fills_pixel_centers() {
        let mut path = Path::default();
        path.move_to(CGPoint { x: 0.0, y: 0.0 });
        path.line_to(CGPoint { x: 4.0, y: 0.0 });
        path.line_to(CGPoint { x: 0.0, y: 4.0 });
        let mut rows = Vec::new();
        path.fill_spans(3, 4, |row, left, right| rows.push((row, left, right)));
        assert_eq!(rows, vec![(0, 0, 3), (1, 0, 2), (2, 0, 1)]);
    }
}
