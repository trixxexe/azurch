fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/azurch.ico");
        // gpui.lib already embeds a Windows manifest (name:1); omit duplicate manifest here
        // to avoid CVTRES CVT1100 during MSVC linking.
        res.set("ProductName", "Azurch");
        res.set("FileDescription", "Azurch — Fast File Search & Manager");
        res.set("CompanyName", "trixxexe");
        res.set("LegalCopyright", "MIT OR Apache-2.0");
        res.set("InternalName", "azurch.exe");
        res.set("OriginalFilename", "azurch.exe");
        res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
        res.set("FileVersion", env!("CARGO_PKG_VERSION"));
        if let Err(e) = res.compile() {
            println!("cargo:warning=winresource compile failed: {e}");
        }
        println!("cargo:rerun-if-changed=assets/azurch.ico");
        println!("cargo:rerun-if-changed=assets/azurch.manifest");
    }
}
