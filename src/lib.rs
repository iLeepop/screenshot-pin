//! 桌面应用的生命周期和通用交互。平台 API 由 platform 模块提供。
#![cfg(windows)]

mod app;
mod capture;
mod control;
mod event;
mod hotkey;
mod overlay;
mod platform;
mod preview;
mod render;

use event::AppEvent;

/// 在主线程启动托盘和截图窗口事件循环。
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    use winit::event_loop::{ControlFlow, EventLoop};
    let Some(_instance) = platform::single_instance()? else {
        return Ok(());
    };

    let event_loop = EventLoop::<AppEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = app::ScreenshotApp::new(event_loop.create_proxy())?;
    event_loop.run_app(&mut app)?;
    Ok(())
}
