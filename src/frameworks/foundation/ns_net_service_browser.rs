/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Local discovery for matching touchHLE instances. Disabled by default.
use super::ns_string;
use crate::frameworks::core_foundation::cf_socket;
use crate::mem::{ConstPtr, MutPtr};
use crate::objc::{
    autorelease, id, msg, nil, objc_classes, release, retain, ClassExports, HostObject, NSZonePtr,
};
use crate::Environment;
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

pub(crate) const TCP_PORT: u16 = 45822;
const PORT: u16 = 45821;
#[derive(Default)]
pub(crate) struct State {
    pub server: Option<cf_socket::Server>,
    pub accepted: Option<TcpStream>,
    // Only accept connections from recent matching discovery queries.
    queries: Vec<(IpAddr, Instant)>,
    player: id,
    browser: id,
    publisher: id,
    streams: Vec<id>,
    busy: bool,
}
pub(crate) fn state(env: &mut Environment) -> &mut State {
    &mut env.framework_state.foundation.lan
}
pub(crate) fn enabled(env: &Environment) -> bool {
    (env.options.network_access || env.options.moonlight_lan.is_some())
        && env.bundle.bundle_identifier() == "com.midnightmartian.moonlightmahjong"
        && matches!(env.bundle.bundle_version(), "1.3" | "2.0.1")
}
// All emulated phones normally have the same UIDevice name. Moonlight
// keys the peer list by name. Do not expose the real device hostname.
pub(crate) fn player(env: &mut Environment) -> id {
    if state(env).player == nil {
        let name = env.options.moonlight_name.clone().unwrap_or_else(|| {
            let time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            format!(
                "Player{:04X}",
                (time.subsec_nanos() ^ std::process::id()) as u16
            )
        });
        let name = ns_string::from_rust_string(env, name);
        state(env).player = name;
    }
    state(env).player
}

// Moonlight saves UIDevice.name even during offline play. Loading that save
// bypasses UIDevice entirely, so peers can both claim to be "iPhone".
pub(super) fn restore_player(env: &mut Environment, root: &mut plist::Value) {
    if !enabled(env) {
        return;
    }
    let alias = player(env);
    let name = ns_string::to_rust_string(env, alias);
    if update_identity(root, &name, env.options.moonlight_name.is_some()) {
        log!("LAN applied player alias to saved Moonlight identity");
    }
}

fn update_identity(root: &mut plist::Value, alias: &str, explicit: bool) -> bool {
    use plist::Value;
    let Some(save) = root.as_dictionary_mut() else {
        return false;
    };
    let Some(old) = save.get("networkPlayerName").and_then(Value::as_string) else {
        return false;
    };
    // Refresh generated names too, including when a save was copied.
    let generated = old
        .strip_prefix("Player")
        .is_some_and(|s| s.len() == 4 && s.bytes().all(|b| b.is_ascii_hexdigit()));
    if !explicit && !generated && old != "iPhone" && !old.is_empty() {
        return false;
    }
    let Some(local) = save.get_mut("myPlayer").and_then(Value::as_dictionary_mut) else {
        return false;
    };
    if !matches!(local.get("name"), Some(Value::String(_))) {
        return false;
    }
    local.insert("name".into(), Value::String(alias.into()));
    save.insert("networkPlayerName".into(), Value::String(alias.into()));
    true
}

fn allowed(env: &Environment, ip: IpAddr) -> bool {
    let IpAddr::V4(a) = ip else { return false };
    (a.is_private() || a.is_loopback() || a.is_link_local())
        && env
            .options
            .moonlight_lan
            .is_none_or(|target| target == Ipv4Addr::BROADCAST || target == a)
}

pub(crate) fn requested(env: &mut Environment, ip: IpAddr) -> bool {
    state(env).publisher != nil
        && state(env)
            .queries
            .iter()
            .any(|(a, t)| *a == ip && t.elapsed() < Duration::from_secs(12))
}

