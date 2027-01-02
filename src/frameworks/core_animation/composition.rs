/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! The implementation of layer compositing.
//!
//! This is completely original; I don't think Apple document how this works and
//! I haven't attempted to reverse-engineer the details. As such, it probably
//! diverges wildly from what the real iPhone OS does.
#![allow(clippy::zero_ptr)] // alas, as you know, opengl

use super::ca_eagl_layer::find_fullscreen_eagl_layer;
use super::ca_layer::{CALayerHostObject, SharedFrame};
use crate::frameworks::core_animation::animation;
use crate::frameworks::core_graphics::cg_color::CGColorHostObject;
use crate::frameworks::core_graphics::{cg_bitmap_context, cg_image, CGFloat, CGRect};
use crate::gles::egl_fence::Fence;
use crate::gles::gles11_raw as gles11; // constants only
use crate::gles::gles11_raw::types::*;
use crate::gles::present::{present_frame, FpsCounter};
use crate::gles::GLES; // constants only
use crate::image::Image;
use crate::matrix::Matrix;
use crate::mem::SafeWrite;
use crate::objc::{id, msg, msg_class, nil, ObjC};
use crate::Environment;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct State {
    texture_framebuffer: Option<(GLuint, GLuint)>,
    shared_read_framebuffer: Option<GLuint>,
    retired_gpu_textures: Vec<GLuint>,
    recomposite_next: Option<Instant>,
    composing: bool,
    generator: super::frame_generation::Generator,
    fps_counter: Option<FpsCounter>,
    misc_gl_objects: Option<MiscGlObjects>,
}

struct MiscGlObjects {
    /// Texture containing a single rounded corner.
    rounded_corner_texture: GLuint,
    /// [BASIC_SQUARE_POINTS], used as both vertex and texture co-ords for
    /// drawing simple textured quads.
    basic_square_buffer: GLuint,
    /// [FLIPPED_SQUARE_POINTS], used as texture co-ords for some textured
    /// quads.
    flipped_square_buffer: GLuint,
    /// 9-patch rounded corner texture co-ords (always the same).
    rounded_vertex_buffer: GLuint,
    /// 9-patch rounded corner vertex co-ords (varies with ratio of corner
    /// radius to overall rectangle size).
    rounded_tex_coord_buffer: GLuint,
    /// Index buffer for 9-patch (first 6 elements can be used for square).
    index_buffer: GLuint,
}

unsafe fn load_matrix(gles: &mut dyn GLES, matrix: Matrix<4>) {
    gles.LoadMatrixf(matrix.columns().as_ptr() as *const _);
}

