//! 编译时选择系统实现。新增平台时在此处提供相同的入口。
#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub(crate) use windows::{capture_primary, native_overlay, preview_attributes, single_instance};
