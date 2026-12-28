//! 选择渲染后端。初始化或提交失败时沿用冻结帧切换到软件渲染。
use std::num::NonZeroU32;
use std::rc::Rc;

use screen_core::{Frame, Rect};
use softbuffer::{Context, Surface};
use winit::window::Window;

/// 由平台实现的选区绘制接口。原图只在创建时上传，后续只传选区。
pub(crate) trait NativeOverlay {
    fn draw(&mut self, selection: Option<Rect>) -> Result<(), Box<dyn std::error::Error>>;
}

/// 一次框选期间使用的渲染器。
pub(crate) enum Renderer {
    Native(Box<dyn NativeOverlay>),
    Software {
        surface: Surface<Rc<Window>, Rc<Window>>,
        previous: Option<Rect>,
    },
}

impl Renderer {
    /// 根据构建配置和本机图形能力选择后端。
    pub(crate) fn new(
        window: &Rc<Window>,
        frame: &Frame,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        match crate::platform::native_overlay(window, frame) {
            Ok(Some(renderer)) => return Ok(Self::Native(renderer)),
            Ok(None) => {}
            Err(e) => eprintln!("Native renderer unavailable, using softbuffer: {e}"),
        }
        Self::software(window, frame)
    }

    fn software(window: &Rc<Window>, frame: &Frame) -> Result<Self, Box<dyn std::error::Error>> {
        let context = Context::new(window.clone())?;
        let mut surface = Surface::new(&context, window.clone())?;
        let (w, h) = frame.size();
        surface.resize(
            NonZeroU32::new(w.try_into()?).ok_or("Zero width")?,
            NonZeroU32::new(h.try_into()?).ok_or("Zero height")?,
        )?;
        Ok(Self::Software {
            surface,
            previous: None,
        })
    }

    /// 绘制选区。设备丢失时释放旧资源，下一次截图重新尝试原生后端。
    pub(crate) fn draw(
        &mut self,
        window: &Rc<Window>,
        frame: &Frame,
        selection: Option<Rect>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if let Self::Native(renderer) = self {
            match renderer.draw(selection) {
                Ok(()) => return Ok(()),
                Err(e) => eprintln!("Native present failed, using softbuffer: {e}"),
            }
            *self = Self::software(window, frame)?;
        }
        if let Self::Software { surface, previous } = self {
            let mut buffer = surface.buffer_mut()?;
            let preserved = buffer.age() == 1;
            frame.paint_selection(&mut buffer, preserved, *previous, selection);
            buffer.present()?;
            *previous = selection;
        }
        Ok(())
    }
}
