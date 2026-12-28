//! Lab 的模型边界。仅生成贴图标注，不依赖窗口、网络或系统输入。
use screen_core::{Annotation, Edit, Frame, Rect};
use serde::Deserialize;

/// 模型适配器在工作线程运行，返回与本地导入相同的 JSON。
pub trait Vision {
    /// 根据用户指令和指定图像生成标注。
    fn annotate(&self, prompt: &str, image: &Frame) -> Result<String, String>;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    size: Option<[u32; 2]>,
    actions: Vec<Action>,
}

#[derive(Deserialize)]
#[serde(tag = "name", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Draw {
        shape: Shape,
        points: [[u32; 2]; 2],
        color: Option<String>,
        text: Option<String>,
    },
    Label {
        x: u32,
        y: u32,
        text: String,
        color: Option<String>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Shape {
    Box,
    Circle,
    Arrow,
    Line,
}

fn ink(value: Option<&str>) -> Result<u32, String> {
    Ok(match value.unwrap_or("auto") {
        "auto" | "violet" => 0x7c5cff,
        "red" => 0xff453a,
        "orange" => 0xff9f0a,
        "yellow" => 0xffd60a,
        "green" => 0x30d158,
        "blue" => 0x0a84ff,
        "pink" => 0xff3791,
        "white" => 0xffffff,
        "black" => 0x141418,
        "gray" => 0x8e8e93,
        _ => return Err("未知标注颜色".into()),
    })
}

/// 将完整图或裁剪区域内的模型坐标映射回原图。两端像素对齐。
pub fn parse(json: &str, region: Rect) -> Result<Edit, String> {
    if json.len() > 128 * 1024 {
        return Err("标注数据超过 128 KiB".into());
    }
    if region.left >= region.right
        || region.top >= region.bottom
        || region.right > i32::MAX as usize
        || region.bottom > i32::MAX as usize
    {
        return Err("无效的图像区域".into());
    }
    let batch: Batch = serde_json::from_str(json)
        .map_err(|e| format!("标注格式错误 · 第 {} 行第 {} 列", e.line(), e.column()))?;
    if !(1..=128).contains(&batch.actions.len()) {
        return Err("需要 1 至 128 个动作".into());
    }
    let w = (region.right - region.left) as u32;
    let h = (region.bottom - region.top) as u32;
    let [sw, sh] = batch.size.unwrap_or([w, h]);
    let axis = |v: u32, src: u32, dst: u32, offset: usize| -> Result<i32, String> {
        if v >= src {
            return Err("坐标超出输入图像".into());
        }
        let span = u64::from(src - 1);
        // 单像素输入在该轴上对应目标区域中心。
        let pos = (u64::from(v) * u64::from(dst - 1) + span / 2)
            .checked_div(span)
            .unwrap_or(u64::from(dst / 2));
        Ok(offset as i32 + pos as i32)
    };
    let point = |[x, y]: [u32; 2]| -> Result<_, String> {
        Ok((axis(x, sw, w, region.left)?, axis(y, sh, h, region.top)?))
    };
    let mut marks = Vec::new();
    for action in batch.actions {
        match action {
            Action::Label { x, y, text, color } => marks.push(Annotation::Text {
                at: point([x, y])?,
                text,
                color: ink(color.as_deref())?,
            }),
            Action::Draw {
                shape,
                points: [a, b],
                color,
                text,
            } => {
                let color = ink(color.as_deref())?;
                let from = point(a)?;
                let to = point(b)?;
                let rect = Rect {
                    left: from.0.min(to.0) as usize,
                    top: from.1.min(to.1) as usize,
                    right: from.0.max(to.0) as usize + 1,
                    bottom: from.1.max(to.1) as usize + 1,
                };
                if from == to
                    || (matches!(shape, Shape::Box | Shape::Circle)
                        && (from.0 == to.0 || from.1 == to.1))
                {
                    return Err("图形尺寸过小".into());
                }
                marks.push(match shape {
                    Shape::Box => Annotation::Rectangle { rect, color },
                    Shape::Circle => Annotation::Ellipse { rect, color },
                    Shape::Line => Annotation::Line { from, to, color },
                    Shape::Arrow => Annotation::Arrow { from, to, color },
                });
                if let Some(text) = text {
                    marks.push(Annotation::Text {
                        at: (rect.left as i32, rect.top as i32),
                        text,
                        color,
                    });
                }
            }
        }
        if marks.len() > 128 {
            return Err("每批最多 128 条标注".into());
        }
    }
    Ok(Edit::Add(marks))
}

#[cfg(test)]
mod tests;