/// For use by `NSRunLoop`: call this 60 times per second. Composites the app's
/// visible layers (i.e. UI) and presents it to the screen. Does nothing if
/// composition isn't in use or it's too soon (the latter check is skipped if
/// `force` is set to [true]).
///
/// Returns the time a recomposite is due, if any.
pub fn recomposite_if_necessary(env: &mut Environment, force: bool) -> Option<Instant> {
    // Animation/delegate callbacks may re-enter guest code while composing.
    // Only the opt-in path forces fresh frames from within a guest callback.
    if env.options.legacy_frame_pacing {
        let state = &env.framework_state.core_animation.composition;
        if state.composing {
            return state.recomposite_next;
        }
        if !force && state.recomposite_next.is_some_and(|next| next > Instant::now()) {
            crate::diagnostics::count("composition_deferred");
            return state.recomposite_next;
        }
    }
    let mut animation_state = animation::State::default();
    let windows = env.framework_state.uikit.ui_view.ui_window.windows();
    if !windows.iter().any(|&window| !msg![env; window isHidden]) {
        log_dbg!("No visible windows, skipping composition");
        return None;
    }

    if find_fullscreen_eagl_layer(env) != nil {
        // No composition done, EAGLContext will present directly.
        log_dbg!("Using CAEAGLLayer fast path, skipping composition");
        return None;
    }

    let now = Instant::now();
    let interval = 1.0 / 60.0; // 60Hz
    let mut new_recomposite_next = if force && env.options.legacy_frame_pacing {
        // A forced fresh frame can arrive before the previous periodic
        // deadline. Start from now, rather than advancing the old deadline
        // on every early frame and accumulating an artificial delay.
        Some(now + Duration::from_secs_f64(interval))
    } else if let Some(recomposite_next) = env
        .framework_state
        .core_animation
        .composition
        .recomposite_next
    {
        if !force && recomposite_next > now {
            log_dbg!("Not recompositing yet, wait {:?}", recomposite_next - now);
            return Some(recomposite_next);
        }

        // See NSTimer implementation for a discussion of what this does.
        let overdue_by = now.duration_since(recomposite_next);
        log_dbg!("Recompositing, overdue by {:?}", overdue_by);
        // TODO: Use `.div_duration_f64()` once that is stabilized.
        let advance_by = (overdue_by.as_secs_f64() / interval).max(1.0).ceil();
        assert!(advance_by == (advance_by as u32) as f64);
        let advance_by = advance_by as u32;
        if advance_by > 1 {
            log_dbg!("Warning: compositor is lagging. It is overdue by {}s and has missed {} interval(s)!", overdue_by.as_secs_f64(), advance_by - 1);
        }
        let advance_by = Duration::from_secs_f64(interval)
            .checked_mul(advance_by)
            .unwrap();
        Some(recomposite_next.checked_add(advance_by).unwrap())
    } else {
        Some(now.checked_add(Duration::from_secs_f64(interval)).unwrap())
    };
    env.framework_state
        .core_animation
        .composition
        .recomposite_next = new_recomposite_next;

    if env.options.legacy_frame_pacing {
        env.framework_state.core_animation.composition.composing = true;
        if force { crate::diagnostics::count("composition_fresh_frame"); }
    }
    crate::diagnostics::count("composition_draw");
    let diag_start = crate::diagnostics::time_start();
    let display_start = crate::diagnostics::time_start();
    let window_layers: Vec<id> = windows
        .into_iter()
        .map(|window| {
            let layer: id = msg![env; window layer];
            // Ensure layer bitmaps are up to date.
            display_layers(env, layer);
            layer
        })
        .collect();
    crate::diagnostics::time_end("composition_display_layers", display_start);

    let screen_bounds: CGRect = {
        let screen: id = msg_class![env; UIScreen mainScreen];
        msg![env; screen bounds]
    };
    let scale_hack: u32 = env.options.scale_hack.get();
    let fb_width = screen_bounds.size.width as u32 * scale_hack;
    let fb_height = screen_bounds.size.height as u32 * scale_hack;
    let present_frame_args = (
        env.window().viewport(),
        env.window().rotation_matrix(),
        env.window().virtual_cursor_visible_at(),
    );

    // TODO: draw status bar if it's not hidden

    // Initial state for layer tree traversal (see composite_layer_recursive)
    let cumulative_transform = Matrix::<4>::identity();
    let opacity = 1.0;

    let setup_start = crate::diagnostics::time_start();
    let window = env.window.as_mut().unwrap();
    let mut gles = window.make_internal_gl_ctx_current();
    let retired = &mut env.framework_state.core_animation.composition.retired_gpu_textures;
    if !retired.is_empty() {
        unsafe { gles.DeleteTextures(retired.len() as _, retired.as_ptr()) };
        retired.clear();
    }

    // Set up GL objects needed for render-to-texture. We could draw directly
    // to the screen instead, but this way we can reuse the code for scaling and
    // rotating the screen and drawing the virtual cursor.
    let texture = if let Some((texture, framebuffer)) = env
        .framework_state
        .core_animation
        .composition
        .texture_framebuffer
    {
        unsafe {
            gles.BindFramebufferOES(gles11::FRAMEBUFFER_OES, framebuffer);
        };
        texture
    } else {
        let mut texture = 0;
        let mut framebuffer = 0;
        unsafe {
            gles.GenTextures(1, &mut texture);
            gles.BindTexture(gles11::TEXTURE_2D, texture);
            gles.TexImage2D(
                gles11::TEXTURE_2D,
                0,
                gles11::RGBA as _,
                fb_width as _,
                fb_height as _,
                0,
                gles11::RGBA,
                gles11::UNSIGNED_BYTE,
                std::ptr::null(),
            );
            gles.TexParameteri(
                gles11::TEXTURE_2D,
                gles11::TEXTURE_MIN_FILTER,
                gles11::LINEAR as _,
            );
            gles.TexParameteri(
                gles11::TEXTURE_2D,
                gles11::TEXTURE_MAG_FILTER,
                gles11::LINEAR as _,
            );

            gles.GenFramebuffersOES(1, &mut framebuffer);
            gles.BindFramebufferOES(gles11::FRAMEBUFFER_OES, framebuffer);
            gles.FramebufferTexture2DOES(
                gles11::FRAMEBUFFER_OES,
                gles11::COLOR_ATTACHMENT0_OES,
                gles11::TEXTURE_2D,
                texture,
                0,
            );
            assert_eq!(gles.GetError(), 0);
            assert_eq!(
                gles.CheckFramebufferStatusOES(gles11::FRAMEBUFFER_OES),
                gles11::FRAMEBUFFER_COMPLETE_OES
            );
        }
        env.framework_state
            .core_animation
            .composition
            .texture_framebuffer = Some((texture, framebuffer));
        texture
    };

    // Set up various other GL objects that will be reused on every frame.
    let misc_gl_objects = env
        .framework_state
        .core_animation
        .composition
        .misc_gl_objects
        .get_or_insert_with(|| {
            let dimension = 512usize; // way larger than any reasonable corner
            let mut image = Image::from_pixel_vec(
                vec![255u8; dimension * dimension * 4],
                (dimension as _, dimension as _),
            );
            image.round_corners(dimension as _, /* four_corners: */ false, /* add_sheen: */ false);

            let mut rounded_corner_texture = 0;
            unsafe {
                gles.GenTextures(1, &mut rounded_corner_texture);
                gles.BindTexture(gles11::TEXTURE_2D, rounded_corner_texture);
                // GENERATE_MIPMAP must be set before the texture upload.
                gles.TexParameteri(
                    gles11::TEXTURE_2D,
                    gles11::GENERATE_MIPMAP,
                    gles11::TRUE as _,
                );
                upload_rgba8_pixels(gles.as_mut(), image.pixels(), (dimension as _, dimension as _));
                gles.TexParameteri(
                    gles11::TEXTURE_2D,
                    gles11::TEXTURE_MIN_FILTER,
                    gles11::LINEAR_MIPMAP_LINEAR as _,
                );
                gles.TexParameteri(
                    gles11::TEXTURE_2D,
                    gles11::TEXTURE_WRAP_S,
                    gles11::CLAMP_TO_EDGE as _,
                );
                gles.TexParameteri(
                    gles11::TEXTURE_2D,
                    gles11::TEXTURE_WRAP_T,
                    gles11::CLAMP_TO_EDGE as _,
                );
            }

            let [basic_square_buffer, flipped_square_buffer, rounded_vertex_buffer, rounded_tex_coord_buffer, index_buffer] = unsafe {
                let mut array_buffers = [0; 5];
                gles.GenBuffers(5, array_buffers.as_mut_ptr());
                array_buffers
            };
            unsafe {
                gles.BindBuffer(gles11::ARRAY_BUFFER, basic_square_buffer);
                upload_slice(gles.as_mut(), gles11::ARRAY_BUFFER, &BASIC_SQUARE_POINTS, gles11::STATIC_DRAW);
                gles.BindBuffer(gles11::ARRAY_BUFFER, flipped_square_buffer);
                upload_slice(gles.as_mut(), gles11::ARRAY_BUFFER, &FLIPPED_SQUARE_POINTS, gles11::STATIC_DRAW);
                gles.BindBuffer(gles11::ARRAY_BUFFER, rounded_vertex_buffer);
                upload_slice(gles.as_mut(), gles11::ARRAY_BUFFER, &[0f32; FLOATS_PER_9PATCH], gles11::DYNAMIC_DRAW);
                gles.BindBuffer(gles11::ARRAY_BUFFER, rounded_tex_coord_buffer);
                upload_slice(
                    gles.as_mut(),
                    gles11::ARRAY_BUFFER,
                    &make_9patch_coords([0.0, 1.0, 1.0, 0.0], [0.0, 1.0, 1.0, 0.0]),
                    gles11::STATIC_DRAW,
                );
                // Prevent accidental subsequent use.
                gles.BindBuffer(gles11::ARRAY_BUFFER, 0);

                gles.BindBuffer(gles11::ELEMENT_ARRAY_BUFFER, index_buffer);
                upload_slice(gles.as_mut(), gles11::ELEMENT_ARRAY_BUFFER, &make_9patch_indices(), gles11::STATIC_DRAW);
                // Prevent accidental subsequent use.
                gles.BindBuffer(gles11::ELEMENT_ARRAY_BUFFER, 0);
            }

            MiscGlObjects {
                rounded_corner_texture,
                basic_square_buffer,
                flipped_square_buffer,
                rounded_vertex_buffer,
                rounded_tex_coord_buffer,
                index_buffer,
            }
        });

    // Clear the framebuffer and set up state to prepare for rendering
    unsafe {
        gles.Viewport(0, 0, fb_width as _, fb_height as _);
        gles.ClearColor(0.0, 0.0, 0.0, 1.0);
        gles.Clear(gles11::COLOR_BUFFER_BIT);
        gles.Color4f(1.0, 1.0, 1.0, 1.0);

        gles.MatrixMode(gles11::PROJECTION);
        // Scale down screen-space to normalized device co-ordinates, shift the
        // origin to be at the top-left rather than the center, and flip the
        // Y axis (OpenGL's points up, Core Animation's points down).
        // Using the projection matrix for this is more convenient than adding
        // an extra multiply to composite_layer_recursive.
        load_matrix(
            gles.as_mut(),
            Matrix::from(&Matrix::scale_2d(
                2.0 / screen_bounds.size.width,
                -2.0 / screen_bounds.size.height,
            ))
            .multiply(&Matrix::translate_3d(-1.0, 1.0, 0.0)),
        );
        gles.MatrixMode(gles11::MODELVIEW);
        gles.LoadIdentity();

        // One index buffer to rule them all
        gles.BindBuffer(gles11::ELEMENT_ARRAY_BUFFER, misc_gl_objects.index_buffer);
    }
    std::mem::drop(gles);
    crate::diagnostics::time_end("composition_gl_setup", setup_start);
    let layers_start = crate::diagnostics::time_start();

    // Assumes the windows in the list are ordered back-to-front.
    for root_layer in window_layers {
        // Here's where the actual drawing happens
        unsafe {
            composite_layer_recursive(
                env,
                &mut animation_state,
                root_layer,
                cumulative_transform,
                opacity,
                Clip { edges: [0, 0, fb_width as i32, fb_height as i32], height: fb_height as i32, active: false },
            );
        }
    }

    crate::diagnostics::time_end("composition_layers", layers_start);
    let present_start = crate::diagnostics::time_start();

    // Re-borrow
    let window = env.window.as_mut().unwrap();
    let mut gles = window.make_internal_gl_ctx_current();

    // Clean up some GL state
    unsafe {
        gles.Viewport(0, 0, fb_width as _, fb_height as _);
        gles.Color4f(1.0, 1.0, 1.0, 1.0);
        gles.Disable(gles11::BLEND);
        gles.MatrixMode(gles11::PROJECTION);
        gles.LoadIdentity();
        gles.MatrixMode(gles11::MODELVIEW);
        gles.LoadIdentity();
        gles.BindBuffer(gles11::ARRAY_BUFFER, 0);
        gles.BindBuffer(gles11::ELEMENT_ARRAY_BUFFER, 0);
        assert_eq!(gles.GetError(), 0);
    }

    // Present our rendered frame (bound to TEXTURE_2D). This copies it to the
    // default framebuffer (0) so we need to unbind our internal framebuffer.
    unsafe {
        // The FBO is cleared on every pass. Only the presentation texture
        // changes, never an app-owned surface or the next motion reference.
        let replacement = if env.options.frame_generation {
            env.framework_state.core_animation.composition.generator.process(
                gles.as_mut(), fb_width, fb_height, env.options.print_fps,
            )
        } else {
            None
        };
        gles.BindTexture(gles11::TEXTURE_2D, texture);
        gles.BindFramebufferOES(gles11::FRAMEBUFFER_OES, 0);
        if let Some(pixels) = replacement {
            gles.TexSubImage2D(
                gles11::TEXTURE_2D, 0, 0, 0, fb_width as _, fb_height as _,
                gles11::RGBA, gles11::UNSIGNED_BYTE, pixels.as_ptr().cast(),
            );
        }
        present_frame(
            gles.as_mut(),
            present_frame_args.0,
            present_frame_args.1,
            present_frame_args.2,
        );
        if env.options.print_distinct_fps {
            env.framework_state.core_animation.output.sample(gles.as_mut(), present_frame_args.0);
        }
    }
    std::mem::drop(gles);
    crate::diagnostics::time_end("composition_present_draw", present_start);
    window.swap_window();
    if env.options.print_fps {
        env.framework_state
            .core_animation
            .composition
            .fps_counter
            .get_or_insert_with(FpsCounter::start)
            .count_frame(format_args!("Core Animation compositor"));
    }

    animation_state.update_started_and_finished_animations(env);

    crate::diagnostics::time_end("composition_including_swap", diag_start);
    if env.options.legacy_frame_pacing {
        let state = &mut env.framework_state.core_animation.composition;
        state.composing = false;
        if force {
            let finished = Instant::now();
            let next = new_recomposite_next.unwrap_or(finished);
            let deferred = crate::frame_timing::coalesced_deadline(next, finished, Duration::from_secs_f64(interval));
            if deferred > next { crate::diagnostics::count("composition_coalesced"); }
            new_recomposite_next = Some(deferred);
            state.recomposite_next = new_recomposite_next;
        }
    }
    new_recomposite_next
}

