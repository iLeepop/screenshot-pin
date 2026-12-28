use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use arboard::{Clipboard, ImageData};
use chrono::Local;
use screen_core::{Annotation, Document, Edit, Frame, Rect, TextMask, View, draw_arrow};
use softbuffer::{Context, Surface};
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, OwnedDisplayHandle},
    keyboard::{Key, NamedKey},
    window::{Icon, Window, WindowLevel},
};

mod toolbar;
mod toolbar_layout;
use toolbar::{Button, Tool, Toolbar};

use crate::{
    annotations::{Layer, PreviewId, PreviewInfo},
    platform,
};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct Input {
    at: (i32, i32),
    text: String,
    composing: String,
    mask: Option<TextMask>,
}

/// 每个贴图窗口独立持有裁剪后的原图和视图状态。
pub(crate) struct PreviewWindow {
    pub(crate) toolbar_window: platform::ToolbarWindow,
    pub(crate) window: Rc<Window>,
    surface: Surface<OwnedDisplayHandle, Rc<Window>>,
    surface_size: (usize, usize),
    pub(crate) id: PreviewId,
    document: Document,
    bar: Toolbar,
    input: Option<Input>,
    ctrl: bool,
    view: View,
    title: String,
    pinned: bool,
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
            .with_title(&title)
            .with_window_icon(Some(icon.clone()))
            .with_min_inner_size(PhysicalSize::new(32_u32, 32_u32))
            .with_inner_size(PhysicalSize::new(w.max(32) as u32, h.max(32) as u32))
            .with_position(PhysicalPosition::new(pos.0, pos.1))
            .with_visible(false)
            .with_resizable(true);
        let window =
            Rc::new(event_loop.create_window(crate::platform::preview_attributes(attrs, icon))?);
        platform::fit_preview(&window, pos);
        let bar = Toolbar::new(window.scale_factor())?;
        let toolbar_window = platform::ToolbarWindow::new(event_loop, &window, bar.size())?;
        let context = Context::new(event_loop.owned_display_handle())?;
        let surface = Surface::new(&context, window.clone())?;
        let mut preview = Self {
            toolbar_window,
            window,
            surface,
            surface_size: (0, 0),
            id: PreviewId(NEXT_ID.fetch_add(1, Ordering::Relaxed)),
            document: Document::new(frame),
            bar,
            input: None,
            ctrl: false,
            view: View::default(),
            title,
            pinned: false,
            start: None,
            cursor: (0, 0),
            panning: false,
            last_click: None,
        };
        preview.redraw()?;
        preview.sync_toolbar(true)?;
        preview.window.set_visible(!cfg!(test));
        preview.toolbar_window.show(!cfg!(test));
        Ok(preview)
    }

    pub(crate) fn info(&self) -> PreviewInfo {
        PreviewInfo {
            id: self.id,
            title: self.title.clone(),
            size: self.document.original().size(),
            annotations: self.document.annotations().cloned().collect(),
        }
    }

    pub(crate) fn snapshot(&self, layer: Layer) -> Frame {
        match layer {
            Layer::Original => self.document.original(),
            Layer::Annotated => self.document.image(),
        }
        .clone()
    }

    pub(crate) fn edit(&mut self, edit: Edit) -> Result<(), String> {
        self.document.edit(edit, |s| platform::raster(s, 20))?;
        self.window.request_redraw();
        Ok(())
    }

    fn update_title(&self) {
        let mode = if let Some(button) = self.bar.hover {
            button.hint()
        } else if self.input.is_some() {
            "输入文字 · Enter 确认 / Esc 取消"
        } else {
            match self.bar.tool {
                Tool::Move => "",
                Tool::Rectangle => "[矩形]",
                Tool::Arrow => "[箭头]",
                Tool::Text => "[文字] 单击定位",
            }
        };
        let pin = if self.pinned { " [PIN]" } else { "" };
        self.window
            .set_title(&format!("{}  {mode}{pin}", self.title));
    }

    fn canvas(&self) -> (usize, usize) {
        let size = self.window.inner_size();
        (size.width as usize, size.height as usize)
    }

    fn point(&self, p: (i32, i32)) -> (i32, i32) {
        self.view
            .image_point(p, self.document.image().size(), self.canvas())
    }

    fn redraw(&mut self) -> Result<(), softbuffer::SoftBufferError> {
        let size = self.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Ok(());
        };
        let canvas = (size.width as usize, size.height as usize);
        if self.surface_size != canvas {
            self.surface.resize(w, h)?;
            self.surface_size = canvas;
        }
        let mut buffer = self.surface.buffer_mut()?;
        let dst = &mut buffer[..];
        self.view.render(self.document.image(), canvas, dst);
        if let Some(start) = self.start {
            if self.bar.tool == Tool::Arrow {
                draw_arrow(dst, canvas.0, start, self.cursor, self.bar.color);
            } else if let Some(rect) = Rect::clipped(start, self.cursor, canvas) {
                rect.outline(dst, canvas.0, self.bar.color);
            }
        }
        if let Some(input) = &self.input {
            let p = self
                .view
                .window_point(input.at, self.document.image().size(), canvas);
            if let Some(mask) = &input.mask {
                let x = p.0.min(canvas.0 as i32 - mask.width as i32);
                let y =
                    p.1.min(canvas.1 as i32 - (mask.alpha.len() / mask.width) as i32)
                        .max(0);
                mask.paint(dst, canvas.0, (x + 1, y + 1), 0x101010);
                mask.paint(dst, canvas.0, (x, y), self.bar.color);
            }
        }

        buffer.present()
    }

    fn finish_shape(&mut self) -> Result<(), String> {
        let Some(start) = self.start.take() else {
            return Ok(());
        };
        self.window.request_redraw();
        let (a, b) = (self.point(start), self.point(self.cursor));
        let color = self.bar.color;
        let dims = self.document.image().size();
        let mark = match self.bar.tool {
            Tool::Rectangle => {
                let Some(rect) = Rect::clipped(a, b, dims) else {
                    return Ok(());
                };
                Annotation::Rectangle { rect, color }
            }
            Tool::Arrow => {
                let to = (
                    b.0.clamp(0, dims.0 as i32 - 1),
                    b.1.clamp(0, dims.1 as i32 - 1),
                );
                if a == to {
                    return Ok(());
                }
                Annotation::Arrow { from: a, to, color }
            }
            _ => return Ok(()),
        };
        self.edit(Edit::Add(vec![mark]))
    }

    fn refresh_input(&mut self) -> Result<(), String> {
        if let Some(input) = &mut self.input {
            let label = format!("{}{}|", input.text, input.composing);
            input.mask = Some(platform::raster(&label, 20)?);
            let (x, y) =
                self.view
                    .window_point(input.at, self.document.image().size(), self.canvas());
            self.window
                .set_ime_cursor_area(PhysicalPosition::new(x, y), PhysicalSize::new(1, 24));
            self.window.request_redraw();
        }
        Ok(())
    }

    fn append_text(&mut self, s: &str) -> Result<(), String> {
        if let Some(input) = &mut self.input {
            let remaining = 256 - input.text.chars().count();
            input
                .text
                .extend(s.chars().filter(|c| !c.is_control()).take(remaining));
            input.composing.clear();
        }
        self.refresh_input()
    }

    fn finish_text(&mut self) -> Result<(), String> {
        if let Some(input) = &self.input
            && !input.text.trim().is_empty()
        {
            let mark = Annotation::Text {
                at: input.at,
                text: input.text.clone(),
                color: self.bar.color,
            };
            self.edit(Edit::Add(vec![mark]))?;
        }
        self.cancel_draft();
        Ok(())
    }

    /// Escape 优先取消未提交的编辑。
    pub(crate) fn cancel_draft(&mut self) -> bool {
        let input = self.input.take();
        let shape = self.start.take();
        let active = input.is_some() || shape.is_some();
        if active {
            self.window.set_ime_allowed(false);
            self.update_title();
            self.window.request_redraw();
        }
        active
    }

    fn copy(&self) -> Result<(), arboard::Error> {
        let image = self.document.image();
        let (width, height) = image.size();
        Clipboard::new()?.set_image(ImageData {
            width,
            height,
            bytes: image.to_rgba().into(),
        })
    }

    fn action(&mut self, button: Button) -> Result<(), String> {
        self.finish_text()?;
        self.last_click = None;
        let previous = (self.bar.tool, self.bar.color);
        match button {
            Button::Select(tool) => self.bar.tool = tool,
            Button::Color(color) => self.bar.color = color,
            Button::Undo => self.edit(Edit::Undo)?,
            Button::Redo => self.edit(Edit::Redo)?,
            Button::Clear => self.edit(Edit::Clear)?,
            Button::Copy => self.copy().map_err(|e| e.to_string())?,
        }
        self.update_title();
        if previous != (self.bar.tool, self.bar.color) {
            self.paint_toolbar()?;
        }
        Ok(())
    }

    fn sync_toolbar(&mut self, repaint: bool) -> Result<(), String> {
        if !self.bar.visible || self.window.is_minimized() == Some(true) {
            return Ok(());
        }
        let (outer, area) = platform::toolbar_bounds(&self.window)?;
        let dpi = self.window.scale_factor();
        let gap = (8.0 * dpi).round() as i32;
        let changed = self.bar.fit(dpi, (area[2] - area[0]) as usize)?;
        self.toolbar_window
            .move_to(toolbar_layout::position(outer, area, self.bar.size(), gap))?;
        if changed {
            self.update_title();
        }
        if repaint || changed {
            self.paint_toolbar()?;
        }
        Ok(())
    }

    fn paint_toolbar(&self) -> Result<(), String> {
        if !self.bar.visible {
            return Ok(());
        }
        let size = self.bar.size();
        let mut pixels = vec![0; size.0 * size.1];
        self.bar.draw(&mut pixels, size);
        self.toolbar_window.present(size, &pixels)
    }

    fn toggle_toolbar(&mut self) -> Result<(), String> {
        self.bar.visible = !self.bar.visible;
        self.bar.hover = None;
        self.update_title();
        if self.bar.visible {
            self.sync_toolbar(true)?;
        }
        self.toolbar_window.show(self.bar.visible && !cfg!(test));
        Ok(())
    }

    fn toolbar_click(&mut self, point: (i32, i32)) -> Result<(), String> {
        if let Some(button) = self.bar.hit(point, self.bar.size()) {
            self.action(button)?;
        }
        Ok(())
    }

    /// 工具栏使用独立的客户区坐标，不能覆盖预览画布的鼠标状态。
    pub(crate) fn handle_toolbar(&mut self, event: WindowEvent) {
        if let Err(e) = self.process_toolbar(event) {
            eprintln!("Toolbar: {e}");
            self.window.set_title(&format!("{} · {e}", self.title));
        }
    }

    fn process_toolbar(&mut self, event: WindowEvent) -> Result<(), String> {
        let hover = match event {
            WindowEvent::CursorMoved { position, .. } => self
                .bar
                .hit((position.x as i32, position.y as i32), self.bar.size()),
            WindowEvent::CursorLeft { .. } => None,
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Pressed,
                ..
            } => {
                return self.toolbar_click(self.toolbar_window.cursor()?);
            }
            WindowEvent::CloseRequested if self.bar.visible => return self.toggle_toolbar(),
            WindowEvent::ScaleFactorChanged {
                mut inner_size_writer,
                ..
            } => {
                let (w, h) = self.bar.size();
                inner_size_writer
                    .request_inner_size(PhysicalSize::new(w as u32, h as u32))
                    .map_err(|e| e.to_string())?;
                return Ok(());
            }
            _ => return Ok(()),
        };
        if self.bar.hover != hover {
            self.bar.hover = hover;
            self.update_title();
        }
        Ok(())
    }

    fn mouse(&mut self, button: MouseButton, pressed: bool) -> Result<(), String> {
        if !pressed {
            if button == MouseButton::Middle {
                self.panning = false;
            }
            if button == MouseButton::Left {
                self.finish_shape()?;
            }
            return Ok(());
        }
        match button {
            MouseButton::Middle if self.start.is_none() && self.input.is_none() => {
                self.panning = true
            }
            MouseButton::Right => {
                self.pinned = !self.pinned;
                self.window.set_window_level(if self.pinned {
                    WindowLevel::AlwaysOnTop
                } else {
                    WindowLevel::Normal
                });
                self.update_title();
            }
            MouseButton::Left if self.bar.tool == Tool::Move => {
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
                    self.window.drag_window().map_err(|e| e.to_string())?;
                }
            }
            MouseButton::Left if !self.panning => {
                self.finish_text()?;
                let at = self.point(self.cursor);
                let (w, h) = self.document.image().size();
                if self.bar.tool != Tool::Rectangle && (at.0 as usize >= w || at.1 as usize >= h) {
                    return Ok(());
                }
                if self.bar.tool == Tool::Text {
                    self.input = Some(Input {
                        at,
                        text: String::new(),
                        composing: String::new(),
                        mask: None,
                    });
                    self.window.set_ime_allowed(true);
                    self.refresh_input()?;
                    self.update_title();
                } else {
                    self.start = Some(self.cursor);
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn key(&mut self, event: KeyEvent) -> Result<(), String> {
        if self.input.is_some() {
            if self.input.as_ref().is_some_and(|i| !i.composing.is_empty()) {
                return Ok(());
            }
            match event.logical_key.as_ref() {
                Key::Named(NamedKey::Enter) => self.finish_text()?,
                Key::Named(NamedKey::Backspace) => {
                    if let Some(input) = &mut self.input {
                        input.text.pop();
                    }
                    self.refresh_input()?;
                }
                Key::Character("v") if self.ctrl => {
                    let s = Clipboard::new()
                        .and_then(|mut c| c.get_text())
                        .map_err(|e| e.to_string())?;
                    self.append_text(&s)?;
                }
                _ if !self.ctrl => {
                    if let Some(s) = event.text {
                        self.append_text(&s)?;
                    }
                }
                _ => {}
            }
            return Ok(());
        }
        if event.repeat {
            return Ok(());
        }
        if event.logical_key == Key::Named(NamedKey::Tab) {
            return self.toggle_toolbar();
        }
        let Key::Character(key) = event.logical_key.as_ref() else {
            return Ok(());
        };
        if self.ctrl && key.eq_ignore_ascii_case("v") && self.start.is_none() {
            let json = Clipboard::new()
                .and_then(|mut c| c.get_text())
                .map_err(|e| e.to_string())?;
            let edit = sayhand_core::parse(&json, self.document.original().bounds())?;
            self.edit(edit)?;
            self.update_title();
            return Ok(());
        }
        let action = match (self.ctrl, key) {
            (true, "z") => Button::Undo,
            (true, "y") => Button::Redo,
            (false, "s") | (true, "c") => Button::Copy,
            (false, "r") => Button::Select(if self.bar.tool == Tool::Rectangle {
                Tool::Move
            } else {
                Tool::Rectangle
            }),
            (false, "a") => Button::Select(Tool::Arrow),
            (false, "t") => Button::Select(Tool::Text),
            (false, "v") => Button::Select(Tool::Move),
            _ => return Ok(()),
        };
        self.action(action)
    }

    pub(crate) fn handle(&mut self, event: WindowEvent) {
        if let Err(e) = self.process(event) {
            eprintln!("Preview: {e}");
            self.window.set_title(&format!("{} · {e}", self.title));
        }
    }

    fn process(&mut self, event: WindowEvent) -> Result<(), String> {
        match event {
            WindowEvent::RedrawRequested => self.redraw().map_err(|e| e.to_string())?,
            WindowEvent::ModifiersChanged(m) => self.ctrl = m.state().control_key(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.key(event)?
            }
            WindowEvent::Ime(Ime::Commit(s)) if self.input.is_some() => self.append_text(&s)?,
            WindowEvent::Ime(Ime::Preedit(s, _)) => {
                if let Some(input) = &mut self.input {
                    input.composing = s;
                    self.refresh_input()?;
                }
            }
            WindowEvent::MouseInput { button, state, .. } => {
                self.mouse(button, state == ElementState::Pressed)?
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
            WindowEvent::MouseWheel { delta, .. }
                if self.input.is_none() && self.start.is_none() =>
            {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64,
                    MouseScrollDelta::PixelDelta(p) => p.y / 40.0,
                };
                if steps.is_finite() && steps != 0.0 {
                    self.view.zoom(steps);
                    self.window.request_redraw();
                }
            }
            WindowEvent::Moved(_) => self.sync_toolbar(false)?,
            WindowEvent::ScaleFactorChanged { .. } | WindowEvent::Resized(_) => {
                self.sync_toolbar(false)?;
                self.window.request_redraw();
            }
            WindowEvent::Focused(false) => {
                self.ctrl = false;
                self.panning = false;
                if self.start.take().is_some() {
                    self.window.request_redraw();
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
impl PreviewWindow {
    /// 重放工具栏与中文输入，和程序标注的像素结果进行比较。
    pub(crate) fn check_manual_input(&mut self) -> Result<(), String> {
        self.toggle_toolbar()?;
        self.toolbar_click((10, 10))?;
        self.toggle_toolbar()?;
        for pos in [(80, 80), (130, 100)] {
            self.window
                .set_outer_position(PhysicalPosition::new(pos.0, pos.1));
            self.process(WindowEvent::Moved(PhysicalPosition::new(pos.0, pos.1)))?;
            let (outer, area) = platform::toolbar_bounds(&self.window)?;
            let gap = (8.0 * self.window.scale_factor()).round() as i32;
            let target = toolbar_layout::position(outer, area, self.bar.size(), gap);
            self.toolbar_window
                .verify(&self.window, target, self.bar.size())?;
        }
        let canvas = self.canvas();
        let image = self.document.image().size();
        for (index, from, to) in [
            (1, (20, 20), (110, 100)),
            (2, (150, 120), (220, 180)),
            (3, (250, 30), (250, 30)),
        ] {
            let (x, y) = self.bar.origin(index, self.bar.size());
            self.toolbar_click((x as i32 + 10, y as i32 + 10))?;
            self.cursor = self.view.window_point(from, image, canvas);
            self.mouse(MouseButton::Left, true)?;
            self.cursor = self.view.window_point(to, image, canvas);
            self.mouse(MouseButton::Left, false)?;
            if index == 3 {
                self.process(WindowEvent::Ime(Ime::Commit("你好".into())))?;
                self.finish_text()?;
            }
        }
        self.redraw().map_err(|e| e.to_string())?;
        assert_eq!(self.document.annotations().count(), 3);
        Ok(())
    }
}
