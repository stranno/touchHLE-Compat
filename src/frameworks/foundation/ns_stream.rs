// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Synchronous file-backed Foundation streams. No run-loop scheduling.

use super::{ns_string, NSInteger, NSUInteger};
use crate::fs::{GuestFile, GuestOpenOptions, GuestPath};
use crate::mem::{ConstPtr, MutPtr};
use crate::objc::{autorelease, id, nil, objc_classes, ClassExports, HostObject};
use crate::Environment;
use std::io::{Read, Seek, Write};

enum Stream {
    Pending(String, GuestOpenOptions),
    Open(GuestFile),
    End,
    Closed,
    Error,
}
impl HostObject for Stream {}

fn create(env: &mut Environment, class: id, path: id, options: GuestOpenOptions) -> id {
    if path == nil {
        return nil;
    }
    let path = ns_string::to_rust_string(env, path).into_owned();
    let stream = env.objc.alloc_object(
        class,
        Box::new(Stream::Pending(path, options)),
        &mut env.mem,
    );
    autorelease(env, stream)
}

pub const CLASSES: ClassExports = objc_classes! {
(env, this, _cmd);

@implementation NSStream: NSObject
- (())open {
    let stream = env.objc.borrow_mut::<Stream>(this);
    if let Stream::Pending(path, options) = stream {
        let path = GuestPath::new(path);
        *stream = match env.fs.open_with_options(path, std::mem::replace(options, GuestOpenOptions::new())) {
            Ok(GuestFile::Directory) | Err(_) => Stream::Error,
            Ok(file) => Stream::Open(file),
        };
    }
}

- (())close {
    *env.objc.borrow_mut::<Stream>(this) = Stream::Closed;
}

- (NSUInteger)streamStatus {
    match env.objc.borrow::<Stream>(this) {
        Stream::Pending(..) => 0,
        Stream::Open(_) => 2,
        Stream::End => 5,
        Stream::Closed => 6,
        Stream::Error => 7,
    }
}
@end

@implementation NSInputStream: NSStream
+ (id)inputStreamWithFileAtPath:(id)path {
    let mut options = GuestOpenOptions::new();
    options.read();
    create(env, this, path, options)
}

- (bool)hasBytesAvailable {
    let stream = env.objc.borrow_mut::<Stream>(this);
    let Stream::Open(file) = stream else { return false; };
    match (file.stream_position(), file.stream_len()) {
        (Ok(pos), Ok(len)) => pos < len,
        _ => false,
    }
}

- (NSInteger)read:(MutPtr<u8>)buffer maxLength:(NSUInteger)length {
    let stream = env.objc.borrow_mut::<Stream>(this);
    if matches!(stream, Stream::End) { return 0; }
    let Stream::Open(file) = stream else { return -1; };
    if length == 0 { return 0; }
    match file.read(env.mem.bytes_at_mut(buffer, length.min(i32::MAX as u32))) {
        Ok(0) => { *stream = Stream::End; 0 }
        Ok(n) => n as NSInteger,
        Err(_) => { *stream = Stream::Error; -1 }
    }
}
@end

@implementation NSOutputStream: NSStream
+ (id)outputStreamToFileAtPath:(id)path append:(bool)append {
    let mut options = GuestOpenOptions::new();
    options.create();
    if append { options.append(); } else { options.write().truncate(); }
    create(env, this, path, options)
}

- (bool)hasSpaceAvailable {
    matches!(env.objc.borrow::<Stream>(this), Stream::Open(_))
}

- (NSInteger)write:(ConstPtr<u8>)buffer maxLength:(NSUInteger)length {
    let stream = env.objc.borrow_mut::<Stream>(this);
    let Stream::Open(file) = stream else { return -1; };
    if length == 0 { return 0; }
    match file.write(env.mem.bytes_at(buffer, length.min(i32::MAX as u32))) {
        Ok(n) => n as NSInteger,
        Err(_) => { *stream = Stream::Error; -1 }
    }
}
@end
};
