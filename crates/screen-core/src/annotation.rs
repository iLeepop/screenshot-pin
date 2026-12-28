//! 手动和程序标注共用原图坐标。历史只保存指令和文字蒙版。
use crate::{Frame, Rect};

/// 坐标单位为原图像素，颜色为 0xRRGGBB。矩形右、下边界不包含在内。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Annotation {
    Ellipse {
        rect: Rect,
        color: u32,
    },
    Line {
        from: (i32, i32),
        to: (i32, i32),
        color: u32,
    },
    Rectangle {
        rect: Rect,
        color: u32,
    },
    Arrow {
        from: (i32, i32),
        to: (i32, i32),
        color: u32,
    },
    Text {
        at: (i32, i32),
        text: String,
        color: u32,
    },
}

/// 每批标注一次提交、一次撤销。
#[derive(Debug, Clone)]
pub enum Edit {
    Add(Vec<Annotation>),
    Undo,
    Redo,
    Clear,
}

/// 平台文字光栅化后的灰度覆盖率。
pub struct TextMask {
    pub width: usize,
    pub alpha: Vec<u8>,
}

impl TextMask {
    /// 文字按画布边界裁剪，保留抗锯齿。
    pub fn paint(&self, dst: &mut [u32], stride: usize, at: (i32, i32), color: u32) {
        if self.width == 0 || stride == 0 {
            return;
        }
        for (y, row) in self.alpha.chunks(self.width).enumerate() {
            let py = at.1 as i64 + y as i64;
            if py < 0 || py >= (dst.len() / stride) as i64 {
                continue;
            }
            for (x, &coverage) in row.iter().enumerate() {
                let px = at.0 as i64 + x as i64;
                if px < 0 || px >= stride as i64 || coverage == 0 {
                    continue;
                }
                let out = &mut dst[py as usize * stride + px as usize];
                let a = coverage as u32;
                let mix = |shift: u32| {
                    ((((*out >> shift) & 255) * (255 - a) + ((color >> shift) & 255) * a + 127)
                        / 255)
                        << shift
                };
                *out = mix(16) | mix(8) | mix(0);
            }
        }
    }
}

/// 绘制两像素粗的线段和按长度缩放的箭头。
pub fn draw_arrow(dst: &mut [u32], stride: usize, from: (i32, i32), to: (i32, i32), color: u32) {
    draw_segment(dst, stride, from, to, color, true);
}

fn draw_segment(
    dst: &mut [u32],
    stride: usize,
    from: (i32, i32),
    to: (i32, i32),
    color: u32,
    arrow: bool,
) {
    if stride == 0 || from == to {
        return;
    }
    let height = dst.len() / stride;
    let dx = to.0 as f64 - from.0 as f64;
    let dy = to.1 as f64 - from.1 as f64;
    let length = dx.hypot(dy);
    let (ux, uy) = (dx / length, dy / length);
    let head = (length * 0.38).min(16.0);
    let mut line = |start: (i32, i32)| {
        let dx = to.0 as f64 - start.0 as f64;
        let dy = to.1 as f64 - start.1 as f64;
        let steps = dx.abs().max(dy.abs()).max(1.0) as usize;
        if steps > stride.max(height) + 32 {
            return;
        }
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            let x = (start.0 as f64 + dx * t).round() as i64;
            let y = (start.1 as f64 + dy * t).round() as i64;
            for py in y..=y + 1 {
                for px in x..=x + 1 {
                    if (px as usize) < stride && (py as usize) < height {
                        dst[py as usize * stride + px as usize] = color & 0xffffff;
                    }
                }
            }
        }
    };
    line(from);
    if !arrow {
        return;
    }
    for side in [-0.48, 0.48] {
        line((
            (to.0 as f64 - head * (ux + side * uy)).round() as i32,
            (to.1 as f64 - head * (uy - side * ux)).round() as i32,
        ));
    }
}

// 沿两个轴分别采样，避免扁长椭圆在两端出现断点。
fn ellipse(frame: &mut Frame, rect: Rect, color: u32) {
    let rx = (rect.right - rect.left - 1) as f64 / 2.0;
    let ry = (rect.bottom - rect.top - 1) as f64 / 2.0;
    if rx == 0.0 || ry == 0.0 {
        frame.annotate(rect, color & 0xffffff);
        return;
    }
    let cx = rect.left as f64 + rx;
    let cy = rect.top as f64 + ry;
    let mut plot = |x: f64, y: f64| {
        frame.pixels[y.round() as usize * frame.width + x.round() as usize] = color & 0xffffff;
    };
    for x in rect.left..rect.right {
        let dy = ry * (1.0 - ((x as f64 - cx) / rx).powi(2)).sqrt();
        plot(x as f64, cy - dy);
        plot(x as f64, cy + dy);
    }
    for y in rect.top..rect.bottom {
        let dx = rx * (1.0 - ((y as f64 - cy) / ry).powi(2)).sqrt();
        plot(cx - dx, y as f64);
        plot(cx + dx, y as f64);
    }
}

