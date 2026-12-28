//! 所属弹窗只显示预乘 BGRA，输入仍通过 winit 的事件循环分发。
use std::{mem::size_of, ptr};

use windows::Win32::{
    Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
    Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC,
        CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetMonitorInfoW, HBITMAP, HDC,
        MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ScreenToClient, SelectObject,
    },
    UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetCursorPos, GetWindowLongW, GetWindowRect, SW_HIDE, SW_SHOWNOACTIVATE,
        SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongW, SetWindowPos, ShowWindow,
        ULW_ALPHA, UpdateLayeredWindow, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    },
};
use winit::{
    dpi::PhysicalSize,
    event_loop::ActiveEventLoop,
    platform::windows::WindowAttributesExtWindows,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Window, WindowId},
};

fn hwnd(window: &Window) -> Result<HWND, String> {
    let RawWindowHandle::Win32(raw) = window.window_handle().map_err(|e| e.to_string())?.as_raw()
    else {
        return Err("需要 Windows 窗口句柄".into());
    };
    Ok(HWND(raw.hwnd.get() as *mut _))
}

/// 返回窗口外框和所在显示器的工作区，均为屏幕物理坐标。
pub(crate) fn toolbar_bounds(owner: &Window) -> Result<([i32; 4], [i32; 4]), String> {
    let handle = hwnd(owner)?;
    let mut rect = RECT::default();
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: 调用期间 owner 存活，输出结构由当前线程持有。
    unsafe {
        GetWindowRect(handle, &mut rect).map_err(|e| e.to_string())?;
        let monitor = MonitorFromWindow(handle, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info)
            .ok()
            .map_err(|e| e.to_string())?;
    }
    let bounds = |r: RECT| [r.left, r.top, r.right, r.bottom];
    Ok((bounds(rect), bounds(info.rcWork)))
}

struct Bitmap {
    dc: HDC,
    image: HBITMAP,
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        // 先释放 DC，解除位图选中状态。
        unsafe {
            let _ = DeleteDC(self.dc);
            if !self.image.is_invalid() {
                let _ = DeleteObject(self.image.into());
            }
        }
    }
}

/// 工具窗口由 PreviewWindow 持有并先于所属窗口释放。
pub(crate) struct ToolbarWindow {
    window: Window,
    handle: HWND,
}

impl ToolbarWindow {
    pub fn new(
        events: &ActiveEventLoop,
        owner: &Window,
        size: (usize, usize),
    ) -> Result<Self, String> {
        let attrs = Window::default_attributes()
            .with_owner_window(hwnd(owner)?.0 as isize)
            .with_skip_taskbar(true)
            .with_visible(false)
            .with_active(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_inner_size(PhysicalSize::new(size.0 as u32, size.1 as u32));
        let window = events.create_window(attrs).map_err(|e| e.to_string())?;
        let handle = hwnd(&window)?;
        let flags = (WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 as i32;
        // SAFETY: 在创建线程上修改自己的隐藏窗口，保留已有扩展样式。
        unsafe {
            let style = GetWindowLongW(handle, GWL_EXSTYLE);
            SetWindowLongW(handle, GWL_EXSTYLE, style | flags);
            if GetWindowLongW(handle, GWL_EXSTYLE) & flags != flags {
                return Err("无法设置工具栏窗口样式".into());
            }
        }
        Ok(Self { window, handle })
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub fn show(&self, visible: bool) {
        // 避免激活工具栏，键盘和输入法继续由预览窗口接收。
        unsafe {
            let _ = ShowWindow(
                self.handle,
                if visible { SW_SHOWNOACTIVATE } else { SW_HIDE },
            );
        }
    }

    pub fn move_to(&self, (x, y): (i32, i32)) -> Result<(), String> {
        unsafe {
            SetWindowPos(
                self.handle,
                None,
                x,
                y,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE,
            )
        }
        .map_err(|e| e.to_string())
    }

    pub fn cursor(&self) -> Result<(i32, i32), String> {
        let mut p = POINT::default();
        unsafe {
            GetCursorPos(&mut p).map_err(|e| e.to_string())?;
            ScreenToClient(self.handle, &mut p)
                .ok()
                .map_err(|e| e.to_string())?;
        }
        Ok((p.x, p.y))
    }

    /// 工具状态、布局改变或恢复显示时上传，拖动时复用系统缓存的位图。
    pub fn present(&self, (w, h): (usize, usize), pixels: &[u32]) -> Result<(), String> {
        if w == 0
            || h == 0
            || w > i32::MAX as usize
            || h > i32::MAX as usize
            || w.checked_mul(h) != Some(pixels.len())
        {
            return Err("工具栏缓冲区尺寸无效".into());
        }
        let size = SIZE {
            cx: w as i32,
            cy: h as i32,
        };
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.is_invalid() {
            return Err("创建工具栏画布失败".into());
        }
        let mut bitmap = Bitmap {
            dc,
            image: HBITMAP::default(),
        };
        let mut bits = ptr::null_mut();
        // SAFETY: 32 位自顶向下 DIB 行宽恰好为 w*4，资源保留到提交返回。
        unsafe {
            bitmap.image = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .map_err(|e| e.to_string())?;
            if bits.is_null() || SelectObject(dc, bitmap.image.into()).is_invalid() {
                return Err("选择工具栏位图失败".into());
            }
            ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), pixels.len());
            UpdateLayeredWindow(
                self.handle,
                None,
                None,
                Some(&size),
                Some(dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
            .map_err(|e| e.to_string())
        }
    }
}

#[cfg(test)]
impl ToolbarWindow {
    pub(crate) fn verify(
        &self,
        owner: &Window,
        position: (i32, i32),
        size: (usize, usize),
    ) -> Result<(), String> {
        use windows::Win32::UI::WindowsAndMessaging::{
            GW_OWNER, GetForegroundWindow, GetWindow, IsWindowVisible,
        };
        let (rect, _) = toolbar_bounds(&self.window)?;
        assert_eq!((rect[0], rect[1]), position);
        assert_eq!(
            (rect[2] - rect[0], rect[3] - rect[1]),
            (size.0 as i32, size.1 as i32)
        );
        let expected = hwnd(owner)?;
        assert_ne!(self.id(), owner.id());
        assert_eq!(
            unsafe { GetWindow(self.handle, GW_OWNER) }.map_err(|e| e.to_string())?,
            expected
        );
        let flags = (WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 as i32;
        assert_eq!(
            unsafe { GetWindowLongW(self.handle, GWL_EXSTYLE) } & flags,
            flags
        );
        if std::env::var_os("SSPIN_TEST_POPUP").is_some() {
            let before = unsafe { GetForegroundWindow() };
            self.show(true);
            let visible = unsafe { IsWindowVisible(self.handle) }.as_bool();
            let after = unsafe { GetForegroundWindow() };
            self.show(false);
            assert!(visible);
            assert_eq!(before, after);
            assert!(!unsafe { IsWindowVisible(self.handle) }.as_bool());
        }
        Ok(())
    }
}
