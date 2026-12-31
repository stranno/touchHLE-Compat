// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Bejeweled 2 v1.0 uses many shared ES 1 contexts for offscreen passes.
//! Only the state used by those passes is virtualized. They use texture
//! unit zero, client memory, and single-level projection/modelview matrices.
//! Keep the presenting context and background uploaders on their own drivers.

use super::{
    get_floats, get_int, get_ints, get_ptr,
    gles11::{
        types::*, BLEND, BLEND_DST, BLEND_SRC, COLOR_ARRAY, COLOR_ARRAY_POINTER, COLOR_ARRAY_SIZE,
        COLOR_ARRAY_STRIDE, COLOR_ARRAY_TYPE, COLOR_CLEAR_VALUE, CURRENT_COLOR, FALSE,
        FRAMEBUFFER_BINDING_OES, FRAMEBUFFER_OES, MATRIX_MODE, MODELVIEW, MODELVIEW_MATRIX,
        PROJECTION, PROJECTION_MATRIX, RENDERBUFFER_BINDING_OES, RENDERBUFFER_OES, SCISSOR_BOX,
        SCISSOR_TEST, TEXTURE_2D, TEXTURE_BINDING_2D, TEXTURE_COORD_ARRAY,
        TEXTURE_COORD_ARRAY_POINTER, TEXTURE_COORD_ARRAY_SIZE, TEXTURE_COORD_ARRAY_STRIDE,
        TEXTURE_COORD_ARRAY_TYPE, VERTEX_ARRAY, VERTEX_ARRAY_POINTER, VERTEX_ARRAY_SIZE,
        VERTEX_ARRAY_STRIDE, VERTEX_ARRAY_TYPE, VIEWPORT,
    },
    GLESContext, GLES,
};
use crate::window::Window;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

pub(super) type Slot = Rc<RefCell<Option<Snapshot>>>;

pub(super) struct Worker {
    context: Box<dyn GLESContext>,
    initial: Snapshot,
    active: Weak<RefCell<Option<Snapshot>>>,
}

impl Worker {
    pub(super) fn new(mut context: Box<dyn GLESContext>, window: &mut Window) -> Self {
        let initial = unsafe { Snapshot::capture(context.make_current(window).as_mut()) };
        Self {
            context,
            initial,
            active: Weak::new(),
        }
    }

    pub(super) fn activate(&mut self, slot: &Slot, window: &mut Window) -> &mut dyn GLESContext {
        // Switch on actual GL use, including implicit guest thread switches.
        // Weak identity prevents reuse of a freed guest address aliasing a new slot.
        if self.active.as_ptr() != Rc::as_ptr(slot) {
            let mut gl = self.context.make_current(window);
            unsafe {
                if let Some(old) = self.active.upgrade() {
                    *old.borrow_mut() = Some(Snapshot::capture(gl.as_mut()));
                }
                slot.borrow()
                    .as_ref()
                    .unwrap_or(&self.initial)
                    .apply(gl.as_mut());
            }
            self.active = Rc::downgrade(slot);
        }
        self.context.as_mut()
    }
}

struct Array {
    size: GLint,
    kind: GLenum,
    stride: GLsizei,
    pointer: *const GLvoid,
    enabled: bool,
}

impl Array {
    unsafe fn capture(
        gl: &mut dyn GLES,
        name: GLenum,
        size: GLenum,
        kind: GLenum,
        stride: GLenum,
        pointer: GLenum,
    ) -> Self {
        Self {
            size: get_int(gl, size),
            kind: get_int(gl, kind) as _,
            stride: get_int(gl, stride),
            pointer: get_ptr(gl, pointer),
            enabled: gl.IsEnabled(name) != FALSE,
        }
    }
}

pub(super) struct Snapshot {
    framebuffer: GLuint,
    renderbuffer: GLuint,
    texture: GLuint,
    viewport: [GLint; 4],
    scissor: [GLint; 4],
    color: [GLfloat; 4],
    clear: [GLfloat; 4],
    blend: (GLenum, GLenum),
    caps: [(GLenum, bool); 3],
    mode: GLenum,
    projection: [GLfloat; 16],
    modelview: [GLfloat; 16],
    vertex: Array,
    texcoord: Array,
    color_array: Array,
}

