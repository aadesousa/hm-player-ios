//! C interface for the iOS app shell (`ios/shell.mm`).
//!
//! UIKit has the main thread; the shell calls [`hm_start`] on a thread of its own, which becomes
//! the game's thread. The other functions are called from the main thread.

use std::{
    ffi::{c_char, CStr},
    path::Path,
    sync::{Condvar, Mutex, MutexGuard},
    time::Duration,
};

struct Pause {
    running: bool,
    paused: bool,
    /// The game's thread is waiting in [`wait_while_paused`] and makes no GL calls.
    parked: bool,
}

static PAUSE: Mutex<Pause> = Mutex::new(Pause { running: false, paused: false, parked: false });
static CHANGED: Condvar = Condvar::new();

fn pause_state() -> MutexGuard<'static, Pause> {
    PAUSE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Called by the game's thread between frames. iOS kills an app that uses the GPU in the background.
pub(crate) fn wait_while_paused() {
    let mut state = pause_state();
    if !state.paused {
        return
    }
    crate::render::opengl::eagl::finish();
    state.parked = true;
    CHANGED.notify_all();
    while state.paused {
        state = CHANGED.wait(state).unwrap_or_else(|e| e.into_inner());
    }
    state.parked = false;
}

/// Runs the game until it ends. 0 means it quit normally; anything else is an error, which is in
/// the log. The surface size must have been given with [`hm_resize`] first.
#[no_mangle]
pub unsafe extern "C" fn hm_start(exe: *const c_char) -> i32 {
    let Ok(exe) = CStr::from_ptr(exe).to_str() else { return 1 };
    let exe = exe.to_owned();
    std::env::set_var("RUST_BACKTRACE", "1");
    std::env::set_var("OPENGMK_SCALING", "aspect");
    if let Some(dir) = Path::new(&exe).parent() {
        if let Err(e) = std::env::set_current_dir(dir) {
            eprintln!("could not enter {}: {}", dir.display(), e);
        }
    }
    pause_state().running = true;
    let result = std::panic::catch_unwind(|| crate::run_game(vec!["gm8emulator".into(), exe]));
    pause_state().running = false;
    CHANGED.notify_all();
    udon::session::apple_set_paused(true);
    result.unwrap_or(101)
}

/// Stops the game and its sound, and returns once the game has left the GPU alone (or after two
/// seconds, if it is in the middle of loading something).
#[no_mangle]
pub extern "C" fn hm_pause(paused: bool) {
    udon::session::apple_set_paused(paused);
    let mut state = pause_state();
    state.paused = paused;
    CHANGED.notify_all();
    if paused {
        let _ = CHANGED.wait_timeout_while(state, Duration::from_secs(2), |s| s.running && !s.parked);
    }
}

/// Restarts the sound after an interruption (a phone call, an alarm).
#[no_mangle]
pub extern "C" fn hm_audio_restart() {
    if !pause_state().paused {
        udon::session::apple_set_paused(false);
    }
}

/// The size of the drawable in pixels.
#[no_mangle]
pub extern "C" fn hm_resize(width: u32, height: u32) {
    use ramen::platform::android as window;
    let clamp = |n: u32| n.min(u32::from(u16::MAX)) as u16;
    // Only marks the window as there: the drawable belongs to the shell.
    window::set_native_window(std::ptr::NonNull::<u8>::dangling().as_ptr().cast(), width, height);
    window::push_resize(clamp(width), clamp(height));
}
