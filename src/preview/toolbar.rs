use image::{RgbaImage, imageops};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tool {
    Move,
    Rectangle,
    Arrow,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Button {
    Select(Tool),
    Color(u32),
    Undo,
    Redo,
    Clear,
    Copy,
}

const RED: u32 = 0xff0000;
const BUTTONS: [Button; 12] = [
    Button::Select(Tool::Move),
    Button::Select(Tool::Rectangle),
    Button::Select(Tool::Arrow),
    Button::Select(Tool::Text),
    Button::Color(0xffffff),
    Button::Color(0),
    Button::Color(RED),
    Button::Color(0x00ff00),
    Button::Undo,
    Button::Redo,
    Button::Clear,
    Button::Copy,
];

impl Button {
    fn icon(self, size: u32) -> Result<Option<RgbaImage>, String> {
        let bytes: &[u8] = match self {
            Self::Select(Tool::Move) => include_bytes!("../../asset/toolbar/move.png"),
            Self::Select(Tool::Rectangle) => include_bytes!("../../asset/toolbar/rect.png"),
            Self::Select(Tool::Arrow) => include_bytes!("../../asset/toolbar/arrow.png"),
            Self::Select(Tool::Text) => include_bytes!("../../asset/toolbar/text.png"),
            Self::Undo | Self::Redo => include_bytes!("../../asset/toolbar/reset.png"),
            Self::Clear => include_bytes!("../../asset/toolbar/clear.png"),
            Self::Copy => include_bytes!("../../asset/toolbar/copy.png"),
            Self::Color(_) => return Ok(None),
        };
        let mut icon = image::load_from_memory(bytes)
            .map_err(|e| e.to_string())?
            .into_rgba8();
        if self == Self::Redo {
            imageops::flip_horizontal_in_place(&mut icon);
        }
        Ok(Some(imageops::resize(
            &icon,
            size,
            size,
            imageops::FilterType::Nearest,
        )))
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Select(Tool::Move) => "移动 V",
            Self::Select(Tool::Rectangle) => "矩形 R",
            Self::Select(Tool::Arrow) => "箭头 A",
            Self::Select(Tool::Text) => "文字 T",
            Self::Color(0xffffff) => "白色",
            Self::Color(0) => "黑色",
            Self::Color(RED) => "红色",
            Self::Color(_) => "绿色",
            Self::Undo => "撤销 Ctrl+Z",
            Self::Redo => "重做 Ctrl+Y",
            Self::Clear => "清空标注",
            Self::Copy => "复制 Ctrl+C",
        }
    }
}

pub(super) struct Toolbar {
    pub tool: Tool,
    pub color: u32,
    pub hover: Option<Button>,
    pub visible: bool,
    scale: f64,
    side: usize,
    gap: usize,
    icons: Vec<Option<RgbaImage>>,
}

impl Toolbar {
    pub fn new(dpi: f64) -> Result<Self, String> {
        let scale = dpi.clamp(0.5, 2.5);
        let size = (4.0 * scale).round() as u32 * 4;
        Ok(Self {
            scale,
            tool: Tool::Move,
            color: RED,
            hover: None,
            visible: true,
            side: (16.0 * scale).round() as usize * 2,
            gap: (4.0 * scale).round() as usize,
            icons: BUTTONS
                .iter()
                .map(|b| b.icon(size))
                .collect::<Result<_, _>>()?,
        })
    }

    /// 高 DPI 竖屏也要容纳整排按钮。只在实际布局改变时重建图标。
    pub fn fit(&mut self, dpi: f64, width: usize) -> Result<bool, String> {
        let mut scale = dpi.clamp(1.0, 2.5);
        while scale > 0.5 {
            let side = (16.0 * scale).round() as usize * 2;
            let gap = (4.0 * scale).round() as usize;
            if Self::row_width(side, gap) <= width {
                break;
            }
            scale = (scale - 0.125).max(0.5);
        }
        if self.scale == scale {
            return Ok(false);
        }
        let mut next = Self::new(scale)?;
        next.tool = self.tool;
        next.color = self.color;
        next.visible = self.visible;
        *self = next;
        Ok(true)
    }

    fn row_width(side: usize, gap: usize) -> usize {
        side * BUTTONS.len() + gap * (BUTTONS.len() + 7)
    }

    pub fn size(&self) -> (usize, usize) {
        (self.width(), self.height())
    }

    pub fn width(&self) -> usize {
        Self::row_width(self.side, self.gap)
    }

    pub fn height(&self) -> usize {
        self.side + 2 * self.gap
    }

    // 绘制和点击共用同一布局，每四个按钮一组。
    pub fn origin(&self, i: usize, (w, h): (usize, usize)) -> (usize, usize) {
        let x = w.saturating_sub(self.width()) / 2
            + 2 * self.gap
            + i * (self.side + self.gap)
            + (i / 4) * 2 * self.gap;
        (x, h.saturating_sub(self.height()) + self.gap)
    }

    pub fn hit(&self, p: (i32, i32), canvas: (usize, usize)) -> Option<Button> {
        let (x, y) = (usize::try_from(p.0).ok()?, usize::try_from(p.1).ok()?);
        if !self.visible || x >= canvas.0 || y >= canvas.1 {
            return None;
        }
        BUTTONS.iter().enumerate().find_map(|(i, b)| {
            let (left, top) = self.origin(i, canvas);
            (left + self.side <= canvas.0
                && top + self.side <= canvas.1
                && (left..left + self.side).contains(&x)
                && (top..top + self.side).contains(&y))
            .then_some(*b)
        })
    }