/// Call `displayIfNeeded` on all relevant layers in the tree, so their bitmaps
/// are up to date before compositing.
fn display_layers(env: &mut Environment, root_layer: id) {
    // Tell layers to redraw themselves if needed.

    fn traverse(objc: &ObjC, layer: id, layers_needing_display: &mut Vec<id>) {
        let host_obj = objc.borrow::<CALayerHostObject>(layer);
        if host_obj.hidden {
            return;
        }
        if host_obj.needs_display {
            layers_needing_display.push(layer);
        }
        for &layer in &host_obj.sublayers {
            traverse(objc, layer, layers_needing_display);
        }
    }

    let mut layers_needing_display = Vec::new();
    traverse(&env.objc, root_layer, &mut layers_needing_display);

    for layer in layers_needing_display {
        () = msg![env; layer displayIfNeeded];
    }
}

// Framebuffer pixel coordinates, measured from the top left. For rotated
// layers the enclosing rectangle approximates the transformed mask.
#[derive(Clone, Copy)]
struct Clip {
    edges: [i32; 4],
    height: i32,
    active: bool,
}

impl Clip {
    unsafe fn apply(self, env: &mut Environment) {
        let mut gl = env.window.as_mut().unwrap().make_internal_gl_ctx_current();
        if self.active {
            let [l, t, r, b] = self.edges;
            gl.Enable(gles11::SCISSOR_TEST);
            gl.Scissor(l, self.height - b, r - l, b - t);
        } else {
            gl.Disable(gles11::SCISSOR_TEST);
        }
    }
}