#[derive(Default)]
struct Browser {
    delegate: id,
    udp: Option<UdpSocket>,
    last: Option<Instant>,
    kind: String,
    peers: Vec<(Ipv4Addr, id, Instant)>,
}
impl HostObject for Browser {}
#[derive(Default)]
struct Service {
    delegate: id,
    name: id,
    kind: String,
    ip: Option<Ipv4Addr>,
    udp: Option<UdpSocket>,
    published: bool,
}
impl HostObject for Service {}
fn string(env: &mut Environment, s: id) -> String {
    if s == nil {
        String::new()
    } else {
        ns_string::to_rust_string(env, s).into_owned()
    }
}
fn stop(env: &mut Environment, this: id) {
    if state(env).browser == this {
        state(env).browser = nil
    }
    let b = env.objc.borrow_mut::<Browser>(this);
    b.udp = None;
    for (_, s, _) in std::mem::take(&mut b.peers) {
        release(env, s);
    }
}
pub const CLASSES: ClassExports = objc_classes! {
(env,this,_cmd);
@implementation _touchHLE_LANStream: NSStream
- (())setDelegate:(id)value {
    env.objc.borrow_mut::<Channel>(this).delegate = value;
}
- (id)delegate {
    env.objc.borrow::<Channel>(this).delegate
}
- (())scheduleInRunLoop:(id)_loop forMode:(id)_mode {
    if !state(env).streams.contains(&this) {
        state(env).streams.push(this);
    }
}
- (())removeFromRunLoop:(id)_loop forMode:(id)_mode {
    unschedule(env, this);
}
- (())open {
    env.objc.borrow_mut::<Channel>(this).status = 2;
}
- (())close {
    unschedule(env, this);
    let c = env.objc.borrow_mut::<Channel>(this);
    c.status = 6;
    c.stream = None;
}
- (())dealloc {
    unschedule(env, this);
    env.objc.dealloc_object(this, &mut env.mem)
}
- (u32)streamStatus {
    env.objc.borrow::<Channel>(this).status
}
- (bool)hasSpaceAvailable {
    let c = env.objc.borrow::<Channel>(this);
    !c.input && c.status == 2
}
- (bool)hasBytesAvailable {
    let c = env.objc.borrow::<Channel>(this);
    c.input
        && c.stream
            .as_ref()
            .is_some_and(|s| matches!(s.peek(&mut [0]), Ok(1)))
}
- (i32)read:(MutPtr<u8>)buf maxLength:(u32)n {
    let c = env.objc.borrow_mut::<Channel>(this);
    let Some(s) = c.stream.as_mut() else {
        return -1;
    };
    if n == 0 {
        return 0;
    }
    let result = s.read(env.mem.bytes_at_mut(buf, n));
    transfer(c, result)
}
- (i32)write:(ConstPtr<u8>)buf maxLength:(u32)n {
    let c = env.objc.borrow_mut::<Channel>(this);
    let Some(s) = c.stream.as_mut() else {
        return -1;
    };
    if n == 0 {
        return 0;
    }
    let result = s.write(env.mem.bytes_at(buf, n));
    c.writable = true;
    transfer(c, result)
}
@end
@implementation NSNetServiceBrowser: NSObject
+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc
        .alloc_object(this, Box::<Browser>::default(), &mut env.mem)
}
- (id)delegate {
    env.objc.borrow::<Browser>(this).delegate
}
- (())setDelegate:(id)value {
    env.objc.borrow_mut::<Browser>(this).delegate = value;
}
- (())searchForServicesOfType:(id)kind inDomain:(id)_domain {
    if enabled(env) {
        stop(env, this);
        let kind = string(env, kind);
        log!("LAN browsing {kind}");
        if let Ok(udp) = UdpSocket::bind(("0.0.0.0", 0)) {
            if udp.set_nonblocking(true).is_ok() && udp.set_broadcast(true).is_ok() {
                let b = env.objc.borrow_mut::<Browser>(this);
                b.udp = Some(udp);
                b.last = None;
                b.kind = kind;
                state(env).browser = this;
            }
        }
    }
}
- (())stop {
    stop(env, this);
}
- (())dealloc {
    stop(env, this);
    env.objc.dealloc_object(this, &mut env.mem)
}
@end
@implementation NSNetService: NSObject
+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc
        .alloc_object(this, Box::<Service>::default(), &mut env.mem)
}
- (id)initWithDomain:(id)_domain type:(id)kind name:(id)name port:(i32)port {
    let kind = string(env, kind);
    let mut text = string(env, name);
    log!("LAN service {kind} port {port}");
    if text.is_empty() {
        let device = player(env);
        text = string(env, device);
    }
    let name = ns_string::from_rust_string(env, text);
    let s = env.objc.borrow_mut::<Service>(this);
    s.kind = kind;
    s.name = name;
    this
}
- (id)name {
    env.objc.borrow::<Service>(this).name
}
- (id)delegate {
    env.objc.borrow::<Service>(this).delegate
}
- (())setDelegate:(id)value {
    env.objc.borrow_mut::<Service>(this).delegate = value;
}
- (())scheduleInRunLoop:(id)_loop forMode:(id)_mode {}
- (())removeFromRunLoop:(id)_loop forMode:(id)_mode {}
- (())publish {
    if enabled(env) {
        match UdpSocket::bind(("0.0.0.0", PORT)) {
            Ok(u) if u.set_nonblocking(true).is_ok() => {
                let s = env.objc.borrow_mut::<Service>(this);
                s.udp = Some(u);
                s.published = false;
                state(env).queries.clear();
                state(env).publisher = this;
            }
            result => {
                log!("LAN discovery bind failed: {result:?}");
            }
        }
    }
}
- (())stop {
    if state(env).publisher == this {
        state(env).publisher = nil;
    }
    env.objc.borrow_mut::<Service>(this).udp = None;
}
- (())dealloc {
    if state(env).publisher == this {
        state(env).publisher = nil;
    }
    let name = env.objc.borrow::<Service>(this).name;
    release(env, name);
    env.objc.dealloc_object(this, &mut env.mem)
}
- (())resolveWithTimeout:(f64)_timeout {
    let delegate = env.objc.borrow::<Service>(this).delegate;
    () = msg![env;delegate netServiceDidResolveAddress:this];
}
- (bool)getInputStream:(MutPtr<id>)input outputStream:(MutPtr<id>)output {
    let Some(ip) = env.objc.borrow::<Service>(this).ip else {
        return false;
    };
    if let Ok(stream) =
        TcpStream::connect_timeout(&(ip, TCP_PORT).into(), Duration::from_millis(800))
    {
        log!("LAN TCP connected");
        pair(env, stream, input, output, true)
    } else {
        false
    }
}
@end
};
// Call guest delegates from the main run loop only. Callbacks can reenter
// the run loop or synchronously close and unschedule either stream.
pub(crate) fn poll(env: &mut Environment) {
    if state(env).busy {
        return;
    }
    state(env).busy = true;
    let p = state(env).publisher;
    if p != nil {
        let s = env.objc.borrow_mut::<Service>(p);
        if !s.published {
            s.published = true;
            let d = s.delegate;
            () = msg![env;d netServiceDidPublish:p];
        } else {
            respond(env, p);
        }
    }
    let b = state(env).browser;
    if b != nil {
        browse(env, b);
    }
    cf_socket::accept(env);
    pump(env);
    state(env).busy = false;
}
// A query is scoped to the guest version and requested service type.
// Only use the datagram source IP. Never accept an advertised endpoint.
fn query(env: &Environment, kind: &str) -> String {
    format!("touchHLE/1 {} {kind}", env.bundle.bundle_version())
}
fn respond(env: &mut Environment, p: id) {
    let s = env.objc.borrow::<Service>(p);
    let mut buf = [0; 512];
    let Some(u) = s.udp.as_ref() else { return };
    let Ok((n, peer)) = u.recv_from(&mut buf) else {
        return;
    };
    if !allowed(env, peer.ip()) {
        return;
    }
    let want = query(env, &s.kind);
    if &buf[..n] != want.as_bytes() {
        return;
    }
    let name = s.name;
    let text = string(env, name);
    let Some(u) = env.objc.borrow::<Service>(p).udp.as_ref() else {
        return;
    };
    if u.send_to(format!("{want}\n{text}").as_bytes(), peer)
        .is_ok()
    {
        let recent = &mut state(env).queries;
        recent.retain(|(ip, t)| *ip != peer.ip() && t.elapsed() < Duration::from_secs(12));
        if recent.len() < 32 {
            recent.push((peer.ip(), Instant::now()));
        }
    }
}
fn matching_name<'a>(data: &'a [u8], query: &str) -> Option<&'a str> {
    let name = std::str::from_utf8(data)
        .ok()?
        .strip_prefix(query)?
        .strip_prefix('\n')?;
    (!name.is_empty() && name.len() <= 63 && !name.chars().any(char::is_control)).then_some(name)
}
fn browse(env: &mut Environment, b: id) {
    let now = Instant::now();
    let target = env.options.moonlight_lan.unwrap_or(Ipv4Addr::BROADCAST);
    if state(env).publisher != nil {
        return;
    }
    let want = query(env, &env.objc.borrow::<Browser>(b).kind);
    let browser = env.objc.borrow_mut::<Browser>(b);
    let Some(u) = browser.udp.as_ref() else {
        return;
    };
    let d = browser.delegate;
    if browser
        .last
        .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
    {
        browser.last = Some(now);
        let _ = u.send_to(want.as_bytes(), (target, PORT));
    }
    if let Some(i) = browser
        .peers
        .iter()
        .position(|(_, _, t)| t.elapsed() > Duration::from_secs(5))
    {
        let (_, s, _) = browser.peers.remove(i);
        () = msg![env;d netServiceBrowser:b didRemoveService:s moreComing:false];
        release(env, s);
        return;
    }
    let mut buf = [0; 512];
    let Ok((n, peer)) = u.recv_from(&mut buf) else {
        return;
    };
    if peer.port() != PORT || !allowed(env, peer.ip()) {
        return;
    }
    let IpAddr::V4(ip) = peer.ip() else { return };
    let Some(name) = matching_name(&buf[..n], &want) else {
        return;
    };
    let browser = env.objc.borrow_mut::<Browser>(b);
    if let Some((_, _, t)) = browser.peers.iter_mut().find(|(a, _, _)| *a == ip) {
        *t = now;
        return;
    }
    if browser.peers.len() >= 16 {
        return;
    }
    let name = ns_string::from_rust_string(env, name.into());
    let class = env.objc.get_known_class("NSNetService", &mut env.mem);
    let s = env.objc.alloc_object(
        class,
        Box::new(Service {
            name,
            ip: Some(ip),
            ..Default::default()
        }),
        &mut env.mem,
    );
    env.objc.borrow_mut::<Browser>(b).peers.push((ip, s, now));
    log!("LAN discovered a matching host");
    () = msg![env;d netServiceBrowser:b didFindService:s moreComing:false];
}

