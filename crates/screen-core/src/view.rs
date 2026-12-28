use crate::Frame;

const BACKGROUND: u32 = 0x0020_2020;
const MIN_SCALE: f64 = 0.01;
const MAX_SCALE: f64 = 256.0;

/// 平移量以窗口中心为原点，改变窗口大小不会丢失当前观察位置。
pub struct View {
    scale: f64,
    pan: (f64, f64),
    columns: Vec<usize>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            scale: 1.0,
            pan: (0.0, 0.0),
            columns: Vec::new(),
        }
    }
}

impl View {
    /// 围绕窗口中心缩放，保留中心对应的图像坐标。
    pub fn zoom(&mut self, steps: f64) {
        if steps.is_finite() {
            self.scale = (self.scale * 1.1_f64.powf(steps)).clamp(MIN_SCALE, MAX_SCALE);
        }
    }

    /// 按窗口物理像素移动。
    pub fn translate(&mut self, dx: f64, dy: f64) {
        self.pan.0 += dx / self.scale;
        self.pan.1 += dy / self.scale;
    }

    fn origin(&self, image: (usize, usize), window: (usize, usize)) -> (f64, f64) {
        (
            window.0 as f64 * 0.5 - (image.0 as f64 * 0.5 - self.pan.0) * self.scale,
            window.1 as f64 * 0.5 - (image.1 as f64 * 0.5 - self.pan.1) * self.scale,
        )
    }

    /// 将原图上的文字输入位置投影到窗口。
    pub fn window_point(
        &self,
        p: (i32, i32),
        image: (usize, usize),
        window: (usize, usize),
    ) -> (i32, i32) {
        let (x, y) = self.origin(image, window);
        (
            (x + p.0 as f64 * self.scale).round() as i32,
            (y + p.1 as f64 * self.scale).round() as i32,
        )
    }

    /// 将标注坐标反投影到原图。
    pub fn image_point(
        &self,
        p: (i32, i32),
        image: (usize, usize),
        window: (usize, usize),
    ) -> (i32, i32) {
        (
            ((p.0 as f64 - window.0 as f64 * 0.5) / self.scale + image.0 as f64 * 0.5 - self.pan.0)
                .floor() as i32,
            ((p.1 as f64 - window.1 as f64 * 0.5) / self.scale + image.1 as f64 * 0.5 - self.pan.1)
                .floor() as i32,
        )
    }

    /// 遍历可见目标像素，放大时复用相同的扫描行，不分配放大后的整图。
    pub fn render(&mut self, frame: &Frame, window: (usize, usize), dst: &mut [u32]) {
        let (w, h) = window;
        assert_eq!(dst.len(), w * h);
        let (iw, ih) = frame.size();
        let (ox, oy) = self.origin(frame.size(), window);
        let scale = self.scale;
        // 按目标像素中心采样。极小的贴图至少保留一个可见像素。
        let bounds = |origin: f64, length: usize, limit: usize| {
            let start = (origin - 0.5).ceil();
            let end = (origin + length as f64 * scale - 0.5)
                .ceil()
                .max(start + 1.0);
            ((start as usize).min(limit), (end as usize).min(limit))
        };
        let (left, right) = bounds(ox, iw, w);
        let (top, bottom) = bounds(oy, ih, h);
        if left == right || top == bottom {
            dst.fill(BACKGROUND);
            return;
        }

        let sample = |d: usize, origin: f64, length: usize| {
            (((d as f64 + 0.5 - origin) / scale) as usize).min(length - 1)
        };
        self.columns.clear();
        if scale != 1.0 {
            self.columns
                .extend((left..right).map(|x| sample(x, ox, iw)));
        }
        dst[..top * w].fill(BACKGROUND);
        dst[bottom * w..].fill(BACKGROUND);
        let mut last = None;
        for y in top..bottom {
            let sy = sample(y, oy, ih);
            let start = y * w;
            if last == Some(sy) {
                dst.copy_within(start - w..start, start);
                continue;
            }
            last = Some(sy);
            let row = &mut dst[start..start + w];
            row[..left].fill(BACKGROUND);
            row[right..].fill(BACKGROUND);
            let visible = &mut row[left..right];
            let src = &frame.pixels[sy * iw..(sy + 1) * iw];
            if scale == 1.0 {
                let x = sample(left, ox, iw).min(iw - visible.len());
                visible.copy_from_slice(&src[x..x + visible.len()]);
            } else {
                for (pixel, &x) in visible.iter_mut().zip(&self.columns) {
                    *pixel = src[x];
                }
            }
        }
    }
}