/// Traverses the layer tree and draws each layer.
unsafe fn composite_layer_recursive(
    env: &mut Environment,
    animation_state: &mut animation::State,
    layer: id,
    cumulative_transform: Matrix<4>,
    opacity: CGFloat,
    parent: Clip,
) {
    // TODO: this can't handle zPosition among other things, but it is not
    //       supported yet :)
    // TODO: back-to-front drawing is not efficient, could we use front-to-back?

    // This is both acting as the presentationLayer and the private render layer
    // It might need to be reworked in the future into a guest presentationLayer
    let (host_obj, has_presented_pixels) = animation_state.create_presentation_layer(env, layer);

    if host_obj.hidden {
        return;
    }

    let opacity = opacity * host_obj.opacity;
    let cumulative_transform =
        <Matrix<4> as From<_>>::from(host_obj.superlayer_to_layer_transform())
            .multiply(&cumulative_transform);
    let mut clip = parent;
    if host_obj.masks_to_bounds {
        let scale = env.options.scale_hack.get() as f32;
        let bounds = host_obj.bounds;
        let mut rect = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        for x in [bounds.origin.x, bounds.origin.x + bounds.size.width] {
            for y in [bounds.origin.y, bounds.origin.y + bounds.size.height] {
                let [px, py, ..] = cumulative_transform.transform([x, y, 0., 1.]);
                let x = (px * scale).round() as i32;
                let y = (py * scale).round() as i32;
                rect = [rect[0].min(x), rect[1].min(y), rect[2].max(x), rect[3].max(y)];
            }
        }
        let [l, t, r, b] = parent.edges;
        clip.edges = [l.max(rect[0]), t.max(rect[1]), r.min(rect[2]), b.min(rect[3])];
        if clip.edges[0] >= clip.edges[2] || clip.edges[1] >= clip.edges[3] {
            return;
        }
        clip.active = true;
        clip.apply(env);
    }
    let need_texture = has_presented_pixels
        || host_obj.presented_gpu_frame.is_some()
        || host_obj.contents != nil
        || host_obj.cg_context.is_some();

    // Container-only layers still contribute their transform and opacity, but
    // have no geometry to draw. Avoid GL context/state work for those layers.
    if host_obj.background_color.is_some() || need_texture {
        draw_layer(
            env,
            layer,
            &host_obj,
            cumulative_transform,
            opacity,
            need_texture,
        );
    } else {
        crate::diagnostics::count("compositor_container_skip");
    }

    // Avoid holding a borrow while recursing. Preserve the real layer's
    // current child order, including changes made by animation callbacks.
    let sublayers = env.objc.borrow::<CALayerHostObject>(layer).sublayers.clone();
    for child_layer in sublayers {
        composite_layer_recursive(
            env,
            animation_state,
            child_layer,
            cumulative_transform,
            opacity,
            clip,
        );
    }
    if host_obj.masks_to_bounds {
        parent.apply(env);
    }
}

