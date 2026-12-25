//! OpenGL ES on iOS. The app shell (`ios/shell.mm`) owns the EAGL context and the layer; every
//! function here runs on the game's thread, where the context is current.

use std::{
    ffi::{c_char, c_void, CString},
    sync::atomic::{AtomicU32, Ordering},
};

use ramen::{connection::Connection, window::Window};

extern "C" {
    /// Creates the context and the drawable, and makes the context current on this thread.
    fn hm_shell_gl_create() -> bool;
    /// The framebuffer that is shown on screen (iOS has no framebuffer 0).
    fn hm_shell_gl_framebuffer() -> u32;
    fn hm_shell_gl_present();
    /// Waits for the GPU, as iOS demands before the app goes to the background.
    fn hm_shell_gl_finish();
}

pub fn framebuffer() -> u32 {
    unsafe { hm_shell_gl_framebuffer() }
}

pub fn finish() {
    unsafe { hm_shell_gl_finish() }
}

/// Stands in for the desktop-only entry points, as on Android.
extern "C" fn no_op_fn() {}

pub struct PlatformImpl {
    swap_interval: AtomicU32,
}

impl PlatformImpl {
    pub unsafe fn new(_connection: &Connection, _window: &Window) -> Result<Self, String> {
        if hm_shell_gl_create() {
            Ok(Self { swap_interval: AtomicU32::new(1) })
        } else {
            Err("could not create an OpenGL ES 3 context".into())
        }
    }

    pub unsafe fn get_function_loader() -> Result<Box<dyn FnMut(&'static str) -> *const c_void>, String> {
        let path = CString::new("/System/Library/Frameworks/OpenGLES.framework/OpenGLES").unwrap();
        let gles = libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
        if gles.is_null() {
            return Err("could not load the OpenGLES framework".into());
        }
        Ok(Box::new(move |name| {
            let symbol = CString::new(name).unwrap();
            let ptr = libc::dlsym(gles, symbol.as_ptr() as *const c_char) as *const c_void;
            if ptr.is_null() { no_op_fn as *const c_void } else { ptr }
        }))
    }

    pub unsafe fn clean_function_loader() {}

    pub unsafe fn swap_buffers(&self) {
        crate::ios_main::wait_while_paused();
        hm_shell_gl_present();
    }

    /// Presenting is always in step with the display; the value is only remembered.
    pub unsafe fn set_swap_interval(&self, n: u32) -> bool {
        self.swap_interval.store(n, Ordering::Relaxed);
        true
    }

    pub unsafe fn get_swap_interval(&self) -> u32 {
        self.swap_interval.load(Ordering::Relaxed)
    }

    pub unsafe fn wait_vsync(&self) {}
}
