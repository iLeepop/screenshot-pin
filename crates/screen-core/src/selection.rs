use crate::{Frame, Rect};

impl Rect {
    /// 返回自身减去另一矩形后的非重叠区域，最多四块。
    pub fn excluding(self, other: Option<Self>) -> impl Iterator<Item = Self> {
        let Self {
            left: l,
            top: t,
            right: r,
            bottom: b,
        } = self;
        let other = other.unwrap_or(Self {
            right: l,
            bottom: t,
            ..self
        });
        let x0 = other.left.clamp(l, r);
        let x1 = other.right.clamp(l, r);
        let y0 = other.top.clamp(t, b);
        let y1 = other.bottom.clamp(t, b);
        [
            (l, t, r, y0),
            (l, y1, r, b),
            (l, y0, x0, y1),
            (x1, y0, r, y1),
        ]
        .into_iter()
        .filter(|&(left, top, right, bottom)| left < right && top < bottom)
        .map(|(left, top, right, bottom)| Self {
            left,
            top,
            right,
            bottom,
        })
    }

    /// 边框完全位于选区内部，细小选区也不会越界。
    pub fn border(self) -> impl Iterator<Item = Self> {
        let inner = (self.right - self.left > 2 && self.bottom - self.top > 2).then(|| Self {
            left: self.left + 1,
            top: self.top + 1,
            right: self.right - 1,
            bottom: self.bottom - 1,
        });
        self.excluding(inner)
    }
}

impl Frame {
    /// 全屏区域，使用物理像素的半开坐标。
    pub fn bounds(&self) -> Rect {
        let (right, bottom) = self.size();
        Rect {
            left: 0,
            top: 0,
            right,
            bottom,
        }
    }

    fn darken(&self, dst: &mut [u32], area: Rect) {
        for y in area.top..area.bottom {
            let range = y * self.width + area.left..y * self.width + area.right;
            for (out, src) in dst[range.clone()].iter_mut().zip(&self.pixels[range]) {
                *out = (src & 0x00fe_fefe) >> 1;
            }
        }
    }

    /// 缓冲区已失效时重绘整帧，否则仅更新选区变化部分和边框。
    pub fn paint_selection(
        &self,
        dst: &mut [u32],
        preserved: bool,
        previous: Option<Rect>,
        current: Option<Rect>,
    ) {
        if !preserved {
            for area in self.bounds().excluding(current) {
                self.darken(dst, area);
            }
            if let Some(rect) = current {
                self.reveal(dst, rect);
            }
        } else {
            if previous == current {
                return;
            }
            if let Some(old) = previous {
                for edge in old.border() {
                    self.reveal(dst, edge);
                }
                for area in old.excluding(current) {
                    self.darken(dst, area);
                }
            }
            if let Some(new) = current {
                for area in new.excluding(previous) {
                    self.reveal(dst, area);
                }
            }
        }
        if let Some(rect) = current {
            rect.outline(dst, self.width, 0x00ff_ffff);
        }
    }
}
