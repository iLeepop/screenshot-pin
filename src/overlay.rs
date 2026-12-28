use std::ops::ControlFlow;
use std::rc::Rc;
use std::sync::Arc;

use screen_core::{Frame, Rect};
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::ActiveEventLoop,
    window::{Fullscreen, Window},
};

use crate::render::Renderer;

type Selection = (Frame, (i32, i32));

/// 一次截图的冻结画面和当前选区。
pub(crate) struct OverlayWindow {
    pub(crate) window: Rc<Window>,
    renderer: Renderer,
    frame: Arc<Frame>,
    cursor: Option<(i32, i32)>,
    start: Option<(i32, i32)>,
    origin: (i32, i32),
}

impl OverlayWindow {
    /// 将捕获时的物理像素与主显示器对齐。
    pub(crate) fn new(
        event_loop: &ActiveEventLoop,
        frame: Arc<Frame>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let monitor = event_loop
            .primary_monitor()
            .ok_or("Primary monitor unavailable")?;
        let size = monitor.size();
        let pos = monitor.position();
        if (size.width as usize, size.height as usize) != frame.size() {
            return Err("Display changed during capture".into());
        }
        let attrs = Window::default_attributes()
            .with_title("sspin")
            .with_decorations(false)
            .with_transparent(false)
            .with_fullscreen(Some(Fullscreen::Borderless(Some(monitor))))
            .with_position(pos)
            .with_visible(false)
            .with_resizable(false);
        let window = Rc::new(event_loop.create_window(attrs)?);
        let renderer = Renderer::new(&window, &frame)?;
        let mut overlay = Self {
            window,
            renderer,
            frame,
            cursor: None,
            start: None,
            origin: (pos.x, pos.y),
        };
        overlay.redraw()?;
        overlay.window.set_visible(true);
        overlay.window.request_redraw();
        Ok(overlay)
    }

    fn selection(&self) -> Option<Rect> {
        Rect::clipped(self.start?, self.cursor?, self.frame.size())
    }

    fn redraw(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let rect = self.selection();
        self.renderer.draw(&self.window, &self.frame, rect)
    }

    /// 松开左键时结束框选，空选区不创建预览。
    pub(crate) fn handle(&mut self, event: WindowEvent) -> ControlFlow<Option<Selection>> {
        match event {
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.redraw() {
                    eprintln!("Overlay redraw failed: {e}");
                    return ControlFlow::Break(None);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = Some((position.x as i32, position.y as i32));
                if self.start.is_some() {
                    self.window.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                if state == ElementState::Pressed {
                    self.start = self.cursor;
                } else {
                    return ControlFlow::Break(self.selection().map(|rect| {
                        let pos = (
                            self.origin.0 + rect.left as i32,
                            self.origin.1 + rect.top as i32,
                        );
                        (self.frame.crop(rect), pos)
                    }));
                }
            }
            _ => {}
        }
        ControlFlow::Continue(())
    }
}
