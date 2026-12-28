//! 桌面应用的生命周期和通用交互。平台 API 由 platform 模块提供。
#![cfg(windows)]

pub mod annotations;
mod app;
mod capture;
mod control;
mod event;
mod hotkey;
pub mod lab;
mod overlay;
mod platform;
mod preview;
mod render;

use event::AppEvent;

/// 在主线程启动托盘和截图窗口事件循环。
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    start(None)
}

/// 在主线程运行 sspin，并把标注句柄交给独立工作线程。回调返回不会关闭托盘。
pub fn run_with(
    worker: impl FnOnce(annotations::AnnotationClient) + Send + 'static,
) -> Result<(), Box<dyn std::error::Error>> {
    start(Some(Box::new(worker)))
}

fn start(
    worker: Option<Box<dyn FnOnce(annotations::AnnotationClient) + Send>>,
) -> Result<(), Box<dyn std::error::Error>> {
    use winit::event_loop::{ControlFlow, EventLoop};
    let Some(_instance) = platform::single_instance()? else {
        return if worker.is_some() {
            Err("sspin is already running".into())
        } else {
            Ok(())
        };
    };

    let event_loop = EventLoop::<AppEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = app::ScreenshotApp::new(event_loop.create_proxy())?;
    if let Some(worker) = worker {
        let client = annotations::AnnotationClient(std::sync::Arc::new(event_loop.create_proxy()));
        std::thread::Builder::new()
            .name("sspin-annotations".into())
            .spawn(move || worker(client))?;
    }
    event_loop.run_app(&mut app)?;
    Ok(())
}
