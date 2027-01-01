/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `MPMoviePlayerController` etc.

use crate::dyld::{ConstantExports, HostConstant};
use crate::frameworks::foundation::{ns_string, ns_url, NSInteger, NSTimeInterval};
use crate::frameworks::uikit::ui_device::UIDeviceOrientation;
use crate::objc::{
    id, msg, msg_class, nil, objc_classes, release, retain, todo_objc_setter, ClassExports,
    HostObject, NSZonePtr,
};
use crate::window::native_movie::{Status, TempMovie};
use crate::Environment;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct State {
    active: Option<ActivePlayback>,
    // Optional ownership of one finished controller, never its native decoder.
    awaiting_stop: Option<id>,
    // Each queue entry owns a retain, even if the app immediately releases
    // the controller. Notifications are delivered only from the main run loop.
    pending_notifications: VecDeque<PendingNotification>,
}

struct ActivePlayback {
    player: id,
    backend: Backend,
    paused: bool,
}

#[derive(Clone, Copy)]
enum Backend {
    Native { loading_deadline: Instant },
    Simulated { deadline: Instant },
}

struct PendingNotification {
    name: &'static str,
    player: id,
    deadline: Instant,
    reason: Option<NSInteger>,
}

impl State {
    fn get(env: &mut Environment) -> &mut Self {
        &mut env.framework_state.media_player.movie_player
    }

    fn take_late_stop(&mut self, player: id) -> Option<id> {
        self.awaiting_stop.take_if(|pending| *pending == player)
    }
}

type MPMovieScalingMode = NSInteger;
type MPMovieControlStyle = NSInteger;

type MPMoviePlaybackState = NSInteger;
const MPMoviePlaybackStateStopped: MPMoviePlaybackState = 0;
const MPMoviePlaybackStatePlaying: MPMoviePlaybackState = 1;
const MPMoviePlaybackStatePaused: MPMoviePlaybackState = 2;

const FINISH_ENDED: NSInteger = 0;
const FINISH_ERROR: NSInteger = 1;
const FINISH_SKIPPED: NSInteger = 2;

// Values might not be correct, but as these are linked symbol constants, it
// shouldn't matter.
pub const MPMoviePlayerPlaybackDidFinishNotification: &str =
    "MPMoviePlayerPlaybackDidFinishNotification";
/// Apparently an undocumented, private API. Spore Origins uses it.
pub const MPMoviePlayerContentPreloadDidFinishNotification: &str =
    "MPMoviePlayerContentPreloadDidFinishNotification";
pub const MPMoviePlayerScalingModeDidChangeNotification: &str =
    "MPMoviePlayerScalingModeDidChangeNotification";
// TODO: More notifications?
const MPMoviePlayerPlaybackDidFinishReasonUserInfoKey: &str =
    "MPMoviePlayerPlaybackDidFinishReasonUserInfoKey";

/// `NSNotificationName` values and other constants.
pub const CONSTANTS: ConstantExports = &[
    (
        "_MPMoviePlayerPlaybackDidFinishNotification",
        HostConstant::NSString(MPMoviePlayerPlaybackDidFinishNotification),
    ),
    (
        "_MPMoviePlayerContentPreloadDidFinishNotification",
        HostConstant::NSString(MPMoviePlayerContentPreloadDidFinishNotification),
    ),
    (
        "_MPMoviePlayerScalingModeDidChangeNotification",
        HostConstant::NSString(MPMoviePlayerScalingModeDidChangeNotification),
    ),
    (
        "_MPMoviePlayerPlaybackDidFinishReasonUserInfoKey",
        HostConstant::NSString(MPMoviePlayerPlaybackDidFinishReasonUserInfoKey),
    ),
];

struct MPMoviePlayerControllerHostObject {
    // NSURL *
    content_url: id,
}
impl HostObject for MPMoviePlayerControllerHostObject {}

