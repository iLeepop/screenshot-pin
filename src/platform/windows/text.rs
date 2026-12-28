//! 使用 Windows 字体生成文字覆盖率，显示和导出复用同一蒙版。
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use screen_core::TextMask;
use windows::Win32::{
    Foundation::{COLORREF, SIZE},
    Graphics::Gdi::{
        ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateCompatibleDC,
        CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, FW_SEMIBOLD, GdiFlush, GetTextExtentPoint32W, HBITMAP, HDC, HFONT,
        OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor, TRANSPARENT, TextOutW,
    },
};
use windows::core::w;

struct Canvas {
    dc: HDC,
    font: HFONT,
    bitmap: HBITMAP,
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // 先释放内存 DC，确保其中的字体和位图不再被选中。
        unsafe {
            let _ = DeleteDC(self.dc);
            if !self.font.is_invalid() {
                let _ = DeleteObject(self.font.into());
            }
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap.into());
            }
        }
    }
}

/// 返回单行文字的灰度蒙版，单位是原图物理像素。
pub(crate) fn raster(text: &str, height: i32) -> Result<TextMask, String> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    let dc = unsafe { CreateCompatibleDC(None) };
    if dc.is_invalid() {
        return Err("无法创建文字画布".into());
    }
    let mut canvas = Canvas {
        dc,
        font: HFONT::default(),
        bitmap: HBITMAP::default(),
    };
    canvas.font = unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            DEFAULT_PITCH.0 as u32,
            w!("Microsoft YaHei UI"),
        )
    };
    if canvas.font.is_invalid() || unsafe { SelectObject(dc, canvas.font.into()) }.is_invalid() {
        return Err("无法选择字体".into());
    }
    let mut size = SIZE::default();
    if !unsafe { GetTextExtentPoint32W(dc, &wide, &mut size) }.as_bool()
        || !(1..=16384).contains(&size.cx)
        || !(1..=256).contains(&size.cy)
    {
        return Err("无法测量文字".into());
    }
    let width = size.cx + 2;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -size.cy,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = ptr::null_mut();
    canvas.bitmap =
        unsafe { CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) }
            .map_err(|e| e.to_string())?;
    if bits.is_null() || unsafe { SelectObject(dc, canvas.bitmap.into()) }.is_invalid() {
        return Err("无法绘制文字".into());
    }
    let count = (width * size.cy) as usize;
    // SAFETY: 32 位顶向下 DIB 每行恰好 width*4 字节，位图在读取结束前由 canvas 保活。
    unsafe {
        ptr::write_bytes(bits.cast::<u32>(), 0, count);
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0xffffff));
        if !TextOutW(dc, 0, 0, &wide).as_bool() || !GdiFlush().as_bool() {
            return Err("文字绘制失败".into());
        }
    }
    let pixels = unsafe { std::slice::from_raw_parts(bits.cast::<u32>(), count) };
    Ok(TextMask {
        width: width as usize,
        alpha: pixels.iter().map(|p| *p as u8).collect(),
    })
}
