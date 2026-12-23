fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/backfox.ico");

    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icons/backfox.ico");
        res.set("ProductName", "BackFox");
        res.set("FileDescription", "BackFox — Git Repository Backup Utility");
        res.set("OriginalFilename", "BackFox.exe");
        res.compile()
            .expect("Failed to embed Windows icon resource");
    }
}
