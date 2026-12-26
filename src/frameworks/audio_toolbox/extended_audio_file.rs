/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `ExtendedAudioFile.h` (Extended Audio File Services)
//!
//! Wraps Audio File Services with support for identical PCM formats and
//! unsigned 8-bit to signed 16-bit PCM conversion.

use super::audio_file::{
    kAudioFileBadPropertySizeError, kAudioFilePropertyDataFormat, kAudioFileReadPermission,
    property_size, AudioFileClose, AudioFileGetProperty, AudioFileID, AudioFileOpenURL,
};
use super::audio_queue::is_supported_audio_format;
use super::audio_unit::AudioBufferList;
use crate::dyld::{export_c_func, FunctionExports};
use crate::frameworks::carbon_core::OSStatus;
use crate::frameworks::core_audio_types::{
    debug_fourcc, fourcc, kAudioFormatLinearPCM, kAudioFormatFlagIsPacked,
    kAudioFormatFlagIsSignedInteger, AudioStreamBasicDescription,
};
use crate::frameworks::core_foundation::cf_url::CFURLRef;
use crate::frameworks::foundation::ns_url::to_rust_path;
use crate::mem::{guest_size_of, ConstPtr, ConstVoidPtr, MutPtr, MutVoidPtr, SafeRead};
use crate::Environment;
use std::collections::HashMap;

#[derive(Default)]
pub struct State {
    pub extended_audio_files: HashMap<ExtAudioFileRef, ExtAudioFileHostObject>,
}
impl State {
    pub fn get(framework_state: &mut crate::frameworks::State) -> &mut Self {
        &mut framework_state.audio_toolbox.extended_audio_file
    }
}

pub struct ExtAudioFileHostObject {
    guest_audio_file: AudioFileID,
    file_data_format: AudioStreamBasicDescription,
    client_data_format: Option<AudioStreamBasicDescription>,
    expand_u8: bool,
    current_bytes_read: i64,
}

#[repr(C, packed)]
pub struct OpaqueExtAudioFile {
    _filler: u8,
}
unsafe impl SafeRead for OpaqueExtAudioFile {}

type ExtAudioFileRef = MutPtr<OpaqueExtAudioFile>;

/// Usually a FourCC.
type ExtAudioFilePropertyID = u32;
const kExtAudioFileProperty_FileDataFormat: ExtAudioFilePropertyID = fourcc(b"ffmt");
const kExtAudioFileProperty_ClientDataFormat: ExtAudioFilePropertyID = fourcc(b"cfmt");
const INVALID_FORMAT: OSStatus = fourcc(b"fmt?") as OSStatus;
const READ_ERROR: OSStatus = fourcc(b"wht?") as OSStatus;

/// Only packed unsigned 8-bit to signed little-endian 16-bit PCM at the
/// same sample rate and channel count is supported by this conversion.
fn can_expand_u8(file: AudioStreamBasicDescription, client: AudioStreamBasicDescription) -> bool {
    if file.format_id != kAudioFormatLinearPCM
        || file.format_flags != kAudioFormatFlagIsPacked
        || file.bits_per_channel != 8
        || file.frames_per_packet != 1
        || !matches!(file.channels_per_frame, 1 | 2)
        || file.bytes_per_frame != file.channels_per_frame
        || file.bytes_per_packet != file.bytes_per_frame
    {
        return false;
    }
    let mut expected = file;
    expected.format_flags |= kAudioFormatFlagIsSignedInteger;
    expected.bits_per_channel = 16;
    expected.bytes_per_frame *= 2;
    expected.bytes_per_packet *= 2;
    expected == client
}

