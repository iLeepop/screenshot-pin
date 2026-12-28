#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod capture;
mod control;
mod event;
mod hotkey;
mod overlay;
mod preview;

use windows::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
    System::Threading::CreateMutexW,
};
use windows::core::PCWSTR;
use winit::event_loop::{ControlFlow, EventLoop};

use app::ScreenshotApp;
use event::AppEvent;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 命名互斥量由进程持有到退出，保持与旧版的单实例兼容。
    let name: Vec<u16> = "Global\\SSPIN_SingleInstance"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let _instance = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr()))? };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return Ok(());
    }

    let event_loop = EventLoop::<AppEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = ScreenshotApp::new(event_loop.create_proxy())?;
    event_loop.run_app(&mut app)?;
    Ok(())
}
