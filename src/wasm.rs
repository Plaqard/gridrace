//! The C ABI used by the web page. No imports are needed.
//!
//! State lives in a thread-local, so there is no `unsafe` here: WebAssembly has
//! one thread, and native tests get one demo per thread.
//!
//! The names are exported unmangled only on wasm32. In a native binary an
//! exported `stat` would replace the C library function of that name, which
//! `std::fs` calls.

use crate::demo::{Demo, HEIGHT, WIDTH};
use std::cell::RefCell;

thread_local! {
    static DEMO: RefCell<Option<Demo>> = const { RefCell::new(None) };
}

/// Runs `f` on the demo, creating it first if `init` was never called.
fn with<T>(f: impl FnOnce(&mut Demo) -> T) -> T {
    DEMO.with(|demo| f(demo.borrow_mut().get_or_insert_with(|| Demo::new(1))))
}

/// Resets everything from a seed.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn init(seed: u32) {
    with(|demo| demo.reset(seed));
}

/// Advances one 60 Hz frame and redraws.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn tick() {
    with(Demo::tick);
}

/// RGBA8 pixels, row by row, `width() * height() * 4` bytes. The address does
/// not change, but memory may grow, so rebuild JS views every frame.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn frame_ptr() -> *const u8 {
    with(|demo| demo.frame().as_ptr().cast())
}

#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn width() -> u32 {
    WIDTH as u32
}

#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn height() -> u32 {
    HEIGHT as u32
}

/// Pointer position in framebuffer pixels; `down` is non-zero while pressed.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn pointer(x: i32, y: i32, down: u32) {
    with(|demo| demo.pointer(x, y, down != 0));
}

/// 0 = new random map. Other ids do nothing.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn action(id: u32) {
    if id == 0 {
        with(Demo::new_map);
    }
}

/// 0..=3 = cells expanded per pane, 4..=7 = path length per pane.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn stat(id: u32) -> f32 {
    with(|demo| demo.stat(id))
}