/// Draw the contents of one presentation layer. The window context is only
/// needed for layers with actual drawable content.
unsafe fn draw_layer(
    env: &mut Environment,
    layer: id,
    host_obj: &CALayerHostObject,
    cumulative_transform: Matrix<4>,
    opacity: CGFloat,
    need_texture: bool,
) {
    let window = env.window.as_mut().unwrap();
    let mut gles = window.make_internal_gl_ctx_current();

    let bounds = host_obj.bounds;
    gles.MatrixMode(gles11::MODELVIEW);
    load_matrix(
        gles.as_mut(),
        Matrix::<4>::from(&Matrix::scale_2d(bounds.size.width, bounds.size.height))
            .multiply(&Matrix::translate_3d(bounds.origin.x, bounds.origin.y, 0.0))
            .multiply(&cumulative_transform),
    );

    // Draw background color, if any
    let have_background = if let Some(background_color) = host_obj.background_color {
        let misc = env
            .framework_state
            .core_animation
            .composition
            .misc_gl_objects
            .as_ref()
            .unwrap();

        let CGColorHostObject { r, g, b, a, .. } = background_color;
        gles.Color4f(
            r * a * opacity,
            g * a * opacity,
            b * a * opacity,
            a * opacity,
        );
        gles.Enable(gles11::BLEND);
        gles.BlendFunc(gles11::ONE, gles11::ONE_MINUS_SRC_ALPHA);

        let radius = host_obj.corner_radius;
        if radius == 0.0 {
            gles.Disable(gles11::TEXTURE_2D);
            gles.DisableClientState(gles11::TEXTURE_COORD_ARRAY);

            gles.EnableClientState(gles11::VERTEX_ARRAY);
            gles.BindBuffer(gles11::ARRAY_BUFFER, misc.basic_square_buffer);
            gles.VertexPointer(2, gles11::FLOAT, 0, 0 as *const GLvoid);

            gles.DrawElements(
                gles11::TRIANGLES,
                SQUARE_INDICES.len() as _,
                gles11::UNSIGNED_BYTE,
                0 as *const GLvoid,
            );
        } else {
            gles.Enable(gles11::TEXTURE_2D);
            gles.BindTexture(gles11::TEXTURE_2D, misc.rounded_corner_texture);
            gles.EnableClientState(gles11::TEXTURE_COORD_ARRAY);
            gles.BindBuffer(gles11::ARRAY_BUFFER, misc.rounded_tex_coord_buffer);
            gles.TexCoordPointer(2, gles11::FLOAT, 0, 0 as *const GLvoid);

            gles.EnableClientState(gles11::VERTEX_ARRAY);
            gles.BindBuffer(gles11::ARRAY_BUFFER, misc.rounded_vertex_buffer);
            upload_slice(
                gles.as_mut(),
                gles11::ARRAY_BUFFER,
                &make_9patch_coords(
                    [
                        0.0,
                        (radius / host_obj.bounds.size.width).min(0.5),
                        (1.0 - radius / host_obj.bounds.size.width).max(0.5),
                        1.0,
                    ],
                    [
                        0.0,
                        (radius / host_obj.bounds.size.height).min(0.5),
                        (1.0 - radius / host_obj.bounds.size.height).max(0.5),
                        1.0,
                    ],
                ),
                gles11::DYNAMIC_DRAW,
            );
            gles.VertexPointer(2, gles11::FLOAT, 0, 0 as *const GLvoid);

            gles.DrawElements(
                gles11::TRIANGLES,
                INDICES_PER_9PATCH as _,
                gles11::UNSIGNED_BYTE,
                0 as *const GLvoid,
            );
        };

        true
    } else {
        false
    };

    let gpu_frame = host_obj.presented_gpu_frame.filter(|_| {
        host_obj.contents == nil && host_obj.cg_context.is_none()
    });
    if let Some(frame) = gpu_frame {
        gles.BindTexture(gles11::TEXTURE_2D, frame.texture);
        crate::diagnostics::count("compositor_gpu_texture_draw");
    } else {
        let need_update = need_texture && !host_obj.gles_texture_is_up_to_date;
        let mut texture_dimensions = host_obj.gles_texture_dimensions;

        if need_texture {
            if let Some(texture) = host_obj.gles_texture {
                gles.BindTexture(gles11::TEXTURE_2D, texture);
            } else {
                assert!(!host_obj.gles_texture_is_up_to_date);
                let mut texture = 0;
                gles.GenTextures(1, &mut texture);
                gles.BindTexture(gles11::TEXTURE_2D, texture);
                // Update original layer texture
                env.objc.borrow_mut::<CALayerHostObject>(layer).gles_texture = Some(texture);
                texture_dimensions = None;
            }
        }

        // Update original layer texture with CAEAGLLayer pixels (slow path), if any
        if need_update {
            let original_host_obj = env.objc.borrow_mut::<CALayerHostObject>(layer);
            if let Some((ref mut pixels, width, height)) = original_host_obj.presented_pixels {
                // Opaque layers may still be faded by a parent/animation. Preserve
                // the existing alpha semantics even when reusing texture storage.
                if original_host_obj.opaque {
                    let alpha_start = crate::diagnostics::time_start();
                    for rgba in pixels.chunks_exact_mut(4) {
                        rgba[3] = 255;
                    }
                    crate::diagnostics::time_end("compositor_eagl_alpha", alpha_start);
                }

                upload_layer_rgba8_pixels(
                    gles.as_mut(),
                    pixels,
                    (width, height),
                    &mut texture_dimensions,
                );
            }
        }

        // Update texture with CGImageRef or CGContextRef pixels, if any
        if need_update {
            if host_obj.contents != nil {
                let image = cg_image::borrow_image(&env.objc, host_obj.contents);

                // No special handling for opacity is needed here: the alpha channel
                // on an image is meaningful and won't be ignored.
                upload_layer_rgba8_pixels(
                    gles.as_mut(),
                    image.pixels(),
                    image.dimensions(),
                    &mut texture_dimensions,
                );
            } else if let Some(cg_context) = host_obj.cg_context {
                // Make sure this is in sync with the code in ca_layer.rs that
                // sets up the context!
                let (width, height, data) = cg_bitmap_context::get_data(&env.objc, cg_context);
                let size = width * height * 4;
                let pixels = env.mem.bytes_at(data.cast(), size);
                upload_layer_rgba8_pixels(
                    gles.as_mut(),
                    pixels,
                    (width, height),
                    &mut texture_dimensions,
                );
            }
        }

        if need_update {
            // Update original layer field
            let original = env.objc.borrow_mut::<CALayerHostObject>(layer);
            original.gles_texture_is_up_to_date = true;
            original.gles_texture_dimensions = texture_dimensions;
        }
    }

    // Draw texture, if any
    if need_texture {
        let misc = env
            .framework_state
            .core_animation
            .composition
            .misc_gl_objects
            .as_ref()
            .unwrap();

        gles.Color4f(opacity, opacity, opacity, opacity);
        if opacity == 1.0 && host_obj.opaque && !have_background {
            gles.Disable(gles11::BLEND);
        } else {
            gles.Enable(gles11::BLEND);
            gles.BlendFunc(gles11::ONE, gles11::ONE_MINUS_SRC_ALPHA);
        }

        gles.EnableClientState(gles11::VERTEX_ARRAY);
        gles.BindBuffer(gles11::ARRAY_BUFFER, misc.basic_square_buffer);
        gles.VertexPointer(2, gles11::FLOAT, 0, 0 as *const GLvoid);

        gles.EnableClientState(gles11::TEXTURE_COORD_ARRAY);
        // Normal images will have top-to-bottom row order, but OpenGL ES
        // expects bottom-to-top, so flip the UVs in that case.
        gles.BindBuffer(
            gles11::ARRAY_BUFFER,
            if host_obj.contents != nil {
                misc.basic_square_buffer
            } else {
                misc.flipped_square_buffer
            },
        );
        gles.TexCoordPointer(2, gles11::FLOAT, 0, 0 as *const GLvoid);
        gles.Enable(gles11::TEXTURE_2D);
        gles.DrawElements(
            gles11::TRIANGLES,
            SQUARE_INDICES.len() as _,
            gles11::UNSIGNED_BYTE,
            0 as *const GLvoid,
        );
    }
}

