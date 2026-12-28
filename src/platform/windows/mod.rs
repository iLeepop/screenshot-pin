#[cfg(feature = "direct2d")]
mod direct2d;

use std::rc::Rc;

use image::RgbaImage;
use screen_core::Frame;
use windows::Win32::{
    Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE},
    System::Threading::CreateMutexW,
};
use windows::core::PCWSTR;
use winit::{
    platform::windows::{CornerPreference, WindowAttributesExtWindows},
    window::{Icon, Window, WindowAttributes},
};
use xcap::Monitor;

use crate::render::NativeOverlay;

/// 未启用平台加速时直接选择软件实现，不创建原生资源。
pub(crate) fn native_overlay(
    window: &Rc<Window>,
    frame: &Frame,
) -> Result<Option<Box<dyn NativeOverlay>>, Box<dyn std::error::Error>> {
    #[cfg(feature = "direct2d")]
    {
        Ok(Some(Box::new(direct2d::Direct2D::new(
            window.clone(),
            frame,
        )?)))
    }
    #[cfg(not(feature = "direct2d"))]
    {
        let _ = (window, frame);
        Ok(None)
    }
}

/// 保持与旧版相同的全局互斥量，随应用退出释放。
pub(crate) struct Instance(HANDLE);

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: 句柄由 CreateMutexW 独占返回，仅在此处关闭。
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// 返回 None 表示另一实例正在运行。
pub(crate) fn single_instance() -> Result<Option<Instance>, Box<dyn std::error::Error>> {
    let name: Vec<u16> = "Global\\SSPIN_SingleInstance"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    // SAFETY: name 在调用期间存活并以 NUL 结尾，立即读取线程的最后错误。
    let handle = Instance(unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr()))? });
    Ok((unsafe { GetLastError() } != ERROR_ALREADY_EXISTS).then_some(handle))
}

/// 设置 Windows 特有的任务栏图标和窗口圆角。
pub(crate) fn preview_attributes(attrs: WindowAttributes, icon: Icon) -> WindowAttributes {
    attrs
        .with_corner_preference(CornerPreference::RoundSmall)
        .with_taskbar_icon(Some(icon))
}

/// 捕获主显示器物理像素，向上层返回与系统无关的冻结帧。
pub(crate) fn capture_primary() -> Result<Frame, Box<dyn std::error::Error>> {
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
    Ok(Frame::from_rgba(width as usize, image.as_raw()))
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use screen_core::{Frame, Rect};
    use winit::{
        dpi::PhysicalSize, event_loop::EventLoop, platform::windows::EventLoopBuilderExtWindows,
        window::Window,
    };

    use crate::render::{NativeOverlay, Renderer};

    struct LostDevice;

    impl NativeOverlay for LostDevice {
        fn draw(&mut self, _: Option<Rect>) -> Result<(), Box<dyn std::error::Error>> {
            Err("simulated device loss".into())
        }
    }

    #[test]
    #[ignore = "requires a Windows desktop"]
    fn hidden_overlay() -> Result<(), Box<dyn std::error::Error>> {
        let events = EventLoop::builder().with_any_thread(true).build()?;
        let attrs = Window::default_attributes()
            .with_decorations(false)
            .with_visible(false)
            .with_inner_size(PhysicalSize::new(64, 48));
        // 测试仅创建隐藏窗口，不注册热键，不读取用户桌面。
        #[allow(deprecated)]
        let window = Rc::new(events.create_window(attrs)?);
        let frame = Frame::from_rgba(64, &vec![127; 64 * 48 * 4]);
        let rect = Rect::clipped((3, 4), (39, 40), frame.size());
        let mut renderer = Renderer::new(&window, &frame)?;
        for selection in [None, rect, Some(frame.bounds()), None] {
            renderer.draw(&window, &frame, selection)?;
        }
        assert_eq!(
            matches!(renderer, Renderer::Native(_)),
            cfg!(feature = "direct2d")
        );
        drop(renderer);

        let mut renderer = Renderer::Native(Box::new(LostDevice));
        renderer.draw(&window, &frame, rect)?;
        assert!(matches!(renderer, Renderer::Software { .. }));
        renderer.draw(&window, &frame, None)?;
        Ok(())
    }
}
