use std::sync::Arc;

use screen_core::Frame;

/// 后台采集和输入事件统一回到主线程。
pub(crate) enum AppEvent {
    MenuEvent(tray_icon::menu::MenuEvent),
    HotKeyEnable(bool),
    TakeScreenshot,
    Captured(Result<Arc<Frame>, String>),
    Reset,
    Annotation(crate::annotations::Request),
    Exit,
}
