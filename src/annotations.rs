//! 进程内标注 API。所有窗口操作都经事件队列在主线程执行。
use std::collections::HashMap;
use std::sync::{Arc, mpsc};

use winit::{
    event_loop::{ActiveEventLoop, EventLoopProxy},
    window::WindowId,
};

use crate::{AppEvent, preview::PreviewWindow};
pub use screen_core::{Annotation, Document, Edit, Frame, Rect};

/// 本次运行内的窗口标识。关闭后失效，不会自动改投其他窗口。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PreviewId(pub(crate) u64);

/// 手动截图与程序创建的窗口使用相同的元数据。
#[derive(Debug, Clone)]
pub struct PreviewInfo {
    pub id: PreviewId,
    pub title: String,
    pub size: (usize, usize),
    pub annotations: Vec<Annotation>,
}

/// 指定需要读取的图层。
#[derive(Debug, Clone, Copy)]
pub enum Layer {
    Original,
    Annotated,
}

pub(crate) type Previews = HashMap<WindowId, PreviewWindow>;
pub(crate) type Request = Box<dyn FnOnce(&ActiveEventLoop, &mut Previews) + Send>;

/// 可克隆的后台调用句柄。方法会等待 UI 响应，只在工作线程使用。
#[derive(Clone)]
pub struct AnnotationClient(pub(crate) Arc<EventLoopProxy<AppEvent>>);

fn find(windows: &mut Previews, id: PreviewId) -> Result<&mut PreviewWindow, String> {
    windows
        .values_mut()
        .find(|p| p.id == id)
        .ok_or_else(|| "目标贴图已关闭".into())
}

impl AnnotationClient {
    fn call<T: Send + 'static>(
        &self,
        f: impl FnOnce(&ActiveEventLoop, &mut Previews) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let (tx, rx) = mpsc::channel();
        self.0
            .send_event(AppEvent::Annotation(Box::new(move |events, windows| {
                let _ = tx.send(f(events, windows));
            })))
            .map_err(|_| "窗口事件循环已停止")?;
        rx.recv().map_err(|_| "窗口请求已取消")?
    }

    /// 在指定桌面位置打开一张已有图像，返回稳定的窗口 ID。
    pub fn open(&self, frame: Frame, position: (i32, i32)) -> Result<PreviewId, String> {
        self.call(move |events, windows| {
            let preview = PreviewWindow::new(events, frame, position).map_err(|e| e.to_string())?;
            let id = preview.id;
            windows.insert(preview.window.id(), preview);
            Ok(id)
        })
    }

    /// 包括从托盘、热键及程序创建的所有贴图。
    pub fn list(&self) -> Result<Vec<PreviewInfo>, String> {
        self.call(|_, windows| {
            let mut info: Vec<_> = windows.values().map(PreviewWindow::info).collect();
            info.sort_by_key(|p| p.id.0);
            Ok(info)
        })
    }

    /// 添加一批标注、撤销、重做或清空。成功表示已提交并请求重绘。
    pub fn edit(&self, id: PreviewId, edit: Edit) -> Result<(), String> {
        self.call(move |_, windows| find(windows, id)?.edit(edit))
    }

    /// 读取原尺寸画面，不含工具栏、缩放和未确认的草稿。
    pub fn snapshot(&self, id: PreviewId, layer: Layer) -> Result<Frame, String> {
        self.call(move |_, windows| Ok(find(windows, id)?.snapshot(layer)))
    }
}

/// 与隐藏选区共用唯一的 winit 事件循环。工作线程通过正式 API 访问两个隐藏窗口。
#[cfg(test)]
pub(crate) fn test_hidden_windows(
    events: winit::event_loop::EventLoop<AppEvent>,
) -> Result<(), Box<dyn std::error::Error>> {
    struct Harness(Previews);
    impl winit::application::ApplicationHandler<AppEvent> for Harness {
        fn resumed(&mut self, _: &ActiveEventLoop) {}
        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: winit::event::WindowEvent) {
        }
        fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AppEvent) {
            match event {
                AppEvent::Annotation(request) => request(event_loop, &mut self.0),
                AppEvent::Exit => event_loop.exit(),
                _ => {}
            }
        }
    }
    let client = AnnotationClient(Arc::new(events.create_proxy()));
    let worker = std::thread::spawn(move || {
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check_client(&client)));
        let _ = client.0.send_event(AppEvent::Exit);
        result.expect("annotation checks panicked")
    });
    events.run_app(&mut Harness(Previews::new()))?;
    worker.join().expect("annotation worker failed")?;
    Ok(())
}

