use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use arboard::{Clipboard, ImageData};
use chrono::Local;
use screen_core::{Frame, Rect, View};
use softbuffer::{Context, Surface};
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, OwnedDisplayHandle},
    keyboard::Key,
    platform::windows::{CornerPreference, WindowAttributesExtWindows},
    window::{Icon, Window, WindowLevel},
};

/// 每个贴图窗口独立持有裁剪后的原图和视图状态。
pub(crate) struct PreviewWindow {
    pub(crate) window: Rc<Window>,
    surface: Surface<OwnedDisplayHandle, Rc<Window>>,
    surface_size: (usize, usize),
    frame: Frame,
    view: View,
    title: String,
    pinned: bool,
    drawing: bool,
    start: Option<(i32, i32)>,
    cursor: (i32, i32),
    panning: bool,
    last_click: Option<Instant>,
}

impl PreviewWindow {
    /// 初始视图为原尺寸居中，首次绘制也使用窗口的实际尺寸。
    pub(crate) fn new(
        event_loop: &ActiveEventLoop,
        frame: Frame,
        pos: (i32, i32),
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let title = Local::now().format("%Y/%-m/%-d/%H:%M:%S").to_string();
        let image = image::load_from_memory(include_bytes!("../asset/logo_s.ico"))?.into_rgba8();
        let (width, height) = image.dimensions();
        let icon = Icon::from_rgba(image.into_raw(), width, height)?;
        let (w, h) = frame.size();
        let attrs = Window::default_attributes()
            .with_decorations(true)
            .with_corner_preference(CornerPreference::RoundSmall)
            .with_title(&title)
            .with_window_icon(Some(icon.clone()))
            .with_taskbar_icon(Some(icon))
            .with_inner_size(PhysicalSize::new(w as u32, h as u32))
            .with_position(PhysicalPosition::new(pos.0, pos.1))
            .with_visible(false)
            .with_resizable(true);
        let window = Rc::new(event_loop.create_window(attrs)?);
        let context = Context::new(event_loop.owned_display_handle())?;
        let surface = Surface::new(&context, window.clone())?;
        let mut preview = Self {
            window,
            surface,
            surface_size: (0, 0),
            frame,
            view: View::default(),
            title,
            pinned: false,
            drawing: false,
            start: None,
            cursor: (0, 0),
            panning: false,
            last_click: None,
        };
        preview.redraw()?;
        preview.window.set_visible(true);
        Ok(preview)
    }

    fn update_title(&self) {
        let mut title = self.title.clone();
        if self.drawing {
            title.push_str(" [draw-mode]");
        }
        if self.pinned {
            title.push_str(" [PIN]");
        }
        self.window.set_title(&title);
    }

    fn redraw(&mut self) -> Result<(), softbuffer::SoftBufferError> {
        let size = self.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Ok(());
        };
        let dims = (size.width as usize, size.height as usize);
        if dims != self.surface_size {
            self.surface.resize(w, h)?;
            self.surface_size = dims;
        }
        let mut buffer = self.surface.buffer_mut()?;
        self.view.render(&self.frame, dims, &mut buffer);
        if let Some(rect) = self
            .start
            .and_then(|start| Rect::clipped(start, self.cursor, dims))
        {
            rect.outline(&mut buffer, dims.0, 0x0000_ff00);
        }
        buffer.present()
    }

    fn finish_annotation(&mut self) {
        let Some(start) = self.start.take() else {
            return;
        };
        let dims = self.frame.size();
        let size = self.window.inner_size();
        let window = (size.width as usize, size.height as usize);
        let point = |p| self.view.image_point(p, dims, window);
        if let Some(rect) = Rect::clipped(point(start), point(self.cursor), dims) {
            self.frame.annotate(rect, 0x00ff_0000);
        }
        self.window.request_redraw();
    }

    fn copy(&self) -> Result<(), arboard::Error> {
        let (width, height) = self.frame.size();
        Clipboard::new()?.set_image(ImageData {
            width,
            height,
            bytes: self.frame.to_rgba().into(),
        })
    }

    fn mouse(&mut self, button: MouseButton, pressed: bool) {
        match button {
            MouseButton::Middle => self.panning = pressed,
            MouseButton::Left if self.drawing => {
                if pressed {
                    self.start = Some(self.cursor);
                } else {
                    self.finish_annotation();
                }
            }
            MouseButton::Left if pressed => {
                let now = Instant::now();
                if self
                    .last_click
                    .is_some_and(|last| now.duration_since(last) < Duration::from_millis(300))
                {
                    self.last_click = None;
                    self.view = View::default();
                    self.window.request_redraw();
                } else {
                    self.last_click = Some(now);
                    if let Err(e) = self.window.drag_window() {
                        eprintln!("Window drag failed: {e}");
                    }
                }
            }
            MouseButton::Right if pressed && !self.drawing => {
                self.pinned = !self.pinned;
                self.window.set_window_level(if self.pinned {
                    WindowLevel::AlwaysOnTop
                } else {
                    WindowLevel::Normal
                });
                self.update_title();
            }
            _ => {}
        }
    }

    /// 只有视图或标注变化时才主动请求重绘。
    pub(crate) fn handle(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.redraw() {
                    eprintln!("Preview redraw failed: {e}");
                }
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && !event.repeat =>
            {
                match event.logical_key.as_ref() {
                    Key::Character("s") => {
                        if let Err(e) = self.copy() {
                            eprintln!("Copy failed: {e}");
                        }
                    }
                    Key::Character("r") => {
                        self.drawing = !self.drawing;
                        self.start = None;
                        self.last_click = None;
                        self.update_title();
                        self.window.request_redraw();
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseInput { button, state, .. } => {
                self.mouse(button, state == ElementState::Pressed)
            }
            WindowEvent::CursorMoved { position, .. } => {
                let cursor = (position.x as i32, position.y as i32);
                if self.panning {
                    self.view.translate(
                        (cursor.0 - self.cursor.0) as f64,
                        (cursor.1 - self.cursor.1) as f64,
                    );
                }
                self.cursor = cursor;
                if self.panning || self.start.is_some() {
                    self.window.request_redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64,
                    MouseScrollDelta::PixelDelta(p) => p.y / 40.0,
                };
                if steps.is_finite() && steps != 0.0 {
                    self.view.zoom(steps);
                    self.window.request_redraw();
                }
            }
            WindowEvent::Resized(_) => self.window.request_redraw(),
            WindowEvent::Focused(false) => {
                self.panning = false;
                if self.start.take().is_some() {
                    self.window.request_redraw();
                }
            }
            _ => {}
        }
    }
}
