#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    compile_error!(
        "sspin desktop currently supports Windows only. Use cargo test -p screen-core for portable code."
    );
}

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    sspin::run()
}