fn ExtAudioFileOpenURL(
    env: &mut Environment,
    in_url: CFURLRef,
    out_ext_audio_file: MutPtr<ExtAudioFileRef>,
) -> OSStatus {
    return_if_null!(in_url);

    let path = to_rust_path(env, in_url);
    log_dbg!(
        "ExtAudioFileOpenURL({:?} '{:?}', {:?})",
        in_url,
        path,
        out_ext_audio_file
    );

    let audio_file_ptr: MutPtr<AudioFileID> = env.mem.alloc(guest_size_of::<AudioFileID>()).cast();
    let res = AudioFileOpenURL(env, in_url, kAudioFileReadPermission, 0, audio_file_ptr);
    if res != 0 {
        env.mem.free(audio_file_ptr.cast());
        log!(
            "ExtAudioFileOpenURL({:?} '{:?}', {:?}) failed, error: {:?}",
            in_url,
            path,
            out_ext_audio_file,
            res
        );
        return res;
    }

    let guest_audio_file = env.mem.read(audio_file_ptr);
    env.mem.free(audio_file_ptr.cast());
    let file_data_format = AudioStreamBasicDescription::from_audio_description(
        super::audio_file::State::get(&mut env.framework_state)
            .audio_files[&guest_audio_file].audio_file.audio_description(),
    );
    let host_object = ExtAudioFileHostObject {
        guest_audio_file,
        file_data_format,
        client_data_format: None,
        expand_u8: false,
        current_bytes_read: 0,
    };

    let guest_extended_audio_file = env.mem.alloc_and_write(OpaqueExtAudioFile { _filler: 0 });
    State::get(&mut env.framework_state)
        .extended_audio_files
        .insert(guest_extended_audio_file, host_object);

    env.mem.write(out_ext_audio_file, guest_extended_audio_file);

    0 // success
}

fn ExtAudioFileGetProperty(
    env: &mut Environment,
    in_ext_audio_file: ExtAudioFileRef,
    in_property_id: ExtAudioFilePropertyID,
    io_property_data_size: MutPtr<u32>,
    out_property_data: MutVoidPtr,
) -> OSStatus {
    return_if_null!(in_ext_audio_file);

    let audio_file_property_id = match in_property_id {
        kExtAudioFileProperty_FileDataFormat => kAudioFilePropertyDataFormat,
        _ => unimplemented!(
            "Unimplemented property ID: {}",
            debug_fourcc(in_property_id)
        ),
    };

    let required_size = property_size(audio_file_property_id);
    if env.mem.read(io_property_data_size) != required_size {
        log!("Warning: ExtAudioFileGetProperty() failed");
        return kAudioFileBadPropertySizeError;
    }

    let host_object = env
        .framework_state
        .audio_toolbox
        .extended_audio_file
        .extended_audio_files
        .get(&in_ext_audio_file)
        .unwrap();

    AudioFileGetProperty(
        env,
        host_object.guest_audio_file,
        audio_file_property_id,
        io_property_data_size,
        out_property_data,
    )
}

fn ExtAudioFileSetProperty(
    env: &mut Environment,
    in_ext_audio_file: ExtAudioFileRef,
    in_property_id: ExtAudioFilePropertyID,
    in_property_data_size: u32,
    in_property_data: ConstVoidPtr,
) -> OSStatus {
    return_if_null!(in_ext_audio_file);

    assert_eq!(in_property_id, kExtAudioFileProperty_ClientDataFormat);
    assert_eq!(
        in_property_data_size,
        guest_size_of::<AudioStreamBasicDescription>()
    );

    let audio_desc_ptr: ConstPtr<AudioStreamBasicDescription> = in_property_data.cast();
    let client_audio_desc = env.mem.read(audio_desc_ptr);
    log_dbg!("ExtAudioFileSetProperty {:?}", client_audio_desc);
    if client_audio_desc.format_id != kAudioFormatLinearPCM
        || !is_supported_audio_format(&client_audio_desc)
    {
        return INVALID_FORMAT;
    }

    let host_object = State::get(&mut env.framework_state)
        .extended_audio_files
        .get_mut(&in_ext_audio_file)
        .unwrap();
    let file = host_object.file_data_format;
    let expand_u8 = can_expand_u8(file, client_audio_desc);
    if file != client_audio_desc && !expand_u8 {
        log!("Unsupported ExtAudioFile conversion: {:?} -> {:?}", file, client_audio_desc);
        return INVALID_FORMAT;
    }
    host_object.client_data_format = Some(client_audio_desc);
    host_object.expand_u8 = expand_u8;
    if expand_u8 {
        log_dbg!("ExtAudioFile: expanding unsigned PCM8 to signed PCM16");
        if crate::diagnostics::enabled() {
            crate::diagnostics::note("audio-conversion", format_args!("PCM_U8 -> PCM_S16LE; same rate/channels"));
        }
    }

    0 // success
}