const FLOATS_PER_POINT: usize = 2;
const BASIC_SQUARE_POINTS: [f32; 4 * FLOATS_PER_POINT] = [0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0];
const SQUARE_INDICES: [u8; 6] = [0, 1, 2, 2, 1, 3];
const FLIPPED_SQUARE_POINTS: [f32; 4 * FLOATS_PER_POINT] = [0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0];
const FLOATS_PER_9PATCH: usize = BASIC_SQUARE_POINTS.len() * 3 * 3;
const INDICES_PER_9PATCH: usize = SQUARE_INDICES.len() * 3 * 3;

fn make_9patch_coords(x_edges: [f32; 4], y_edges: [f32; 4]) -> [f32; FLOATS_PER_9PATCH] {
    let mut out_points = [0.0; FLOATS_PER_9PATCH];
    #[allow(clippy::chunks_exact_to_as_chunks)]
    for (i, out_points_chunk) in out_points
        .chunks_exact_mut(BASIC_SQUARE_POINTS.len())
        .enumerate()
    {
        let (x, y) = (i % 3, i / 3);

        for (dst_xy, src_xy) in out_points_chunk
            .chunks_exact_mut(2)
            .zip(BASIC_SQUARE_POINTS.chunks_exact(2))
        {
            let (x1, x2) = (x_edges[x], x_edges[x + 1]);
            let (y1, y2) = (y_edges[y], y_edges[y + 1]);
            dst_xy[0] = x1 + src_xy[0] * (x2 - x1);
            dst_xy[1] = y1 + src_xy[1] * (y2 - y1);
        }
    }
    out_points
}

fn make_9patch_indices() -> [u8; INDICES_PER_9PATCH] {
    let mut out_indices = [0; SQUARE_INDICES.len() * 3 * 3];
    #[allow(clippy::chunks_exact_to_as_chunks)]
    for (i, out_indices_chunk) in out_indices
        .chunks_exact_mut(SQUARE_INDICES.len())
        .enumerate()
    {
        for (out_index, in_index) in out_indices_chunk
            .iter_mut()
            .zip(SQUARE_INDICES.iter().copied())
        {
            *out_index = in_index + i as u8 * (BASIC_SQUARE_POINTS.len() / FLOATS_PER_POINT) as u8;
        }
    }
    out_indices
}

