/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `AudioServices.h` (Audio Services)

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::abi::{CallFromHost, GuestFunction};

use crate::audio::openal as al;
use crate::audio::openal::al_types::*;
use crate::audio::openal::{OpenAL, OpenALManager};

use super::audio_queue::decode_buffer;
use crate::dyld::{export_c_func, FunctionExports};
use crate::frameworks::carbon_core::OSStatus;
use crate::frameworks::core_audio_types::{fourcc, AudioStreamBasicDescription};
use crate::frameworks::core_foundation::cf_url::CFURLRef;
use crate::frameworks::core_foundation::cf_run_loop::{
    CFRunLoopGetMain, CFRunLoopRef, kCFRunLoopCommonModes, kCFRunLoopDefaultMode,
};
use crate::frameworks::core_foundation::cf_string::CFStringRef;
use crate::frameworks::foundation::ns_string;
use crate::frameworks::foundation::ns_url::to_rust_path;
use crate::mem::{GuestUSize, MutPtr, MutVoidPtr};
use crate::{audio, Environment};

/// Usually a FourCC.
type AudioServicesPropertyID = u32;
type SystemSoundID = u32;

const kAudioServicesUnsupportedPropertyError: OSStatus = fourcc(b"pty?") as _;
const kSystemSoundID_Vibrate: SystemSoundID = 0x00000FFF;
const kAudioServicesSystemSoundUnspecifiedError: OSStatus = -1500;

const INITIAL_SYSTEM_SOUND_ID: SystemSoundID = 0x1001;

#[derive(Copy, Clone)]
struct Completion {
    callback: GuestFunction,
    client_data: MutVoidPtr,
}

struct SystemSoundData {
    al_source: ALuint,
    al_buffer: ALuint,
    completion: Option<Completion>,
    awaiting_completion: bool,
}

pub struct State {
    sounds: HashMap<SystemSoundID, SystemSoundData>,
    data_top: SystemSoundID,
    // Optional host-only click, not a guest SystemSoundID. Its resources
    // have the same lifetime as the internal AudioToolbox OpenAL context.
    trism_menu_sound: Option<(ALuint, ALuint)>,
    trism_menu_sound_attempted: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            sounds: Default::default(),
            data_top: INITIAL_SYSTEM_SOUND_ID,
            trism_menu_sound: None,
            trism_menu_sound_attempted: false,
        }
    }
}

impl State {
    fn get_with_context<'s, 'm: 's>(
        framework_state: &'s mut crate::frameworks::State,
        manager: &'m mut OpenALManager,
    ) -> (&'s mut Self, OpenAL<'s>) {
        let toolbox = &mut framework_state.audio_toolbox;
        (
            &mut toolbox.audio_services,
            toolbox.al_context.make_al_context_current(manager),
        )
    }
}