pub const CLASSES: ClassExports = objc_classes! {

(env, this, _cmd);

@implementation MPMoviePlayerController: NSObject

+ (id)allocWithZone:(NSZonePtr)_zone {
    let host_object = Box::new(MPMoviePlayerControllerHostObject {
        content_url: nil,
    });
    env.objc.alloc_object(this, host_object, &mut env.mem)
}

- (id)initWithContentURL:(id)url { // NSURL*
    retain(env, url);
    let old_url = std::mem::replace(
        &mut env.objc.borrow_mut::<MPMoviePlayerControllerHostObject>(this).content_url,
        url,
    );
    release(env, old_url);
    // Keep the delayed preload signal used by early games. The real decoder
    // starts asynchronously on play; no guest callback runs inside init.
    enqueue_notification(env, MPMoviePlayerContentPreloadDidFinishNotification, this, None);

    this
}

- (())dealloc {
    let url = env.objc.borrow::<MPMoviePlayerControllerHostObject>(this).content_url;
    release(env, url);

    env.objc.dealloc_object(this, &mut env.mem);
}

- (id)contentURL {
    env.objc.borrow::<MPMoviePlayerControllerHostObject>(this).content_url
}

- (id)backgroundColor {
    msg_class![env; UIColor blackColor] // TODO
}
- (())setBackgroundColor:(id)color { // UIColor*
    todo_objc_setter!(this, color);
}

- (())setScalingMode:(MPMovieScalingMode)mode {
    todo_objc_setter!(this, mode);
}
- (())setUseApplicationAudioSession:(bool)use_session {
    todo_objc_setter!(this, use_session);
}
- (())setControlStyle:(MPMovieControlStyle)style {
    todo_objc_setter!(this, style);
}
- (())setFullscreen:(bool)fullsreen {
    todo_objc_setter!(this, fullsreen);
}
- (())setInitialPlaybackTime:(NSTimeInterval)initial_time {
    todo_objc_setter!(this, initial_time);
}

- (id)view {
    nil // TODO
}

- (MPMoviePlaybackState)playbackState {
    match State::get(env).active.as_ref().filter(|a| a.player == this) {
        Some(a) if a.paused => MPMoviePlaybackStatePaused,
        Some(_) => MPMoviePlaybackStatePlaying,
        None => MPMoviePlaybackStateStopped,
    }
}

// Apparently an undocumented, private API, but Spore Origins uses it.
- (())setMovieControlMode:(NSInteger)_mode {
    // The first native implementation always supplies a Skip control.
}

// Another undocumented one! But some apps may still use it :/
// https://stackoverflow.com/a/1390079/2241008
- (())setOrientation:(UIDeviceOrientation)_orientation animated:(bool)_animated {

}

// MPMediaPlayback implementation
- (())play {
    // Repeated play is either idempotent or resumes a paused movie.
    if State::get(env).active.as_ref().is_some_and(|a| a.player == this) {
        resume_playback(env);
        return;
    }
    cancel_active(env);

    retain(env, this); // Owned by ActivePlayback until stopped/completed.
    // Take the new retain first in case the same controller is replayed.
    if let Some(previous) = State::get(env).awaiting_stop.take() {
        release(env, previous);
    }
    let url = env.objc.borrow::<MPMoviePlayerControllerHostObject>(this).content_url;
    let backend = match start_movie(env, url) {
        Ok(()) => Backend::Native {
            // Prevent a broken decoder/surface from leaving a game stuck at
            // a permanent black screen during asynchronous preparation.
            loading_deadline: Instant::now() + Duration::from_secs(15),
        },
        Err(error) => {
            log!("Native movie unavailable: {error}; using simulated completion");
            Backend::Simulated { deadline: Instant::now() + Duration::from_secs(1) }
        }
    };
    State::get(env).active = Some(ActivePlayback { player: this, backend, paused: false });
}

- (())pause {
    if let Some(active) = State::get(env).active.as_mut().filter(|a| a.player == this) {
        active.paused = true;
        if matches!(active.backend, Backend::Native { .. }) {
            env.on_parent_stack_in_coroutine(|window, _| window.pause_native_movie(true));
        }
    }
}

- (())stop {
    // A late stop only consumes the compatibility retain. The completion
    // notification has already been queued, even if stop is re-entrant.
    if let Some(player) = State::get(env).take_late_stop(this) {
        release(env, player);
        return;
    }
    // Stopping a different/finished controller must not stop a replacement.
    if State::get(env).active.as_ref().is_some_and(|a| a.player == this) {
        if env.options.legacy_movie_stop_notify {
            // Some early apps wait for PlaybackDidFinish even when the app
            // itself requests a stop (e.g. a splash-screen timeout).
            // Queue exactly one completion using the same lifecycle as Skip.
            // Deliver it from the main run loop, not inside the guest's stop
            // call, so its cleanup can return before the observer runs.
            log!("Legacy movie stop: reporting guest-requested playback completion");
            finish_active(env, FINISH_SKIPPED);
        } else {
            cancel_active(env);
        }
    }
}

@end

@implementation MPMoviePlayerViewController: UIViewController

- (id)initWithContentURL:(id)url {
    log!(
        "TODO: [(MPMoviePlayerViewController*){:?} initWithContentURL:{:?} ({:?})] -> nil",
        this,
        url,
        ns_url::to_rust_path(env, url),
    );
    release(env, this);
    nil // TODO
}

@end

};

