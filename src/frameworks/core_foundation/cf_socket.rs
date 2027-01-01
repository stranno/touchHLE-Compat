/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! IPv4 accept sockets for the opt-in LAN transport.
use crate::abi::{CallFromHost, GuestFunction};
use crate::dyld::{export_c_func, ConstantExports, FunctionExports, HostConstant};
use crate::frameworks::foundation::{ns_data, ns_net_service_browser as lan};
use crate::mem::{MutPtr, MutVoidPtr};
use crate::objc::{id, msg_class, nil, retain};
use crate::Environment;
use std::net::{SocketAddr, TcpListener};

pub(crate) struct Server {
    socket: id,
    callback: GuestFunction,
    info: MutVoidPtr,
    listener: Option<TcpListener>,
    scheduled: bool,
}
// Guest-only handles. No native descriptor crosses the emulator boundary.
// The accepted handle is valid only during the guest accept callback.
const LISTENER: i32 = 0x7100;
const ACCEPTED: i32 = 0x7101;
fn CFSocketCreate(
    env: &mut Environment,
    _allocator: id,
    family: i32,
    kind: i32,
    protocol: i32,
    flags: u32,
    callback: GuestFunction,
    context: MutPtr<MutVoidPtr>,
) -> id {
    if !lan::enabled(env)
        || (family, kind, protocol, flags) != (2, 1, 6, 2)
        || context.is_null()
        || lan::state(env).server.is_some()
    {
        return nil;
    }
    let info = env.mem.read(context + 1);
    let socket = msg_class![env; NSObject new];
    lan::state(env).server = Some(Server {
        socket,
        callback,
        info,
        listener: None,
        scheduled: false,
    });
    socket
}
fn CFSocketGetNative(_env: &mut Environment, _socket: id) -> i32 {
    LISTENER
}
fn CFSocketSetAddress(env: &mut Environment, socket: id, address: id) -> i32 {
    let bytes = ns_data::to_rust_slice(env, address);
    if bytes.len() != 16 || bytes[1] != 2 || bytes[2..8] != [0; 6] {
        log!("Unsupported LAN bind {bytes:?}");
        return -1;
    }
    let Some(s) = lan::state(env)
        .server
        .as_mut()
        .filter(|s| s.socket == socket)
    else {
        return -1;
    };
    match TcpListener::bind(("0.0.0.0", lan::TCP_PORT)) {
        Ok(l) if l.set_nonblocking(true).is_ok() => {
            s.listener = Some(l);
            0
        }
        result => {
            lan::state(env).server = None;
            log!("LAN listener failed: {result:?}");
            -1
        }
    }
}
fn sockaddr(addr: SocketAddr) -> [u8; 16] {
    let mut b = [0; 16];
    b[0] = 16;
    b[1] = 2;
    b[2..4].copy_from_slice(&addr.port().to_be_bytes());
    if let SocketAddr::V4(a) = addr {
        b[4..8].copy_from_slice(&a.ip().octets())
    }
    b
}
fn CFSocketCopyAddress(env: &mut Environment, socket: id) -> id {
    let Some(addr) = lan::state(env)
        .server
        .as_ref()
        .filter(|s| s.socket == socket)
        .and_then(|s| s.listener.as_ref()?.local_addr().ok())
    else {
        return nil;
    };
    let ptr = env.mem.alloc(16);
    env.mem
        .bytes_at_mut(ptr.cast(), 16)
        .copy_from_slice(&sockaddr(addr));
    let bytes = ptr.cast_const();
    let data = msg_class![env; NSData dataWithBytes:bytes length:16u32];
    env.mem.free(ptr);
    retain(env, data)
}
fn CFSocketCreateRunLoopSource(
    env: &mut Environment,
    _allocator: id,
    socket: id,
    _order: i32,
) -> id {
    retain(env, socket)
}
fn CFRunLoopAddSource(env: &mut Environment, _run_loop: id, source: id, _mode: id) {
    if let Some(s) = lan::state(env)
        .server
        .as_mut()
        .filter(|s| s.socket == source)
    {
        s.scheduled = true;
    }
}
fn CFSocketInvalidate(env: &mut Environment, socket: id) {
    if lan::state(env)
        .server
        .as_ref()
        .is_some_and(|s| s.socket == socket)
    {
        lan::state(env).server = None;
    }
}
pub(crate) fn accept(env: &mut Environment) {
    let Some(s) = lan::state(env).server.as_ref().filter(|s| s.scheduled) else {
        return;
    };
    let Some((stream, peer)) = s.listener.as_ref().and_then(|l| l.accept().ok()) else {
        return;
    };
    let (socket, callback, info) = (s.socket, s.callback, s.info);
    if !lan::requested(env, peer.ip()) {
        return;
    }
    log!("LAN accepted TCP connection");
    lan::state(env).accepted = Some(stream);
    let fd = env.mem.alloc_and_write(ACCEPTED);
    let (): () = callback.call_from_host(env, (socket, 2u32, nil, fd, info));
    env.mem.free(fd.cast());
    lan::state(env).accepted = None;
}
fn getpeername(env: &mut Environment, fd: i32, buf: MutPtr<u8>, len: MutPtr<u32>) -> i32 {
    if fd != ACCEPTED || env.mem.read(len) < 16 {
        return -1;
    }
    let Some(addr) = lan::state(env)
        .accepted
        .as_ref()
        .and_then(|s| s.peer_addr().ok())
    else {
        return -1;
    };
    env.mem
        .bytes_at_mut(buf, 16)
        .copy_from_slice(&sockaddr(addr));
    env.mem.write(len, 16);
    0
}
fn CFStreamCreatePairWithSocket(
    env: &mut Environment,
    _alloc: id,
    fd: i32,
    input: MutPtr<id>,
    output: MutPtr<id>,
) {
    if fd == ACCEPTED {
        if let Some(stream) = lan::state(env).accepted.take() {
            lan::pair(env, stream, input, output, false);
        }
    }
}
fn CFWriteStreamSetProperty(env: &mut Environment, stream: id, key: id, _value: id) -> bool {
    // The pair owns its cloned socket handles and drops both on close.
    stream != nil
        && key != nil
        && lan::enabled(env)
        && crate::frameworks::foundation::ns_string::to_rust_string(env, key)
            == "kCFStreamPropertyShouldCloseNativeSocket"
}
pub const CONSTANTS: ConstantExports = &[(
    "_kCFStreamPropertyShouldCloseNativeSocket",
    HostConstant::NSString("kCFStreamPropertyShouldCloseNativeSocket"),
)];
pub const FUNCTIONS: FunctionExports = &[
    export_c_func!(CFSocketCreate(_, _, _, _, _, _, _)),
    export_c_func!(CFSocketGetNative(_)),
    export_c_func!(CFSocketSetAddress(_, _)),
    export_c_func!(CFSocketCopyAddress(_)),
    export_c_func!(CFSocketCreateRunLoopSource(_, _, _)),
    export_c_func!(CFRunLoopAddSource(_, _, _)),
    export_c_func!(CFSocketInvalidate(_)),
    export_c_func!(getpeername(_, _, _)),
    export_c_func!(CFStreamCreatePairWithSocket(_, _, _, _)),
    export_c_func!(CFWriteStreamSetProperty(_, _, _)),
];
