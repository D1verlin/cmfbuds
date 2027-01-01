fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set("ProductName", "CMF Buds");
        res.set(
            "FileDescription",
            "CMF Buds & Nothing Ear Dock Widget for RustyFiles",
        );
        res.set("CompanyName", "D1verlin");
        res.set("LegalCopyright", "MIT License");
        res.set("OriginalFilename", "cmfbuds.exe");
        if let Err(e) = res.compile() {
            println!("cargo:warning=winresource failed: {e}");
        }
    }
}
