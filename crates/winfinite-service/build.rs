fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=../../assets/winfinite.ico");
    if cfg!(windows) {
        winresource::WindowsResource::new()
            .set_icon("../../assets/winfinite.ico")
            .set("ProductName", "WinFinite")
            .set("FileDescription", "WinFinite index service")
            .compile()?;
    }
    Ok(())
}
