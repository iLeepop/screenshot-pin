//! 截图与贴图共用的物理像素坐标和图像操作。
mod annotation;
pub use annotation::{Annotation, Document, Edit, TextMask, draw_arrow};
mod selection;
mod view;
pub use view::View;

/// 裁剪后的半开矩形，右边和下边不包含在选区内。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

impl Rect {
    /// 支持反向拖动，丢弃空选区。
    pub fn clipped(a: (i32, i32), b: (i32, i32), size: (usize, usize)) -> Option<Self> {
        let x = |v: i32| (v.max(0) as usize).min(size.0);
        let y = |v: i32| (v.max(0) as usize).min(size.1);
        let left = x(a.0.min(b.0));
        let right = x(a.0.max(b.0));
        let top = y(a.1.min(b.1));
        let bottom = y(a.1.max(b.1));
        (left < right && top < bottom).then_some(Self {
            left,
            top,
            right,
            bottom,
        })
    }

    /// 在已裁剪的范围内绘制一像素边框。
    pub fn outline(self, dst: &mut [u32], stride: usize, color: u32) {
        for y in self.top..self.bottom {
            let row = &mut dst[y * stride + self.left..y * stride + self.right];
            if y == self.top || y + 1 == self.bottom {
                row.fill(color);
            } else {
                row[0] = color;
                row[row.len() - 1] = color;
            }
        }
    }
}

/// 不透明桌面图像，沿用 softbuffer 的 0x00RRGGBB 排列。
#[derive(Clone, Debug)]
pub struct Frame {
    width: usize,
    pixels: Vec<u32>,
}

impl Frame {
    /// 仅在采集边界转换一次 RGBA，保留原始颜色。
    pub fn from_rgba(width: usize, rgba: &[u8]) -> Self {
        assert!(width > 0 && !rgba.is_empty() && rgba.len().is_multiple_of(width * 4));
        let pixels = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| u32::from_le_bytes([p[2], p[1], p[0], 0]))
            .collect();
        Self { width, pixels }
    }

    /// 图像宽高，单位为物理像素。
    pub fn size(&self) -> (usize, usize) {
        (self.width, self.pixels.len() / self.width)
    }

    /// 只在复制到剪贴板时生成 RGBA 数据。
    pub fn to_rgba(&self) -> Vec<u8> {
        self.pixels
            .iter()
            .flat_map(|p| {
                let [b, g, r, _] = p.to_le_bytes();
                [r, g, b, 255]
            })
            .collect()
    }

    /// 只读 0x00RRGGBB 像素，供原生渲染器直接上传。
    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    /// 逐行恢复选区内的原始颜色，边框只出现在显示缓冲区。
    pub fn reveal(&self, dst: &mut [u32], rect: Rect) {
        for y in rect.top..rect.bottom {
            let range = y * self.width + rect.left..y * self.width + rect.right;
            dst[range.clone()].copy_from_slice(&self.pixels[range]);
        }
    }

    /// 只复制选区，预览窗口无需持有整张桌面。
    pub fn crop(&self, rect: Rect) -> Self {
        let width = rect.right - rect.left;
        let mut pixels = Vec::with_capacity(width * (rect.bottom - rect.top));
        for y in rect.top..rect.bottom {
            pixels.extend_from_slice(
                &self.pixels[y * self.width + rect.left..y * self.width + rect.right],
            );
        }
        Self { width, pixels }
    }

    /// 在原图上写入边框，复制到剪贴板时保留标注。
    pub fn annotate(&mut self, rect: Rect, color: u32) {
        rect.outline(&mut self.pixels, self.width, color);
    }
}

#[cfg(test)]
mod tests;
