use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread;

use rdev::{EventType, Key, listen};
use winit::event_loop::EventLoopProxy;

use crate::AppEvent;

/// 热键回调只检测按键边沿，避免按住 A 时连续请求截图。
pub(crate) fn start(proxy: Arc<EventLoopProxy<AppEvent>>) -> std::io::Result<Arc<AtomicBool>> {
    let enabled = Arc::new(AtomicBool::new(false));
    let active = enabled.clone();
    thread::Builder::new()
        .name("sspin-hotkey".into())
        .spawn(move || {
            let mut alt = false;
            let mut a_down = false;
            let listener = listen(move |event| match event.event_type {
                EventType::KeyPress(Key::Alt) => alt = true,
                EventType::KeyRelease(Key::Alt) => alt = false,
                EventType::KeyRelease(Key::KeyA) => a_down = false,
                EventType::KeyPress(Key::KeyA) => {
                    if !a_down && alt && active.load(Ordering::Relaxed) {
                        let _ = proxy.send_event(AppEvent::TakeScreenshot);
                    }
                    a_down = true;
                }
                EventType::KeyPress(Key::Escape) if active.load(Ordering::Relaxed) => {
                    let _ = proxy.send_event(AppEvent::Reset);
                }
                _ => {}
            });
            if let Err(e) = listener {
                eprintln!("Hotkey listener failed: {e:?}");
            }
        })?;
    Ok(enabled)
}