struct Channel {
    stream: Option<TcpStream>,
    input: bool,
    delegate: id,
    status: u32,
    opened: bool,
    writable: bool,
}
impl HostObject for Channel {}
fn unschedule(env: &mut Environment, this: id) {
    state(env).streams.retain(|&s| s != this);
}
fn transfer(c: &mut Channel, result: std::io::Result<usize>) -> i32 {
    match result {
        Ok(n) => {
            log_dbg!("LAN {} {n} bytes", if c.input { "read" } else { "wrote" });
            n as i32
        }
        Err(e) if e.kind() == ErrorKind::WouldBlock => 0,
        Err(_) => {
            c.status = 7;
            -1
        }
    }
}
pub(crate) fn pair(
    env: &mut Environment,
    stream: TcpStream,
    input: MutPtr<id>,
    output: MutPtr<id>,
    auto: bool,
) -> bool {
    if input.is_null() || output.is_null() || stream.set_nonblocking(true).is_err() {
        return false;
    }
    let _ = stream.set_nodelay(true);
    let Ok(reader) = stream.try_clone() else {
        return false;
    };
    for (input, ptr, s) in [(true, input, reader), (false, output, stream)] {
        let class = env
            .objc
            .get_known_class("_touchHLE_LANStream", &mut env.mem);
        let ch = env.objc.alloc_object(
            class,
            Box::new(Channel {
                stream: Some(s),
                input,
                delegate: nil,
                status: 0,
                opened: false,
                writable: true,
            }),
            &mut env.mem,
        );
        if auto {
            autorelease(env, ch);
        }
        env.mem.write(ptr, ch);
    }
    true
}
// NSStream events: open, readable, writable, error, end. Re-arm writable
// after each write so an idle socket does not keep calling the delegate.
fn pump(env: &mut Environment) {
    for this in state(env).streams.clone() {
        if !state(env).streams.contains(&this) {
            continue;
        }
        let c = env.objc.borrow_mut::<Channel>(this);
        let d = c.delegate;
        if d == nil {
            continue;
        }
        let event = if c.status == 7 {
            8u32
        } else if c.status != 2 {
            continue;
        } else if !c.opened {
            c.opened = true;
            1
        } else if c.input {
            let Some(s) = c.stream.as_ref() else { continue };
            match s.peek(&mut [0]) {
                Ok(0) => {
                    c.status = 5;
                    16
                }
                Ok(_) => 2,
                Err(e) if e.kind() == ErrorKind::WouldBlock => continue,
                Err(_) => {
                    c.status = 7;
                    8
                }
            }
        } else if c.writable {
            c.writable = false;
            4
        } else {
            continue;
        };
        if event >= 8 {
            unschedule(env, this);
        }
        retain(env, this);
        () = msg![env;d stream:this handleEvent:event];
        release(env, this);
    }
}