fn enqueue_notification(
    env: &mut Environment, name: &'static str, player: id, reason: Option<NSInteger>,
) {
    retain(env, player);
    State::get(env).pending_notifications.push_back(PendingNotification {
        name, player, deadline: Instant::now(), reason,
    });
}

/// Copy a local guest resource to a uniquely named temporary host file. The
/// platform decoder sees only that file; no external URLs or asset changes.
fn start_movie(env: &mut Environment, url: id) -> Result<(), String> {
    if !cfg!(any(target_os = "windows", target_os = "android")) || !env.options.native_movies
        || env.window.is_none()
    {
        return Err("native movies disabled or unsupported".into());
    }
    let path = ns_url::try_local_guest_path(env, url)
        .ok_or("only local movie files are supported")?;
    if path.as_str().ends_with('/') {
        return Err("movie URL refers to a directory".into());
    }
    log!("Native movie requested: {path:?}");
    let extension = path.file_name()
        .and_then(|name| name.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase()))
        .filter(|ext| matches!(ext.as_str(), "m4v" | "mp4" | "mov" | "3gp" | "3g2" | "avi" | "mpg" | "mpeg"))
        .ok_or("unsupported movie container")?;
    let base = if cfg!(target_os = "android") {
        env.on_parent_stack_in_coroutine(|_, _| crate::paths::user_data_base_path().into_owned())
    } else {
        std::env::temp_dir()
    };
    let reader = env.fs.open(path.as_ref()).map_err(|_| format!("could not open {path:?}"))?;
    let file = TempMovie::copy_from(&base, &extension, reader)
        .map_err(|e| format!("could not extract {path:?}: {e}"))?;
    let rotation = env.options.movie_rotation;
    let selected = match env.options.movie_rotation_file.as_deref() {
        Some(name) => path.file_name() == Some(name),
        None => true,
    };
    if selected && rotation != 0 && matches!(extension.as_str(), "m4v" | "mp4" | "mov" | "3gp" | "3g2") {
        match file.apply_rotation(rotation) {
            Ok(true) => {
                log!("Native movie: applied {rotation} degree clockwise display rotation");
            }
            Ok(false) => {
                log!("Native movie: existing display transform or no suitable video track");
            }
            Err(e) => {
                log!("Native movie: display rotation unavailable: {e}");
            }
        }
    }
    env.on_parent_stack_in_coroutine(move |window, _| window.start_native_movie(file))?;
    log!("Native movie started: {path:?}");
    Ok(())
}

fn resume_playback(env: &mut Environment) {
    if let Some(active) = State::get(env).active.as_mut() {
        if active.paused {
            active.paused = false;
            if matches!(active.backend, Backend::Native { .. }) {
                env.on_parent_stack_in_coroutine(|window, _| window.pause_native_movie(false));
            }
        }
    }
}

fn cancel_active(env: &mut Environment) {
    if let Some(active) = State::get(env).active.take() {
        if matches!(active.backend, Backend::Native { .. }) {
            env.on_parent_stack_in_coroutine(|window, _| window.stop_native_movie());
        }
        release(env, active.player);
    }
}