// Trism 1.0 includes a 46 ms mono unsigned 8-bit PCM WAV that it never
// requests through AudioServices. The optional menu click is loaded from
// the installed app, decoded once and kept entirely outside guest sound IDs.
fn load_trism_menu_sound(env: &mut Environment) -> Option<(ALuint, ALuint)> {
    let path = env.bundle.bundle_path().join("menu_press.wav");
    if env.fs.size(&path).ok()? > 65536 {
        return None;
    }
    let mut file = audio::AudioFile::open_for_reading(&path, &env.fs).ok()?;
    let description = file.audio_description();
    if description.channels_per_frame != 1
        || description.bits_per_channel != 8
        || description.sample_rate != 22050.0
        || !matches!(description.format, audio::AudioFormat::LinearPcm { is_float: false, .. })
    {
        return None;
    }
    let bytes = usize::try_from(file.byte_count()).ok()?;
    if bytes == 0 || bytes > 65536 {
        return None;
    }
    // AudioFile::read_bytes already returns unsigned 8-bit PCM for OpenAL.
    let mut samples = vec![0u8; bytes];
    if file.read_bytes(0, &mut samples).ok()? != bytes {
        return None;
    }

    let (_, context) =
        State::get_with_context(&mut env.framework_state, &mut env.openal_manager);
    let mut buffer: ALuint = 0;
    let mut source: ALuint = 0;
    unsafe {
        // Fail silently rather than breaking the app over an optional sound.
        if context.GetError() != 0 {
            return None;
        }
        context.GenBuffers(1, &mut buffer);
        if context.GetError() != 0 {
            return None;
        }
        context.BufferData(
            buffer,
            al::AL_FORMAT_MONO8,
            samples.as_ptr() as *const ALvoid,
            bytes as ALsizei,
            22050,
        );
        if context.GetError() != 0 {
            context.DeleteBuffers(1, &buffer);
            let _ = context.GetError();
            return None;
        }
        context.GenSources(1, &mut source);
        if context.GetError() != 0 {
            context.DeleteBuffers(1, &buffer);
            let _ = context.GetError();
            return None;
        }
        context.Sourcei(source, al::AL_BUFFER, buffer as ALint);
        context.Sourcei(source, 0x0202, 1); // AL_SOURCE_RELATIVE
        context.Sourcef(source, 0x1021, 0.0); // AL_ROLLOFF_FACTOR
        if context.GetError() != 0 {
            context.DeleteSources(1, &source);
            context.DeleteBuffers(1, &buffer);
            let _ = context.GetError();
            return None;
        }
    }
    Some((source, buffer))
}

pub(crate) fn play_trism_menu_sound(env: &mut Environment) {
    if !env.framework_state.audio_toolbox.audio_services.trism_menu_sound_attempted {
        env.framework_state.audio_toolbox.audio_services.trism_menu_sound_attempted = true;
        let sound = load_trism_menu_sound(env);
        env.framework_state.audio_toolbox.audio_services.trism_menu_sound = sound;
        if sound.is_some() {
            log!("Optional Trism menu sound loaded from menu_press.wav");
        } else {
            log!("Optional Trism menu sound unavailable; continuing without it");
        }
    }
    let Some((source, _buffer)) = env.framework_state.audio_toolbox.audio_services.trism_menu_sound
    else {
        return;
    };
    let (_, context) =
        State::get_with_context(&mut env.framework_state, &mut env.openal_manager);
    unsafe {
        context.SourcePlay(source);
        if context.GetError() == 0 {
            crate::diagnostics::note("trism-menu-sound", format_args!("played menu_press.wav"));
        }
    }
}

fn AudioServicesCreateSystemSoundID(
    env: &mut Environment,
    file: CFURLRef,
    out_system_sound_id: MutPtr<SystemSoundID>,
) -> OSStatus {
    let path = to_rust_path(env, file);
    let Ok(mut audio_file) = audio::AudioFile::open_for_reading(&path, &env.fs) else {
        log!(
            "Warning: Failed to open audio file {:?} for AudioServicesCreateSystemSoundID()",
            path
        );
        return kAudioServicesSystemSoundUnspecifiedError;
    };

    let mut data = vec![0; audio_file.byte_count().try_into().unwrap()];
    let format =
        AudioStreamBasicDescription::from_audio_description(audio_file.audio_description());
    let size = audio_file.read_bytes(0, data.as_mut_slice()).unwrap();
    let tmp = env.mem.alloc(size as GuestUSize);
    env.mem
        .bytes_at_mut(tmp.cast(), size as GuestUSize)
        .copy_from_slice(data.as_slice());
    let (al_format, al_frequency, data) =
        decode_buffer(&env.mem, &format, tmp.cast(), size as GuestUSize);
    env.mem.free(tmp.cast());

    let (state, context) =
        State::get_with_context(&mut env.framework_state, &mut env.openal_manager);

    // TODO: This should only support linear pcm and ima4, but also supports
    // mp3 here since AudioFile supports it. We also aren't checking for length.
    let mut al_source = 0;
    unsafe {
        context.GenSources(1, &mut al_source);
        assert!(context.GetError() == 0);
    }

    let mut al_buffer = 0;
    unsafe {
        context.GenBuffers(1, &mut al_buffer);
        context.BufferData(
            al_buffer,
            al_format,
            data.as_ptr() as *const ALvoid,
            data.len().try_into().unwrap(),
            al_frequency,
        );
        context.Sourcei(al_source, al::AL_BUFFER, al_buffer.try_into().unwrap());
        // AudioServices plays UI sounds, not positional sound sources.
        // Set these per source rather than changing the whole AL context.
        const AL_SOURCE_RELATIVE: ALenum = 0x0202;
        const AL_ROLLOFF_FACTOR: ALenum = 0x1021;
        context.Sourcei(al_source, AL_SOURCE_RELATIVE, 1);
        context.Sourcef(al_source, AL_ROLLOFF_FACTOR, 0.0);
        assert!(context.GetError() == 0);
    }
    let sys_data = SystemSoundData {
        al_source,
        al_buffer,
        completion: None,
        awaiting_completion: false,
    };
    state.sounds.insert(state.data_top, sys_data);
    env.mem.write(out_system_sound_id, state.data_top);
    crate::diagnostics::count("system_sound_create");
    crate::diagnostics::note("system-sound-create", format_args!(
        "id={:#x} file={:?} format={:#x} rate={} pcm_bytes={}",
        state.data_top, path, al_format, al_frequency, data.len()
    ));
    state.data_top = state.data_top.checked_add(1).unwrap();
    0
}

