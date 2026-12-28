use std::collections::HashMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::SyncSender,
};

use winit::{
    application::ApplicationHandler,
    event::{ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoopProxy},
    keyboard::{Key, NamedKey},
    window::WindowId,
};

use crate::{
    AppEvent, capture, control::Control, hotkey, overlay::OverlayWindow, preview::PreviewWindow,
};

// 取消采集中请求后仍需等待旧结果，避免新请求误用旧画面。
#[derive(PartialEq, Eq)]
enum CaptureState {
    Idle,
    Capturing,
    Cancelled,
}

/// 所有窗口和交互状态只由 winit 主线程持有。
pub(crate) struct ScreenshotApp {
    control: Control,
    enabled: Arc<AtomicBool>,
    requests: SyncSender<()>,
    state: CaptureState,
    overlay: Option<OverlayWindow>,
    previews: HashMap<WindowId, PreviewWindow>,
}

impl ScreenshotApp {
    /// 启动托盘及两个休眠等待的工作线程。
    pub(crate) fn new(proxy: EventLoopProxy<AppEvent>) -> Result<Self, Box<dyn std::error::Error>> {
        let proxy = Arc::new(proxy);
        let control = Control::new(proxy.clone())?;
        Ok(Self {
            control,
            enabled: hotkey::start(proxy.clone())?,
            requests: capture::start(proxy)?,
            state: CaptureState::Idle,
            overlay: None,
            previews: HashMap::new(),
        })
    }
}

impl ApplicationHandler<AppEvent> for ScreenshotApp {
    fn resumed(&mut self, _: &ActiveEventLoop) {}

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::MenuEvent(event) => self.control.handle_menu_event(event),
            AppEvent::HotKeyEnable(on) => self.enabled.store(on, Ordering::Relaxed),
            AppEvent::TakeScreenshot => {
                if self.overlay.is_none() && self.state == CaptureState::Idle {
                    match self.requests.try_send(()) {
                        Ok(()) => self.state = CaptureState::Capturing,
                        Err(e) => eprintln!("Capture request failed: {e}"),
                    }
                }
            }
            AppEvent::Captured(result) => {
                if std::mem::replace(&mut self.state, CaptureState::Idle) == CaptureState::Cancelled
                {
                    return;
                }
                match result.and_then(|frame| {
                    OverlayWindow::new(event_loop, frame).map_err(|e| e.to_string())
                }) {
                    Ok(overlay) => self.overlay = Some(overlay),
                    Err(e) => eprintln!("Screenshot failed: {e}"),
                }
            }
            AppEvent::Reset => {
                if self.state == CaptureState::Capturing {
                    self.state = CaptureState::Cancelled;
                }
                self.overlay = None;
            }
            AppEvent::Annotation(request) => request(event_loop, &mut self.previews),
            AppEvent::Exit => event_loop.exit(),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let close = match &event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => true,
            WindowEvent::KeyboardInput { event, .. } => {
                event.state == ElementState::Pressed
                    && !event.repeat
                    && event.logical_key == Key::Named(NamedKey::Escape)
            }
            _ => false,
        };
        if let Some(overlay) = self.overlay.as_mut().filter(|o| o.window.id() == id) {
            if close {
                self.overlay = None;
            } else if let std::ops::ControlFlow::Break(selection) = overlay.handle(event) {
                self.overlay = None;
                if let Some((image, pos)) = selection {
                    match PreviewWindow::new(event_loop, image, pos) {
                        Ok(preview) => {
                            self.previews.insert(preview.window.id(), preview);
                        }
                        Err(e) => eprintln!("Preview failed: {e}"),
                    }
                }
            }
        } else if !self.previews.contains_key(&id) {
            if let Some(preview) = self
                .previews
                .values_mut()
                .find(|p| p.toolbar_window.id() == id)
            {
                preview.handle_toolbar(event);
            }
        } else if close {
            if matches!(event, WindowEvent::KeyboardInput { .. })
                && self
                    .previews
                    .get_mut(&id)
                    .is_some_and(PreviewWindow::cancel_draft)
            {
                return;
            }
            self.previews.remove(&id);
        } else if let Some(preview) = self.previews.get_mut(&id) {
            preview.handle(event);
        }
    }
}