type Batch = Vec<(Annotation, Option<TextMask>)>;

/// 原图永不修改。第一笔提交后才分配合成缓存，缩放和复制共用这份结果。
pub struct Document {
    original: Frame,
    composite: Option<Frame>,
    history: Vec<Batch>,
    cursor: usize,
}

impl Document {
    /// 创建空标注文档。
    pub fn new(original: Frame) -> Self {
        Self {
            original,
            composite: None,
            history: Vec::new(),
            cursor: 0,
        }
    }

    /// 获取无标注原图。
    pub fn original(&self) -> &Frame {
        &self.original
    }

    /// 获取已提交的合成画面，不含工具栏和输入草稿。
    pub fn image(&self) -> &Frame {
        self.composite.as_ref().unwrap_or(&self.original)
    }

    /// 获取最近一次清空后的有效指令。
    pub fn annotations(&self) -> impl Iterator<Item = &Annotation> {
        let start = self.history[..self.cursor]
            .iter()
            .rposition(Vec::is_empty)
            .map_or(0, |i| i + 1);
        self.history[start..self.cursor]
            .iter()
            .flatten()
            .map(|(mark, _)| mark)
    }

    /// 完整验证并准备一批标注，失败时保留历史和当前图像。
    pub fn edit(
        &mut self,
        edit: Edit,
        raster: impl Fn(&str) -> Result<TextMask, String>,
    ) -> Result<(), String> {
        let (w, h) = self.original.size();
        let inside = |(x, y): (i32, i32)| (x as usize) < w && (y as usize) < h;
        let undo = matches!(edit, Edit::Undo);
        match edit {
            Edit::Undo => self.cursor = self.cursor.checked_sub(1).ok_or("没有可以撤销的标注")?,
            Edit::Redo if self.cursor < self.history.len() => self.cursor += 1,
            Edit::Redo => return Err("没有可以重做的标注".into()),
            edit => {
                let mut batch = Vec::new();
                if let Edit::Add(marks) = edit {
                    if marks.is_empty() || marks.len() > 128 {
                        return Err("每次提交 1 至 128 条标注".into());
                    }
                    for mark in marks {
                        let mask = match &mark {
                            Annotation::Rectangle { rect, .. }
                            | Annotation::Ellipse { rect, .. }
                                if rect.left < rect.right
                                    && rect.top < rect.bottom
                                    && rect.right <= w
                                    && rect.bottom <= h =>
                            {
                                None
                            }
                            Annotation::Arrow { from, to, .. }
                            | Annotation::Line { from, to, .. }
                                if from != to && inside(*from) && inside(*to) =>
                            {
                                None
                            }
                            Annotation::Text { at, text, .. }
                                if inside(*at)
                                    && !text.trim().is_empty()
                                    && text.chars().count() <= 256
                                    && !text.chars().any(char::is_control) =>
                            {
                                Some(raster(text)?)
                            }
                            _ => return Err("标注越界、为空或文字格式无效".into()),
                        };
                        batch.push((mark, mask));
                    }
                } else if self.annotations().next().is_none() {
                    return Ok(());
                }
                self.history.truncate(self.cursor);
                self.history.push(batch);
                self.cursor += 1;
            }
        }
        self.rebuild(undo);
        Ok(())
    }

    fn rebuild(&mut self, undo: bool) {
        let active = &self.history[..self.cursor];
        // 新增和重做只叠加最后一批，撤销时从最近一次清空开始重放。
        let start = if undo {
            active.iter().rposition(Vec::is_empty).map_or(0, |i| i + 1)
        } else if active.last().is_some_and(Vec::is_empty) {
            self.cursor
        } else {
            self.cursor - 1
        };
        if start == self.cursor {
            self.composite = None;
            return;
        }
        let mut frame = if let Some(mut frame) = self.composite.take() {
            if undo {
                frame.pixels.copy_from_slice(&self.original.pixels);
            }
            frame
        } else {
            self.original.clone()
        };
        for (mark, mask) in active[start..].iter().flatten() {
            match mark {
                Annotation::Ellipse { rect, color } => ellipse(&mut frame, *rect, *color),
                Annotation::Line { from, to, color } => {
                    draw_segment(&mut frame.pixels, frame.width, *from, *to, *color, false)
                }
                Annotation::Rectangle { rect, color } => frame.annotate(*rect, color & 0xffffff),
                Annotation::Arrow { from, to, color } => {
                    draw_arrow(&mut frame.pixels, frame.width, *from, *to, *color)
                }
                Annotation::Text { at, color, .. } => {
                    if let Some(mask) = mask {
                        mask.paint(&mut frame.pixels, frame.width, *at, *color);
                    }
                }
            }
        }
        self.composite = Some(frame);
    }
}