fn AudioServicesGetProperty(
    _env: &mut Environment,
    in_property_id: AudioServicesPropertyID,
    _in_specifier_size: u32,
    _in_specifier: crate::mem::ConstVoidPtr,
    _io_property_data_size: MutPtr<u32>,
    _out_property_data: MutVoidPtr,
) -> OSStatus {
    // Crash Bandicoot Nitro Kart 3D tries to use this property ID, which does
    // not seem to be documented anywhere? Assuming this is a bug.
    if in_property_id == 0xfff {
        kAudioServicesUnsupportedPropertyError
    } else {
        unimplemented!();
    }
}

fn AudioServicesPlaySystemSound(env: &mut Environment, sys_sound_id: SystemSoundID) {
    crate::diagnostics::count("system_sound_play");
    crate::diagnostics::note("system-sound-play", format_args!("id={sys_sound_id:#x}"));
    if sys_sound_id == kSystemSoundID_Vibrate {
        // The guest supplies no duration. Approximate a classic iPhone pulse.
        let result = if !env.options.vibration {
            "disabled"
        } else if env.window.is_none() {
            "headless"
        } else {
            env.on_parent_stack_in_coroutine(|window, _| window.vibrate(400))
        };
        log!("System vibration: {result}");
    } else {
        let (state, context) =
            State::get_with_context(&mut env.framework_state, &mut env.openal_manager);

        if let Some(SystemSoundData {
            al_source,
            al_buffer: _,
            completion,
            awaiting_completion,
        }) = state.sounds.get_mut(&sys_sound_id)
        {
            unsafe {
                let al_source = *al_source;
                context.SourcePlay(al_source);
                assert!(context.GetError() == 0);
                let mut al_state: i32 = 0;
                context.GetSourcei(al_source, al::AL_SOURCE_STATE, &mut al_state as *mut i32);
                assert!(context.GetError() == 0);
                crate::diagnostics::note("system-sound-state", format_args!(
                    "id={sys_sound_id:#x} source={al_source} state={al_state:#x}"
                ));
                assert!(
                    al_state == al::AL_PLAYING,
                    "Expected AL_PLAYING after SourcePlay, got {:#x}",
                    al_state
                );
            }
            *awaiting_completion = completion.is_some();
        } else {
            panic!(
                "Incorrect/unsupported system sound {:x} played!",
                sys_sound_id
            );
        }
    }
    // TODO: implement other system sounds
}

