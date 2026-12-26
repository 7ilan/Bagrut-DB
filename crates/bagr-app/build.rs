fn main() {
    let harness = std::env::var_os("CARGO_FEATURE_HARNESS").is_some();
    // The harness finds elements by their accessible id, which needs the debug info.
    let config = slint_build::CompilerConfiguration::new().with_style("fluent".into()).with_debug_info(harness);
    if let Err(e) = slint_build::compile_with_config("ui/app.slint", config) {
        eprintln!("{e}");
        std::process::exit(1);
    }

    let icon = "../../design/logo/bagrut-db.ico";
    println!("cargo::rerun-if-changed={icon}");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        let mut res = winresource::WindowsResource::new();
        res.set_icon(icon)
            .set("ProductName", "Bagrut DB")
            .set("FileDescription", "Bagrut DB")
            .set("OriginalFilename", "bagrut-db.exe")
            .set("InternalName", "bagrut-db")
            .set("LegalCopyright", "© 2026 7ilan. All rights reserved.")
            .set_language(0x040D)
            .set_manifest(MANIFEST);
        res.compile().expect("Windows resources (needs rc.exe from the Windows SDK)");
    }
}

// Common controls 6 give the print and save dialogs their modern look.
const MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
<compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
<application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
<dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
<dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
<longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
</windowsSettings></application>
</assembly>"#;