unsafe fn upload_slice<T: SafeWrite>(
    gles: &mut dyn GLES,
    target: GLenum,
    data: &[T],
    usage: GLenum,
) {
    gles.BufferData(
        target,
        std::mem::size_of_val(data) as _,
        data.as_ptr() as *const _,
        usage,
    )
}

unsafe fn upload_rgba8_pixels(gles: &mut dyn GLES, pixels: &[u8], dimensions: (u32, u32)) {
    gles.TexImage2D(
        gles11::TEXTURE_2D,
        0,
        gles11::RGBA as _,
        dimensions.0 as _,
        dimensions.1 as _,
        0,
        gles11::RGBA,
        gles11::UNSIGNED_BYTE,
        pixels.as_ptr() as *const _,
    );
    gles.TexParameteri(
        gles11::TEXTURE_2D,
        gles11::TEXTURE_MIN_FILTER,
        gles11::LINEAR as _,
    );
    gles.TexParameteri(
        gles11::TEXTURE_2D,
        gles11::TEXTURE_MAG_FILTER,
        gles11::LINEAR as _,
    );
}

/// Update the bound layer texture without reallocating its storage on every
/// submitted frame. Reallocate if the drawable or bitmap changes dimensions.
unsafe fn upload_layer_rgba8_pixels(
    gles: &mut dyn GLES,
    pixels: &[u8],
    dimensions: (u32, u32),
    allocated_dimensions: &mut Option<(u32, u32)>,
) {
    let start = crate::diagnostics::time_start();
    if *allocated_dimensions == Some(dimensions) {
        gles.TexSubImage2D(
            gles11::TEXTURE_2D,
            0,
            0,
            0,
            dimensions.0 as _,
            dimensions.1 as _,
            gles11::RGBA,
            gles11::UNSIGNED_BYTE,
            pixels.as_ptr() as *const _,
        );
        crate::diagnostics::count("compositor_texture_update");
    } else {
        upload_rgba8_pixels(gles, pixels, dimensions);
        *allocated_dimensions = Some(dimensions);
        crate::diagnostics::count("compositor_texture_allocate");
    }
    crate::diagnostics::time_end("compositor_texture_upload", start);
}

/// Retire a texture from the internal context on the next composition instead
/// of changing GL context in CALayer dealloc or in a guest callback.
pub(super) fn retire_gpu_texture(env: &mut Environment, texture: GLuint) {
    env.framework_state.core_animation.composition.retired_gpu_textures.push(texture);
}

/// Snapshot a guest renderbuffer into a compositor-owned texture without
/// reading its pixels into RAM. The guest context must have published its
/// producer fence (or completed its GL work) before calling this function.
///
/// No GL bindings/error state in the guest context are modified. A failure
/// leaves the caller free to use ordinary readback for the very same frame.
pub(crate) fn present_shared_renderbuffer(
    env: &mut Environment,
    layer: id,
    renderbuffer: GLuint,
    dimensions: (u32, u32),
    producer_fence: Option<Fence>,
    fullscreen: bool,
) -> bool {
    let (previous, opaque) = {
        let obj = env.objc.borrow::<CALayerHostObject>(layer);
        (obj.presented_gpu_frame, obj.opaque)
    };
    let window = env.window.as_mut().unwrap();
    let sync = window.shared_gpu_sync();
    let state = &mut env.framework_state.core_animation.composition;
    let (frame, copy_fence) = {
        let mut gles = window.make_internal_gl_ctx_current();
        if let Some(fence) = producer_fence {
            let start = crate::diagnostics::time_start();
            let ready = fence.wait_server_or_client();
            crate::diagnostics::time_end("gpu_copy_producer_wait", start);
            if !ready {
                // No GPU read has been issued. Guest readback can safely
                // synchronize with its own previously submitted rendering.
                return false;
            }
        }
        let start = crate::diagnostics::time_start();
        let frame = unsafe {
            copy_shared_renderbuffer(
                gles.as_mut(),
                &mut state.shared_read_framebuffer,
                previous,
                renderbuffer,
                dimensions,
                opaque,
            )
        };
        crate::diagnostics::time_end("gpu_copy_commands", start);

        // A shared renderbuffer may be modified by the next guest GL call.
        // Fence the copy itself, not the subsequent UIKit composition. The
        // next guest GL call waits even if it is invoked by a display callback.
        let fence = sync.and_then(|sync| sync.insert(gles.as_mut()));
        if fence.is_none() {
            let start = crate::diagnostics::time_start();
            unsafe { gles.Finish() };
            crate::diagnostics::time_end("gpu_copy_consumer_finish", start);
        }
        (frame, fence)
    };
    window.set_pending_gpu_copy(copy_fence);
    let Some(frame) = frame else {
        return false;
    };
    if fullscreen {
        // The opaque fullscreen layer already contains the complete scene.
        // Draw the GPU snapshot directly, without traversing the layer tree
        // or modifying any of the game's blend, alpha or client array state.
        let viewport = window.viewport();
        let rotation = window.rotation_matrix();
        let cursor = window.virtual_cursor_visible_at();
        let mut gles = window.make_internal_gl_ctx_current();
        unsafe {
            gles.BindFramebufferOES(gles11::FRAMEBUFFER_OES, 0);
            gles.BindTexture(gles11::TEXTURE_2D, frame.texture);
            gles.Disable(gles11::BLEND);
            gles.Color4f(1.0, 1.0, 1.0, 1.0);
            gles.MatrixMode(gles11::PROJECTION);
            gles.LoadIdentity();
            gles.MatrixMode(gles11::MODELVIEW);
            gles.LoadIdentity();
            present_frame(gles.as_mut(), viewport, rotation, cursor);
            if env.options.print_distinct_fps {
                env.framework_state.core_animation.output.sample(gles.as_mut(), viewport);
            }
        }
        drop(gles);
        window.swap_window();
    }
    let obj = env.objc.borrow_mut::<CALayerHostObject>(layer);
    obj.presented_pixels = None;
    obj.presented_gpu_frame = Some(frame);
    // Keep an independent UIKit bitmap texture; it may need an upload if
    // contents or its context becomes active later.
    obj.gles_texture_is_up_to_date = false;
    true
}