// Scramble clients wait for a reset notification without resetting locally.
// Both hosts exclude the requester from that broadcast. Match the precise
// guest method and Thumb return site, leaving Puzzle and moves untouched.
#[inline]
pub(crate) fn check_reset_broadcast(env: &mut Environment, entry: u32, selector: crate::objc::SEL) {
    if !matches!(entry, 0x18b50 | 0x17350) {
        return;
    }
    if !state(env).busy || state(env).publisher == nil || !enabled(env) {
        return;
    }
    let lr = env.cpu.regs()[14];
    if is_scramble_reset(env.bundle.bundle_version(), entry, lr)
        && selector.as_str(&env.mem) == "broadcastMessageToRemoteClients:excludingClientName:"
    {
        // r3 is the second explicit argument to the Objective-C method.
        // Passing nil lets the game's own broadcaster include every client.
        env.cpu.regs_mut()[3] = 0;
        log!("LAN Scramble reset includes the requesting player");
    }
}

fn is_scramble_reset(version: &str, entry: u32, lr: u32) -> bool {
    matches!(
        (version, entry, lr),
        ("1.3", 0x18b50, 0x1a8dd) | ("2.0.1", 0x17350, 0x15e31)
    )
}

#[cfg(test)]
mod tests {
    use super::{is_scramble_reset, matching_name, update_identity};
    #[test]
    fn saved_identity_tracks_the_session_without_resetting_progress() {
        use plist::{Dictionary, Value};
        let mut local = Dictionary::new();
        local.insert("name".into(), Value::String("iPhone".into()));
        local.insert("wins".into(), Value::Integer(7.into()));
        let mut dict = Dictionary::new();
        dict.insert("networkPlayerName".into(), Value::String("iPhone".into()));
        let mut save = Value::Dictionary(dict);
        let incomplete = save.clone();
        assert!(!update_identity(&mut save, "PC", true));
        assert_eq!(save, incomplete);
        save.as_dictionary_mut()
            .unwrap()
            .insert("myPlayer".into(), Value::Dictionary(local));
        for (alias, explicit) in [("Player1234", false), ("PlayerBEEF", false), ("PC", true)] {
            assert!(update_identity(&mut save, alias, explicit));
            let d = save.as_dictionary().unwrap();
            assert_eq!(d["networkPlayerName"].as_string(), Some(alias));
            let p = d["myPlayer"].as_dictionary().unwrap();
            assert_eq!(p["name"].as_string(), Some(alias));
            assert_eq!(p["wins"].as_signed_integer(), Some(7));
        }
        assert!(!update_identity(&mut save, "Player0001", false));
    }