fn finish_active(env: &mut Environment, reason: NSInteger) {
    if let Some(active) = State::get(env).active.take() {
        if matches!(active.backend, Backend::Native { .. }) {
            env.on_parent_stack_in_coroutine(|window, _| window.stop_native_movie());
            log!("Native movie finished: reason={reason}");
        }
        enqueue_notification(env, MPMoviePlayerPlaybackDidFinishNotification, active.player, Some(reason));
        if env.options.legacy_movie_late_stop {
            // Crash Nitro Kart 3D releases the player in myMovieFinishedCallback:
            // but still uses the same pointer in stopMovie. Transfer the active
            // retain before observers run. The queue keeps its own retain.
            debug_assert!(State::get(env).awaiting_stop.is_none());
            State::get(env).awaiting_stop = Some(active.player);
        } else {
            release(env, active.player);
        }
    }
}

/// For use by `NSRunLoop` via [super::handle_players]. Native completion and
/// error are delivered on the guest run loop, never directly from host callbacks.
pub(super) fn handle_players(env: &mut Environment) {
    let backend = State::get(env).active.as_ref().map(|a| match a.backend {
        Backend::Native { loading_deadline } => (true, loading_deadline),
        Backend::Simulated { deadline } => (false, deadline),
    });
    let reason = match backend {
        Some((true, deadline)) => {
            match env.on_parent_stack_in_coroutine(|window, _| window.poll_native_movie()) {
                Status::Ended => Some(FINISH_ENDED),
                Status::Skipped => Some(FINISH_SKIPPED),
                Status::Error => Some(FINISH_ERROR),
                Status::Loading if Instant::now() >= deadline => {
                    log!("Native movie preparation timed out");
                    Some(FINISH_ERROR)
                }
                _ => None,
            }
        }
        Some((false, deadline)) if Instant::now() >= deadline => Some(FINISH_ENDED),
        _ => None,
    };
    if let Some(reason) = reason {
        finish_active(env, reason);
    }

    // Snapshot the pending queue. Re-entrant notifications may start another
    // movie; its notifications must wait for the next run-loop iteration.
    let mut pending = std::mem::take(&mut State::get(env).pending_notifications);
    while let Some(notif) = pending.pop_front() {
        if notif.deadline > Instant::now() {
            State::get(env).pending_notifications.push_back(notif);
            continue;
        }
        let name = ns_string::get_static_str(env, notif.name);
        let center: id = msg_class![env; NSNotificationCenter defaultCenter];
        let player = notif.player;
        if let Some(reason) = notif.reason {
            let key = ns_string::get_static_str(env, MPMoviePlayerPlaybackDidFinishReasonUserInfoKey);
            let number: id = msg_class![env; NSNumber numberWithInt:reason];
            let info: id = msg_class![env; NSDictionary dictionaryWithObject:number forKey:key];
            let _: () = msg![env; center postNotificationName:name object:player userInfo:info];
        } else {
            let _: () = msg![env; center postNotificationName:name object:player];
        }
        release(env, notif.player);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::{get_options_from_file, Options};

    #[test]
    fn only_a_matching_stop_consumes_the_finished_player_once() {
        let player = id::from_bits(1);
        let mut state = State {
            awaiting_stop: Some(player),
            ..Default::default()
        };
        assert_eq!(state.take_late_stop(id::from_bits(2)), None);
        assert_eq!(state.take_late_stop(player), Some(player));
        assert_eq!(state.take_late_stop(player), None);
        assert!(state.pending_notifications.is_empty());
    }

    #[test]
    fn crash_late_stop_is_independent_of_ea_completion_notifications() {
        let profiles = include_bytes!("../../../touchHLE_default_options.txt");
        for (app, late, notify) in [
            ("com.vgmobile.cnk2", true, false),
            ("com.ea.scrabble", false, true),
            ("com.ea.sudoku", false, true),
        ] {
            let mut options = Options::default();
            assert!(!options.legacy_movie_late_stop);
            let args = get_options_from_file(&profiles[..], app, "").unwrap().unwrap();
            for arg in args.split_whitespace() {
                assert!(options.parse_argument(arg).unwrap());
            }
            assert_eq!(options.legacy_movie_late_stop, late);
            assert_eq!(options.legacy_movie_stop_notify, notify);
            assert!(options.parse_argument("--no-legacy-movie-late-stop").unwrap());
            assert!(!options.legacy_movie_late_stop);
        }
    }
}
