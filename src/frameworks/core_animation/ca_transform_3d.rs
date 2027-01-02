/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! CATransform3D uses row vectors, with translation in the last row.

use crate::abi::{impl_GuestRet_for_large_struct, GuestArg};
use crate::dyld::{export_c_func, ConstantExports, FunctionExports, HostConstant};
use crate::frameworks::core_graphics::cg_affine_transform::CGAffineTransform;
use crate::mem::SafeRead;
use crate::Environment;

#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CATransform3D([f32; 16]);
unsafe impl SafeRead for CATransform3D {}
impl GuestArg for CATransform3D {
    const REG_COUNT: usize = 16;
    fn from_regs(regs: &[u32]) -> Self {
        Self(std::array::from_fn(|i| f32::from_bits(regs[i])))
    }
    fn to_regs(self, regs: &mut [u32]) {
        regs[..16].copy_from_slice(&self.0.map(f32::to_bits));
    }
}
impl_GuestRet_for_large_struct!(CATransform3D);

#[rustfmt::skip]
const IDENTITY: CATransform3D = CATransform3D([
    1., 0., 0., 0.,
    0., 1., 0., 0.,
    0., 0., 1., 0.,
    0., 0., 0., 1.,
]);

impl CATransform3D {
    pub fn from_affine(t: CGAffineTransform) -> Self {
        let CGAffineTransform { a, b, c, d, tx, ty } = t;
        Self([a, b, 0., 0., c, d, 0., 0., 0., 0., 1., 0., tx, ty, 0., 1.])
    }
    pub fn affine(self) -> CGAffineTransform {
        let [a, b, _, _, c, d, _, _, _, _, _, _, tx, ty, _, _] = self.0;
        CGAffineTransform { a, b, c, d, tx, ty }
    }
    fn rotate(self, angle: f32, x: f32, y: f32, z: f32) -> Self {
        let length = x.hypot(y).hypot(z);
        if length == 0. {
            return self;
        }
        let (x, y, z) = (x / length, y / length, z / length);
        let (s, c) = angle.sin_cos();
        let k = 1. - c;
        // Prepend the rotation, preserving the existing translation.
        #[rustfmt::skip]
        let r = [
            c+k*x*x, k*x*y+s*z, k*x*z-s*y, 0.,
            k*y*x-s*z, c+k*y*y, k*y*z+s*x, 0.,
            k*z*x+s*y, k*z*y-s*x, c+k*z*z, 0.,
            0.,0.,0.,1.,
        ];
        Self(std::array::from_fn(|i| {
            (0..4)
                .map(|j| r[i / 4 * 4 + j] * self.0[4 * j + i % 4])
                .sum()
        }))
    }
}

fn CATransform3DRotate(
    _env: &mut Environment,
    t: CATransform3D,
    angle: f32,
    x: f32,
    y: f32,
    z: f32,
) -> CATransform3D {
    t.rotate(angle, x, y, z)
}

pub const CONSTANTS: ConstantExports = &[(
    "_CATransform3DIdentity",
    HostConstant::Custom(|env| env.mem.alloc_and_write(IDENTITY).cast().cast_const()),
)];
pub const FUNCTIONS: FunctionExports = &[export_c_func!(CATransform3DRotate(_, _, _, _, _))];

#[test]
fn rotate_in_plane() {
    let mut t = IDENTITY;
    t.0[12] = 9.;
    let result = t.rotate(std::f32::consts::FRAC_PI_2, 0., 0., 2.);
    assert!(result.0[0].abs() < 1e-6);
    assert!((result.0[1] - 1.).abs() < 1e-6);
    assert!((result.0[4] + 1.).abs() < 1e-6);
    assert_eq!(result.0[12], 9.);
    assert_eq!(result.rotate(1., 0., 0., 0.), result);
}
