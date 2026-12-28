//! 运行 cargo run --example annotate。先从托盘退出已有的 sspin 实例。
use sspin::annotations::{Annotation, AnnotationClient, Edit, Frame, Layer, Rect};

fn annotate(client: AnnotationClient) -> Result<(), String> {
    // 可将这张空白画布替换为已有截图的 RGBA 数据。
    let frame = Frame::from_rgba(720, &vec![255; 720 * 360 * 4]);
    let id = client.open(frame, (180, 160))?;
    client.edit(
        id,
        Edit::Add(vec![
            Annotation::Rectangle {
                rect: Rect {
                    left: 80,
                    top: 125,
                    right: 300,
                    bottom: 235,
                },
                color: 0x18a0fb,
            },
            Annotation::Arrow {
                from: (465, 105),
                to: (309, 171),
                color: 0xff4545,
            },
            Annotation::Text {
                at: (454, 66),
                text: "请检查这里".into(),
                color: 0x153854,
            },
        ]),
    )?;
    let image = client.snapshot(id, Layer::Annotated)?;
    println!("已完成标注，图片尺寸为 {:?}", image.size());
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    sspin::run_with(|client| {
        if let Err(error) = annotate(client) {
            eprintln!("{error}");
        }
    })
}
