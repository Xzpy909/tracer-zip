//! Gives the program its icon on Windows.

fn main() {
    println!("cargo:rerun-if-changed=assets/tracer-zip.ico");
    #[cfg(windows)]
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/tracer-zip.ico");
        resource.set("ProductName", "Tracer Zip");
        resource.set("FileDescription", "Tracer Zip");
        if let Err(e) = resource.compile() {
            println!("cargo:warning=The program has no icon: {e}");
        }
    }
}
