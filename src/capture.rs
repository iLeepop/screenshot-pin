use std::sync::{
    Arc,
    mpsc::{self, SyncSender},
};
use std::thread;

use image::RgbaImage;
use screen_core::Frame;
use winit::event_loop::EventLoopProxy;
use xcap::Monitor;

use crate::AppEvent;

/// 采集线程准备好暗色背景，原图可以安全地共享给后续消费者。
pub(crate) struct Snapshot {
    pub frame: Arc<Frame>,
    pub dimmed: Vec<u32>,
}

fn capture_fullscreen() -> Result<Snapshot, Box<dyn std::error::Error>> {
    let monitors = Monitor::all()?;
    let monitor = monitors
        .iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .ok_or("Primary monitor unavailable")?;
    let buffer = monitor.capture_image()?;
    let (width, height) = buffer.dimensions();
    if width == 0 || height == 0 {
        return Err("Empty screenshot".into());
    }
    let image =
        RgbaImage::from_raw(width, height, buffer.into_raw()).ok_or("Invalid screenshot")?;
    let frame = Arc::new(Frame::from_rgba(width as usize, image.as_raw()));
    drop(image);
    let dimmed = frame.dimmed();
    Ok(Snapshot { frame, dimmed })
}

/// 只在收到请求时采集，发送端释放后自动退出。
pub(crate) fn start(proxy: Arc<EventLoopProxy<AppEvent>>) -> std::io::Result<SyncSender<()>> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("sspin-capture".into())
        .spawn(move || {
            while rx.recv().is_ok() {
                let result = capture_fullscreen().map_err(|e| e.to_string());
                if proxy.send_event(AppEvent::Captured(result)).is_err() {
                    break;
                }
            }
        })?;
    Ok(tx)
}
