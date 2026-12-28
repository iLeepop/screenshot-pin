//! Direct2D 资源只在创建窗口的线程中使用，随单次截图释放。
use std::rc::Rc;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use screen_core::{Frame, Rect};
use windows::Win32::{
    Foundation::HWND,
    Graphics::{
        Direct2D::{
            Common::{
                D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
            },
            D2D1_ANTIALIAS_MODE_ALIASED, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
            D2D1_BITMAP_PROPERTIES, D2D1_FACTORY_TYPE_SINGLE_THREADED,
            D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES, D2D1CreateFactory,
            ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
        },
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    },
};
use winit::window::Window;

/// 每次框选只上传一张原图。窗口引用比依赖 HWND 的设备资源活得更久。
pub(crate) struct Direct2D {
    bitmap: ID2D1Bitmap,
    shade: ID2D1SolidColorBrush,
    white: ID2D1SolidColorBrush,
    target: ID2D1HwndRenderTarget,
    bounds: Rect,
    _window: Rc<Window>,
}

fn area(rect: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: rect.left as f32,
        top: rect.top as f32,
        right: rect.right as f32,
        bottom: rect.bottom as f32,
    }
}

impl Direct2D {
    /// 固定 96 DPI 使 1 DIP 对应 1 个截图物理像素，避免二次系统缩放。
    pub(crate) fn new(
        window: Rc<Window>,
        frame: &Frame,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let RawWindowHandle::Win32(handle) = window.window_handle()?.as_raw() else {
            return Err("Expected Win32 window".into());
        };
        let (w, h) = frame.size();
        let size = D2D_SIZE_U {
            width: w.try_into()?,
            height: h.try_into()?,
        };
        let pitch = size.width.checked_mul(4).ok_or("Invalid bitmap stride")?;
        let format = D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_IGNORE,
        };
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: format,
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd: HWND(handle.hwnd.get() as *mut _),
            pixelSize: size,
            ..Default::default()
        };
        let bitmap_props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: format,
            dpiX: 96.0,
            dpiY: 96.0,
        };
        // SAFETY: HWND 属于当前线程，Rc 在整个渲染目标生命周期内保活。
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let target = unsafe { factory.CreateHwndRenderTarget(&props, &hwnd_props)? };
        // SAFETY: Frame 保存连续的 w*h 个小端 0x00RRGGBB 像素，CreateBitmap 同步复制。
        let bitmap = unsafe {
            target.CreateBitmap(
                size,
                Some(frame.pixels().as_ptr().cast()),
                pitch,
                &bitmap_props,
            )?
        };
        let shade = unsafe {
            target.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    a: 0.5,
                    ..Default::default()
                },
                None,
            )?
        };
        let white = unsafe {
            target.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?
        };
        unsafe { target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED) };
        Ok(Self {
            target,
            bitmap,
            shade,
            white,
            bounds: frame.bounds(),
            _window: window,
        })
    }
}

impl crate::render::NativeOverlay for Direct2D {
    /// 绘制冻结画面、选区外围遮罩和内部一像素边线。
    fn draw(&mut self, selection: Option<Rect>) -> Result<(), Box<dyn std::error::Error>> {
        // SAFETY: 位图和画刷均由同一目标创建，绘制批次总以 EndDraw 结束。
        unsafe {
            self.target.BeginDraw();
            self.target.DrawBitmap(
                &self.bitmap,
                None,
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                None,
            );
            for rect in self.bounds.excluding(selection) {
                self.target.FillRectangle(&area(rect), &self.shade);
            }
            if let Some(rect) = selection {
                for edge in rect.border() {
                    self.target.FillRectangle(&area(edge), &self.white);
                }
            }
            self.target.EndDraw(None, None)?;
        }
        Ok(())
    }
}
