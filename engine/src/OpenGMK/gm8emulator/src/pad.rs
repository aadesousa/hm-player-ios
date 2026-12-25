//! State of game pad 0, shared between whoever reads the hardware (the iOS app shell, touch
//! controls, `gilrs` on desktop) and the emulated `GMXInput.dll`.

use std::sync::{Mutex, MutexGuard};

/// XInput button bits, as in `XINPUT_GAMEPAD.wButtons`.
pub mod button {
    pub const DPAD_UP: u16 = 0x0001;
    pub const DPAD_DOWN: u16 = 0x0002;
    pub const DPAD_LEFT: u16 = 0x0004;
    pub const DPAD_RIGHT: u16 = 0x0008;
    pub const START: u16 = 0x0010;
    pub const BACK: u16 = 0x0020;
    pub const LEFT_THUMB: u16 = 0x0040;
    pub const RIGHT_THUMB: u16 = 0x0080;
    pub const LEFT_SHOULDER: u16 = 0x0100;
    pub const RIGHT_SHOULDER: u16 = 0x0200;
    pub const A: u16 = 0x1000;
    pub const B: u16 = 0x2000;
    pub const X: u16 = 0x4000;
    pub const Y: u16 = 0x8000;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PadState {
    pub connected: bool,
    pub buttons: u16,
    pub lt: u8,
    pub rt: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
}

struct Shared {
    pad: PadState,
    rumble: (u16, u16),
}

static SHARED: Mutex<Shared> = Mutex::new(Shared {
    pad: PadState { connected: false, buttons: 0, lt: 0, rt: 0, lx: 0, ly: 0, rx: 0, ry: 0 },
    rumble: (0, 0),
});

fn shared() -> MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

/// The last state set with [`set_state`]. All zero while disconnected.
pub fn state() -> PadState {
    shared().pad
}

pub fn set_state(state: PadState) {
    // A pad that disconnects must not leave a stick or button held.
    shared().pad = if state.connected { state } else { PadState::default() };
}

pub fn rumble() -> (u16, u16) {
    shared().rumble
}

pub fn set_rumble(left: u16, right: u16) {
    shared().rumble = (left, right);
}

/// XInput-style state of pad 0. Thumb Y is up-positive, as in XInput.
#[no_mangle]
pub extern "C" fn hm_set_pad(connected: bool, buttons: u16, lt: u8, rt: u8, lx: i16, ly: i16, rx: i16, ry: i16) {
    set_state(PadState { connected, buttons, lt, rt, lx, ly, rx, ry });
}

/// Rumble the game last asked for (0..=65535 each).
#[no_mangle]
pub extern "C" fn hm_get_rumble(left: *mut u16, right: *mut u16) {
    let (l, r) = rumble();
    // SAFETY: the caller passes either null or a valid pointer to a u16.
    unsafe {
        if !left.is_null() {
            *left = l;
        }
        if !right.is_null() {
            *right = r;
        }
    }
}

/// Keys for a game that isn't reading the pad: enough to answer Hotline Miami's Steam question, and
/// to turn its pad controls back on in the options menu.
pub fn menu_keys(state: PadState) -> [(u8, bool); 6] {
    use crate::input::Button;
    const THRESHOLD: i16 = 15000;
    let held = |mask: u16| state.buttons & mask != 0;
    [
        (Button::Return as u8, held(button::START | button::A)),
        (Button::Escape as u8, held(button::BACK | button::B)),
        (Button::UpArrow as u8, held(button::DPAD_UP) || state.ly > THRESHOLD),
        (Button::DownArrow as u8, held(button::DPAD_DOWN) || state.ly < -THRESHOLD),
        (Button::LeftArrow as u8, held(button::DPAD_LEFT) || state.lx < -THRESHOLD),
        (Button::RightArrow as u8, held(button::DPAD_RIGHT) || state.lx > THRESHOLD),
    ]
}

/// Serialises tests that touch the shared pad.
#[cfg(test)]
pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_keys_follow_buttons_and_stick() {
        let held = |state| menu_keys(state).iter().map(|(_, held)| *held).collect::<Vec<_>>();
        let state = PadState { connected: true, ..Default::default() };
        assert_eq!(held(state), [false; 6]);
        assert_eq!(held(PadState { buttons: button::A, lx: -20000, ..state }), [true, false, false, false, true, false]);
        assert_eq!(held(PadState { buttons: button::B, ly: 20000, ..state }), [false, true, true, false, false, false]);
    }

    #[test]
    fn c_interface_round_trips() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        hm_set_pad(true, button::A | button::START, 7, 255, -32768, 32767, 1, -1);
        assert_eq!(
            state(),
            PadState { connected: true, buttons: 0x1010, lt: 7, rt: 255, lx: -32768, ly: 32767, rx: 1, ry: -1 }
        );
        hm_set_pad(false, 0x1010, 7, 255, 5, 5, 5, 5);
        assert_eq!(state(), PadState::default());

        set_rumble(65535, 12);
        let (mut left, mut right) = (0, 0);
        hm_get_rumble(&mut left, &mut right);
        assert_eq!((left, right), (65535, 12));
        hm_get_rumble(std::ptr::null_mut(), std::ptr::null_mut());
        set_rumble(0, 0);
    }
}
