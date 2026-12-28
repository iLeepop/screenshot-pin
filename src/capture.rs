use std::sync::{
    Arc,
    mpsc::{self, SyncSender},
};
use std::thread;

use winit::event_loop::EventLoopProxy;

use crate::{AppEvent, platform};

/// 只在收到请求时采集，发送端释放后自动退出。
pub(crate) fn start(proxy: Arc<EventLoopProxy<AppEvent>>) -> std::io::Result<SyncSender<()>> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("sspin-capture".into())
        .spawn(move || {
            while rx.recv().is_ok() {
                let result = platform::capture_primary()
                    .map(Arc::new)
                    .map_err(|e| e.to_string());
                if proxy.send_event(AppEvent::Captured(result)).is_err() {
                    break;
                }
            }
        })?;
    Ok(tx)
}