unsafe fn copy_shared_renderbuffer(
    gles: &mut dyn GLES,
    cached_fbo: &mut Option<GLuint>,
    previous: Option<SharedFrame>,
    renderbuffer: GLuint,
    dimensions: (u32, u32),
    opaque: bool,
) -> Option<SharedFrame> {
    if dimensions.0 == 0 || dimensions.1 == 0
        || gles.GetError() != 0
        || gles.IsRenderbufferOES(renderbuffer) != gles11::TRUE
    {
        clear_internal_gl_errors(gles);
        return None;
    }
    let mut old_fbo = 0;
    let mut old_texture = 0;
    gles.GetIntegerv(gles11::FRAMEBUFFER_BINDING_OES, &mut old_fbo);
    gles.GetIntegerv(gles11::TEXTURE_BINDING_2D, &mut old_texture);
    let fbo = match *cached_fbo {
        Some(name) => name,
        None => {
            let mut name = 0;
            gles.GenFramebuffersOES(1, &mut name);
            if name == 0 {
                clear_internal_gl_errors(gles);
                return None;
            }
            *cached_fbo = Some(name);
            name
        }
    };
    gles.BindFramebufferOES(gles11::FRAMEBUFFER_OES, fbo);
    gles.FramebufferRenderbufferOES(
        gles11::FRAMEBUFFER_OES,
        gles11::COLOR_ATTACHMENT0_OES,
        gles11::RENDERBUFFER_OES,
        renderbuffer,
    );

    let mut texture = previous.map_or(0, |frame| frame.texture);
    let is_new = texture == 0;
    let mut copied = false;
    if gles.CheckFramebufferStatusOES(gles11::FRAMEBUFFER_OES) == gles11::FRAMEBUFFER_COMPLETE_OES
        && gles.GetError() == 0
    {
        if is_new {
            gles.GenTextures(1, &mut texture);
        }
        if texture != 0 {
            gles.BindTexture(gles11::TEXTURE_2D, texture);
            // The old RAM path replaces alpha with 255 for opaque layers.
            // Copy to RGB storage in that case, RGBA otherwise, including
            // when an opaque layer is faded by a parent animation.
            if previous.is_some_and(|p| p.dimensions == dimensions && p.opaque == opaque) {
                gles.CopyTexSubImage2D(
                    gles11::TEXTURE_2D, 0, 0, 0, 0, 0,
                    dimensions.0 as _, dimensions.1 as _,
                );
                crate::diagnostics::count("gpu_copy_texture_update");
            } else {
                let format = if opaque { gles11::RGB } else { gles11::RGBA };
                gles.CopyTexImage2D(
                    gles11::TEXTURE_2D, 0, format as _, 0, 0,
                    dimensions.0 as _, dimensions.1 as _, 0,
                );
                gles.TexParameteri(gles11::TEXTURE_2D, gles11::TEXTURE_MIN_FILTER, gles11::LINEAR as _);
                gles.TexParameteri(gles11::TEXTURE_2D, gles11::TEXTURE_MAG_FILTER, gles11::LINEAR as _);
                gles.TexParameteri(gles11::TEXTURE_2D, gles11::TEXTURE_WRAP_S, gles11::CLAMP_TO_EDGE as _);
                gles.TexParameteri(gles11::TEXTURE_2D, gles11::TEXTURE_WRAP_T, gles11::CLAMP_TO_EDGE as _);
                crate::diagnostics::count("gpu_copy_texture_allocate");
            }
            copied = gles.GetError() == 0;
        }
    }

    // Do not retain guest renderbuffer storage through the compositor FBO
    // after copying. Restore bindings even when the copy was unsuccessful.
    gles.FramebufferRenderbufferOES(
        gles11::FRAMEBUFFER_OES,
        gles11::COLOR_ATTACHMENT0_OES,
        gles11::RENDERBUFFER_OES,
        0,
    );
    gles.BindFramebufferOES(gles11::FRAMEBUFFER_OES, old_fbo as _);
    gles.BindTexture(gles11::TEXTURE_2D, old_texture as _);
    if gles.GetError() != 0 {
        copied = false;
    }
    if copied {
        Some(SharedFrame { texture, dimensions, opaque })
    } else {
        if is_new && texture != 0 {
            gles.DeleteTextures(1, &texture);
        }
        // Only internal GL errors have been queried. Clear any remaining ones
        // from the rejected optimization before the ordinary compositor runs.
        clear_internal_gl_errors(gles);
        None
    }
}

unsafe fn clear_internal_gl_errors(gles: &mut dyn GLES) {
    for _ in 0..8 {
        if gles.GetError() == 0 {
            break;
        }
    }
}