fn AudioServicesDisposeSystemSoundID(
    env: &mut Environment,
    sys_sound_id: SystemSoundID,
) -> OSStatus {
    let (state, context) =
        State::get_with_context(&mut env.framework_state, &mut env.openal_manager);

    if let Some(SystemSoundData {
        al_source,
        al_buffer,
        ..
    }) = state.sounds.remove(&sys_sound_id)
    {
        unsafe {
            context.SourceStop(al_source);
            context.DeleteSources(1, &al_source as *const ALuint);
            context.DeleteBuffers(1, &al_buffer as *const ALuint);
            assert!(context.GetError() == 0);
        }
        0
    } else {
        // This is also true of kSystemSoundID_Vibrate.
        log!("Tried to dispose of invalid system sound {}!", sys_sound_id);
        kAudioServicesSystemSoundUnspecifiedError
    }
}

fn AudioServicesAddSystemSoundCompletion(
    env: &mut Environment,
    sound: SystemSoundID,
    run_loop: CFRunLoopRef,
    mode: CFStringRef,
    callback: GuestFunction,
    client_data: MutVoidPtr,
) -> OSStatus {
    // The main default/common run loop is supported. Do not silently schedule
    // callbacks on the wrong thread for an explicitly different run loop.
    if callback.addr_with_thumb_bit() == 0
        || (!run_loop.is_null() && run_loop != CFRunLoopGetMain(env))
    {
        return kAudioServicesSystemSoundUnspecifiedError;
    }
    if !mode.is_null() {
        let mode = ns_string::to_rust_string(env, mode);
        if mode != kCFRunLoopDefaultMode && mode != kCFRunLoopCommonModes {
            return kAudioServicesSystemSoundUnspecifiedError;
        }
    }
    let Some(data) = env.framework_state.audio_toolbox.audio_services.sounds.get_mut(&sound) else {
        return kAudioServicesSystemSoundUnspecifiedError;
    };
    data.completion = Some(Completion { callback, client_data });
    crate::diagnostics::note("system-sound-completion-register", format_args!("id={sound:#x}"));
    0
}

fn AudioServicesRemoveSystemSoundCompletion(env: &mut Environment, sound: SystemSoundID) {
    if let Some(data) = env.framework_state.audio_toolbox.audio_services.sounds.get_mut(&sound) {
        data.completion = None;
        data.awaiting_completion = false;
    }
}

/// Poll only registered, playing sounds from the main guest run loop.
/// Call guest code after releasing all OpenAL/state borrows; a callback may
/// remove itself, dispose the sound, or start another playback.
pub(crate) fn handle_completions(env: &mut Environment) -> Option<Instant> {
    let ids: Vec<_> = env.framework_state.audio_toolbox.audio_services.sounds.iter()
        .filter_map(|(&id, sound)| sound.awaiting_completion.then_some(id))
        .collect();
    if ids.is_empty() {
        return None;
    }
    for id in ids {
        let completed = {
            let (state, context) = State::get_with_context(
                &mut env.framework_state, &mut env.openal_manager,
            );
            let Some(data) = state.sounds.get_mut(&id) else {
                continue;
            };
            if !data.awaiting_completion {
                continue;
            }
            let mut status = 0i32;
            unsafe { context.GetSourcei(data.al_source, al::AL_SOURCE_STATE, &mut status); }
            if status != al::AL_STOPPED {
                None
            } else {
                data.awaiting_completion = false;
                data.completion
            }
        };
        if let Some(completion) = completed {
            crate::diagnostics::note("system-sound-completion", format_args!("id={id:#x}"));
            let (): () = completion.callback.call_from_host(env, (id, completion.client_data));
        }
    }
    env.framework_state.audio_toolbox.audio_services.sounds.values()
        .any(|data| data.awaiting_completion)
        .then(|| Instant::now() + Duration::from_millis(10))
}

pub const FUNCTIONS: FunctionExports = &[
    export_c_func!(AudioServicesCreateSystemSoundID(_, _)),
    export_c_func!(AudioServicesGetProperty(_, _, _, _, _)),
    export_c_func!(AudioServicesPlaySystemSound(_)),
    export_c_func!(AudioServicesDisposeSystemSoundID(_)),
    export_c_func!(AudioServicesAddSystemSoundCompletion(_, _, _, _, _)),
    export_c_func!(AudioServicesRemoveSystemSoundCompletion(_)),
];
