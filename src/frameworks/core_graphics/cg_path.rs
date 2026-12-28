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
    fn move_to(&mut self, point: CGPoint) {
        self.subpaths.push(Subpath {
            points: vec![point],
            closed: false,
        });
    }

    fn line_to(&mut self, point: CGPoint) {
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