impl Snapshot {
    unsafe fn capture(gl: &mut dyn GLES) -> Self {
        Self {
            framebuffer: get_int(gl, FRAMEBUFFER_BINDING_OES) as _,
            renderbuffer: get_int(gl, RENDERBUFFER_BINDING_OES) as _,
            texture: get_int(gl, TEXTURE_BINDING_2D) as _,
            viewport: get_ints(gl, VIEWPORT),
            scissor: get_ints(gl, SCISSOR_BOX),
            color: get_floats(gl, CURRENT_COLOR),
            clear: get_floats(gl, COLOR_CLEAR_VALUE),
            blend: (get_int(gl, BLEND_SRC) as _, get_int(gl, BLEND_DST) as _),
            caps: [BLEND, TEXTURE_2D, SCISSOR_TEST].map(|cap| (cap, gl.IsEnabled(cap) != FALSE)),
            mode: get_int(gl, MATRIX_MODE) as _,
            projection: get_floats(gl, PROJECTION_MATRIX),
            modelview: get_floats(gl, MODELVIEW_MATRIX),
            vertex: Array::capture(
                gl,
                VERTEX_ARRAY,
                VERTEX_ARRAY_SIZE,
                VERTEX_ARRAY_TYPE,
                VERTEX_ARRAY_STRIDE,
                VERTEX_ARRAY_POINTER,
            ),
            texcoord: Array::capture(
                gl,
                TEXTURE_COORD_ARRAY,
                TEXTURE_COORD_ARRAY_SIZE,
                TEXTURE_COORD_ARRAY_TYPE,
                TEXTURE_COORD_ARRAY_STRIDE,
                TEXTURE_COORD_ARRAY_POINTER,
            ),
            color_array: Array::capture(
                gl,
                COLOR_ARRAY,
                COLOR_ARRAY_SIZE,
                COLOR_ARRAY_TYPE,
                COLOR_ARRAY_STRIDE,
                COLOR_ARRAY_POINTER,
            ),
        }
    }

    unsafe fn apply(&self, gl: &mut dyn GLES) {
        gl.BindFramebufferOES(FRAMEBUFFER_OES, self.framebuffer);
        gl.BindRenderbufferOES(RENDERBUFFER_OES, self.renderbuffer);
        gl.BindTexture(TEXTURE_2D, self.texture);
        let [x, y, w, h] = self.viewport;
        gl.Viewport(x, y, w, h);
        let [x, y, w, h] = self.scissor;
        gl.Scissor(x, y, w, h);
        let [r, g, b, a] = self.color;
        gl.Color4f(r, g, b, a);
        let [r, g, b, a] = self.clear;
        gl.ClearColor(r, g, b, a);
        gl.BlendFunc(self.blend.0, self.blend.1);
        for (cap, on) in self.caps {
            if on {
                gl.Enable(cap)
            } else {
                gl.Disable(cap)
            }
        }
        gl.MatrixMode(PROJECTION);
        gl.LoadMatrixf(self.projection.as_ptr());
        gl.MatrixMode(MODELVIEW);
        gl.LoadMatrixf(self.modelview.as_ptr());
        gl.MatrixMode(self.mode);
        let a = &self.vertex;
        gl.VertexPointer(a.size, a.kind, a.stride, a.pointer);
        let a = &self.texcoord;
        gl.TexCoordPointer(a.size, a.kind, a.stride, a.pointer);
        let a = &self.color_array;
        gl.ColorPointer(a.size, a.kind, a.stride, a.pointer);
        for (name, array) in [
            (VERTEX_ARRAY, &self.vertex),
            (TEXTURE_COORD_ARRAY, &self.texcoord),
            (COLOR_ARRAY, &self.color_array),
        ] {
            if array.enabled {
                gl.EnableClientState(name)
            } else {
                gl.DisableClientState(name)
            }
        }
    }
}
