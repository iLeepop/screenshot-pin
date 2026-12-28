use std::sync::Arc;

use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem},
};
use winit::event_loop::EventLoopProxy;

use crate::AppEvent;

/// 托盘及其菜单项与应用保持相同生命周期。
pub(crate) struct Control {
    _tray: TrayIcon,
    toggle: CheckMenuItem,
    capture: MenuId,
    exit: MenuId,
    proxy: Arc<EventLoopProxy<AppEvent>>,
}

impl Control {
    /// 创建托盘并将菜单事件转发到主线程。
    pub(crate) fn new(
        proxy: Arc<EventLoopProxy<AppEvent>>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let menu = Menu::new();
        let toggle = CheckMenuItem::new("Enable Hotkey(Alt+A)", true, false, None);
        let capture = MenuItem::new("Take Screenshot", true, None);
        let exit = MenuItem::new("Exit", true, None);
        menu.append(&toggle)?;
        menu.append(&capture)?;
        menu.append(&exit)?;
        let image = image::load_from_memory(include_bytes!("../asset/logo_s.ico"))?.into_rgba8();
        let (width, height) = image.dimensions();
        let tray = TrayIconBuilder::new()
            .with_icon(Icon::from_rgba(image.into_raw(), width, height)?)
            .with_menu(Box::new(menu))
            .with_tooltip("sspin")
            .build()?;
        let events = proxy.clone();
        MenuEvent::set_event_handler(Some(move |event| {
            let _ = events.send_event(AppEvent::MenuEvent(event));
        }));
        Ok(Self {
            _tray: tray,
            toggle,
            capture: capture.id().clone(),
            exit: exit.id().clone(),
            proxy,
        })
    }

    /// 读取当前勾选状态，与热键共用截图请求。
    pub(crate) fn handle_menu_event(&self, event: MenuEvent) {
        let action = if event.id() == self.toggle.id() {
            AppEvent::HotKeyEnable(self.toggle.is_checked())
        } else if event.id() == &self.capture {
            AppEvent::TakeScreenshot
        } else if event.id() == &self.exit {
            AppEvent::Exit
        } else {
            return;
        };
        let _ = self.proxy.send_event(action);
    }
}