fn ExtAudioFileRead(
    env: &mut Environment,
    in_ext_audio_file: ExtAudioFileRef,
    io_number_frames: MutPtr<u32>,
    io_data: MutPtr<AudioBufferList<1>>,
) -> OSStatus {
    return_if_null!(in_ext_audio_file);

    let mut audio_buffer_list = env.mem.read(io_data);
    let num_buffers = audio_buffer_list.number_buffers;
    assert_eq!(num_buffers, 1);

    let host_object = env
        .framework_state
        .audio_toolbox
        .extended_audio_file
        .extended_audio_files
        .get(&in_ext_audio_file)
        .unwrap();

    let client = host_object.client_data_format.unwrap_or(host_object.file_data_format);
    let source_bytes_per_frame = host_object.file_data_format.bytes_per_frame;
    let client_bytes_per_frame = client.bytes_per_frame;
    let expand_u8 = host_object.expand_u8;
    let file_id = host_object.guest_audio_file;
    let offset = host_object.current_bytes_read as u64;
    audio_buffer_list.buffers[0].number_channels = client.channels_per_frame;
    let capacity = audio_buffer_list.buffers[0].data_byte_size;
    let destination = audio_buffer_list.buffers[0].data;

    if source_bytes_per_frame == 0 || client_bytes_per_frame == 0 {
        return INVALID_FORMAT;
    }
    // Never exceed the caller's buffer capacity; read only complete frames.
    let requested = env.mem.read(io_number_frames).min(capacity / client_bytes_per_frame);
    let audio_file = &mut super::audio_file::State::get(&mut env.framework_state)
        .audio_files.get_mut(&file_id).unwrap().audio_file;
    let available = audio_file.byte_count().saturating_sub(offset) / u64::from(source_bytes_per_frame);
    let frames = u64::from(requested).min(available) as u32;
    let source_bytes = frames * source_bytes_per_frame;
    let client_bytes = frames * client_bytes_per_frame;

    let read_frames = if frames == 0 {
        0
    } else {
        // For widening conversions the input fits in the front half of the
        // destination. Expand backwards so unread source bytes are preserved.
        let output = env.mem.bytes_at_mut(destination.cast(), client_bytes);
        let got = match audio_file.read_bytes(offset, &mut output[..source_bytes as usize]) {
            Ok(got) => got,
            Err(()) => return READ_ERROR,
        };
        let complete_frames = got / source_bytes_per_frame as usize;
        if expand_u8 {
            crate::audio::pcm_conversion::expand_u8_to_s16le(
                output, complete_frames * source_bytes_per_frame as usize,
            );
        }
        complete_frames as u32
    };
    env.mem.write(io_number_frames, read_frames);
    audio_buffer_list.buffers[0].data_byte_size = read_frames * client_bytes_per_frame;

    let host_object = State::get(&mut env.framework_state)
        .extended_audio_files.get_mut(&in_ext_audio_file).unwrap();
    // Offset is measured in file bytes, not in the expanded client bytes.
    host_object.current_bytes_read += i64::from(read_frames * source_bytes_per_frame);
    env.mem.write(io_data, audio_buffer_list);

    0 // success
}

fn ExtAudioFileDispose(env: &mut Environment, in_ext_audio_file: ExtAudioFileRef) -> OSStatus {
    return_if_null!(in_ext_audio_file);

    let host_object = env
        .framework_state
        .audio_toolbox
        .extended_audio_file
        .extended_audio_files
        .get(&in_ext_audio_file)
        .unwrap();

    let res = AudioFileClose(env, host_object.guest_audio_file);
    assert_eq!(res, 0); // success

    let _host_object = env
        .framework_state
        .audio_toolbox
        .extended_audio_file
        .extended_audio_files
        .remove(&in_ext_audio_file)
        .unwrap();
    env.mem.free(in_ext_audio_file.cast());

    0 // success
}

pub const FUNCTIONS: FunctionExports = &[
    export_c_func!(ExtAudioFileOpenURL(_, _)),
    export_c_func!(ExtAudioFileGetProperty(_, _, _, _)),
    export_c_func!(ExtAudioFileSetProperty(_, _, _, _)),
    export_c_func!(ExtAudioFileRead(_, _, _)),
    export_c_func!(ExtAudioFileDispose(_)),
];