    #[test]
    fn only_scramble_resets_include_the_requester() {
        assert!(is_scramble_reset("1.3", 0x18b50, 0x1a8dd));
        assert!(is_scramble_reset("2.0.1", 0x17350, 0x15e31));
        // The Puzzle branch also broadcasts but deliberately excludes its sender.
        assert!(!is_scramble_reset("2.0.1", 0x17350, 0x15ecf));
        assert!(!is_scramble_reset("1.3", 0x18b50, 0x1a973));
        assert!(!is_scramble_reset("1.3", 0x17350, 0x15e31));
        assert!(!is_scramble_reset("2.0.1", 0x18b50, 0x15e31));
    }
    use crate::options::Options;

    #[test]
    fn ignore_other_versions_and_malformed_replies() {
        let q = "touchHLE/1 1.3 _moonlightmahjong._tcp.";
        assert_eq!(
            matching_name(format!("{q}\nWing").as_bytes(), q),
            Some("Wing")
        );
        for reply in ["touchHLE/1 2.0.1 _moonlightmahjong._tcp.\nWing", q, ""] {
            assert!(matching_name(reply.as_bytes(), q).is_none());
        }
        for suffix in ["\n", "\nA\nB", "\nA\0B", "X\nWing"] {
            assert!(matching_name(format!("{q}{suffix}").as_bytes(), q).is_none());
        }
    }

    #[test]
    fn local_options_do_not_enable_general_networking() {
        let mut options = Options::default();
        assert!(options.moonlight_lan.is_none());
        assert!(options.parse_argument("--moonlight-name=Wing").unwrap());
        assert!(options.moonlight_lan.is_none());
        assert!(options.parse_argument("--moonlight-name=bad/name").is_err());
        assert!(options.parse_argument("--moonlight-lan=8.8.8.8").is_err());
        assert!(options
            .parse_argument("--moonlight-lan=192.168.1.3")
            .unwrap());
        assert_eq!(options.moonlight_lan.unwrap().octets(), [192, 168, 1, 3]);
        assert!(!options.network_access);
    }
}
