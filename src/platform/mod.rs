//! 编译时选择系统实现。新增平台时在此处提供相同的入口。
#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub(crate) use windows::{
    ToolbarWindow, capture_primary, fit_preview, native_overlay, preview_attributes, raster,
    single_instance, toolbar_bounds,
};

#[cfg(windows)]
pub use windows::{capture_display, displays};