#[cfg(test)]
fn check_client(client: &AnnotationClient) -> Result<(), String> {
    let image = Frame::from_rgba(560, &vec![255; 560 * 240 * 4]);
    let a = client.open(image.clone(), (10, 10))?;
    let b = client.open(image.clone(), (50, 50))?;
    assert_ne!(a, b);
    struct LocalModel;
    impl crate::lab::Vision for LocalModel {
        fn annotate(&self, _: &str, image: &Frame) -> Result<String, String> {
            assert_eq!(image.size(), (100, 60));
            Ok(r#"{"size":[10,6],"actions":[{"name":"draw","shape":"circle","points":[[0,0],[9,5]]}]}"#.into())
        }
    }
    let region = Rect {
        left: 12,
        top: 20,
        right: 112,
        bottom: 80,
    };
    client.analyze(a, Some(region), "圈出区域", &LocalModel)?;
    assert_eq!(
        client.list()?[0].annotations,
        vec![Annotation::Ellipse {
            rect: region,
            color: 0x7c5cff
        }]
    );
    assert_eq!(
        client.snapshot(b, Layer::Annotated)?.pixels(),
        image.pixels()
    );
    client.edit(a, Edit::Undo)?;
    let tiny = client.open(Frame::from_rgba(1, &[0, 1, 2, 255]), (100000, 100000))?;
    assert_eq!(
        client.snapshot(tiny, Layer::Annotated)?.to_rgba(),
        [0, 1, 2, 255]
    );
    client.call(move |_, windows| {
        let p = find(windows, tiny)?;
        assert!(p.window.inner_size().width < 460);
        let pos = p.window.outer_position().map_err(|e| e.to_string())?;
        assert!(pos.x < 100000 && pos.y < 100000);
        Ok(())
    })?;
    let marks = vec![
        Annotation::Rectangle {
            rect: Rect {
                left: 20,
                top: 20,
                right: 110,
                bottom: 100,
            },
            color: 0xff0000,
        },
        Annotation::Arrow {
            from: (150, 120),
            to: (220, 180),
            color: 0xff0000,
        },
        Annotation::Text {
            at: (250, 30),
            text: "你好".into(),
            color: 0xff0000,
        },
    ];
    client.edit(a, Edit::Add(marks.clone()))?;
    let merged = client.snapshot(a, Layer::Annotated)?;
    assert_eq!(merged.size(), image.size());
    assert!(
        merged
            .pixels()
            .chunks(560)
            .any(|row| row[250..].iter().any(|&p| p != 0xffffff))
    );
    assert_eq!(client.list()?[0].annotations, marks);
    assert_eq!(
        client.snapshot(a, Layer::Original)?.pixels(),
        image.pixels()
    );
    assert_eq!(
        client.snapshot(b, Layer::Annotated)?.pixels(),
        image.pixels()
    );
    client.edit(a, Edit::Undo)?;
    assert_eq!(
        client.snapshot(a, Layer::Annotated)?.pixels(),
        image.pixels()
    );
    client.edit(a, Edit::Redo)?;
    assert_eq!(
        client.snapshot(a, Layer::Annotated)?.pixels(),
        merged.pixels()
    );
    client.call(move |_, windows| {
        let p = find(windows, b)?;
        p.check_manual_input()?;
        windows.retain(|_, p| p.id != a);
        Ok(())
    })?;
    assert!(client.edit(a, Edit::Clear).is_err());
    assert_eq!(
        client.snapshot(b, Layer::Annotated)?.pixels(),
        merged.pixels()
    );
    Ok(())
}