    pub fn draw(&self, dst: &mut [u32], canvas: (usize, usize)) {
        if !self.visible {
            return;
        }
        let (w, h) = canvas;
        // 从透明像素开始合成，输出 UpdateLayeredWindow 所需的预乘颜色。
        let panel = blend(0, 0xdce0e5, 184);
        // 在同一底色上叠灰，避免深色桌面恰好把底板混成选中项的颜色。
        let active = blend(panel, 0x252525, 64);
        dst.fill(panel);
        let r = self.side / 2;
        for (i, &button) in BUTTONS.iter().enumerate() {
            let (left, top) = self.origin(i, canvas);
            if left + self.side > w || top + self.side > h {
                continue;
            }
            let selected =
                button == Button::Select(self.tool) || button == Button::Color(self.color);
            if selected {
                for y in top..top + self.side {
                    dst[y * w + left..][..self.side].fill(active);
                }
            }
            if let Button::Color(color) = button {
                let inset = self.gap + 1;
                for y in top + inset..top + self.side - inset {
                    dst[y * w + left + inset..][..self.side - 2 * inset].fill(0xff000000 | color);
                }
            }
            if let Some(icon) = &self.icons[i] {
                let pad = r - icon.width() as usize / 2;
                for (x, y, p) in icon.enumerate_pixels() {
                    let dst = &mut dst[(top + pad + y as usize) * w + left + pad + x as usize];
                    let [r, g, b, a] = p.0;
                    *dst = blend(*dst, u32::from_be_bytes([0, r, g, b]), a);
                }
            }
        }
    }
}

fn blend(bg: u32, fg: u32, alpha: u8) -> u32 {
    let a = u32::from(alpha);
    let channel = |shift: u32| {
        (((fg >> shift & 255) * a + (bg >> shift & 255) * (255 - a) + 127) / 255) << shift
    };
    let opacity = a + ((bg >> 24) * (255 - a) + 127) / 255;
    (opacity << 24) | channel(16) | channel(8) | channel(0)
}

#[cfg(test)]
mod tests {
    use super::{BUTTONS, Button, Toolbar};

    #[test]
    fn narrow_monitor_keeps_selection() {
        let mut bar = Toolbar::new(2.5).unwrap();
        bar.color = 0;
        bar.tool = super::Tool::Text;
        assert!(bar.fit(2.5, 640).unwrap());
        assert!(bar.width() <= 640);
        assert!(!bar.fit(2.5, 640).unwrap());
        assert!(bar.fit(2.5, 1600).unwrap());
        assert_eq!(bar.width(), 1150);
        assert_eq!(bar.color, 0);
        assert_eq!(bar.tool, super::Tool::Text);
    }

    #[test]
    fn palette_and_translucent_panel() {
        for dpi in [1.0, 1.25, 1.5, 2.0, 2.5] {
            let mut bar = Toolbar::new(dpi).unwrap();
            let dims = (bar.width() + 32, bar.height() + 8);
            let mut pixels = vec![0; dims.0 * dims.1];
            bar.hover = Some(BUTTONS[1]);
            bar.draw(&mut pixels, dims);
            let panel = pixels[0];
            assert_eq!(panel, 0xb89fa2a5);
            let (x, y) = bar.origin(0, dims);
            let active = pixels[y * dims.0 + x];
            for background in [0, 128, 255] {
                let over = |p: u32| (p & 255) + (255 - (p >> 24)) * background / 255;
                assert!(over(panel) + 16 < 255);
                assert!(over(active) + 24 < over(panel));
            }
            for (i, b) in BUTTONS.iter().enumerate() {
                let (x, y) = bar.origin(i, dims);
                assert_eq!(bar.hit(((x + 10) as i32, (y + 10) as i32), dims), Some(*b));
                assert_eq!(pixels[y * dims.0 + x - 1], panel);
                assert_eq!(bar.hit((x as i32 - 1, y as i32), dims), None);
                let bg = if i == 0 || i == 6 { active } else { panel };
                for dy in 0..bar.side {
                    for dx in 0..bar.side {
                        if dx.min(dy).min(bar.side - 1 - dx).min(bar.side - 1 - dy) <= bar.gap {
                            assert_eq!(pixels[(y + dy) * dims.0 + x + dx], bg);
                        }
                    }
                }
                if (4..8).contains(&i) {
                    let color = [0xffffff, 0, 0xff0000, 0x00ff00][i - 4];
                    assert_eq!(*b, Button::Color(color));
                    let color = color | 0xff000000;
                    let d = bar.gap + 1;
                    assert_eq!(pixels[(y + d) * dims.0 + x + d], color);
                    assert_eq!(
                        pixels[(y + bar.side - d - 1) * dims.0 + x + bar.side - d - 1],
                        color
                    );
                }
            }
            bar.visible = false;
            pixels.fill(42);
            bar.draw(&mut pixels, dims);
            assert!(pixels.iter().all(|&v| v == 42));
            let (x, y) = bar.origin(4, dims);
            assert_eq!(bar.hit((x as i32 + 10, y as i32 + 10), dims), None);
        }
    }
}
