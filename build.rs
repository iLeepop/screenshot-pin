fn main() {
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        let mut res = winres::WindowsResource::new();
        res.set_icon("asset/logo_s.ico");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Could not embed sspin icon: {e}");
        }
    }
}
