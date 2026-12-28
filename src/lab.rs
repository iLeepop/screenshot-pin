//! 工作线程上的按需取图与模型调用。不会自动采集桌面或启动网络服务。
use std::sync::Arc;

use crate::annotations::{AnnotationClient, Frame, Layer, PreviewId, Rect};
pub use crate::platform::{capture_display, displays};
pub use sayhand_core::{Vision, parse};

/// 当前显示器信息，原点相对于虚拟桌面。
#[derive(Debug, Clone, Copy)]
pub struct Display {
    pub id: u32,
    pub origin: (i32, i32),
    pub size: (u32, u32),
    pub primary: bool,
}

/// 一次采集的物理像素与所属屏幕。
#[derive(Clone)]
pub struct Capture {
    pub id: u32,
    pub origin: (i32, i32),
    pub frame: Arc<Frame>,
}

impl Capture {
    /// 将屏幕内像素转换为带符号的虚拟桌面坐标。
    pub fn desktop_point(&self, (x, y): (usize, usize)) -> Option<(i32, i32)> {
        let (w, h) = self.frame.size();
        if x >= w || y >= h {
            return None;
        }
        Some((
            self.origin.0.checked_add_unsigned(x.try_into().ok()?)?,
            self.origin.1.checked_add_unsigned(y.try_into().ok()?)?,
        ))
    }

    /// 比较两次按需采样。显示器或布局发生变化时也需要重新分析。
    pub fn changed_since(&self, previous: &Self) -> bool {
        self.id != previous.id
            || self.origin != previous.origin
            || self.frame.size() != previous.frame.size()
            || self.frame.pixels() != previous.frame.pixels()
    }
}

impl AnnotationClient {
    /// 在工作线程分析指定贴图原图或其局部。模型仅接收所选区域，结果按原 ID 提交。
    pub fn analyze(
        &self,
        id: PreviewId,
        region: Option<Rect>,
        prompt: &str,
        model: &dyn Vision,
    ) -> Result<(), String> {
        let frame = self.snapshot(id, Layer::Original)?;
        let bounds = frame.bounds();
        let region = region.unwrap_or(bounds);
        if region.left >= region.right
            || region.top >= region.bottom
            || region.right > bounds.right
            || region.bottom > bounds.bottom
        {
            return Err("分析区域超出原图".into());
        }
        let image = if region == bounds {
            frame
        } else {
            frame.crop(region)
        };
        let json = model.annotate(prompt, &image)?;
        self.edit(id, parse(&json, region)?)
    }
}

#[cfg(test)]
mod tests {
    use super::Capture;
    use screen_core::Frame;
    use std::sync::Arc;

    #[test]
    fn negative_origin_and_screen_changes() {
        let a = Capture {
            id: 1,
            origin: (-2, -10),
            frame: Arc::new(Frame::from_rgba(2, &[0; 16])),
        };
        assert_eq!(a.desktop_point((1, 1)), Some((-1, -9)));
        assert_eq!(a.desktop_point((2, 0)), None);
        let mut b = a.clone();
        assert!(!b.changed_since(&a));
        b.id = 2;
        assert!(b.changed_since(&a));
        b.id = 1;
        b.frame = Arc::new(Frame::from_rgba(2, &[255; 16]));
        assert!(b.changed_since(&a));
    }
}
