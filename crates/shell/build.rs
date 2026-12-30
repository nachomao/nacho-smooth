//! Gives the program its icon, its manifest and what Explorer says about it.
fn main() {
    println!("cargo:rerun-if-changed=res");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("res/nacho-smooth.ico")
        .set_manifest_file("res/nacho-smooth.manifest")
        .set("ProductName", "Nacho Smooth")
        .set("FileDescription", "Nacho Smooth")
        .set("CompanyName", "Nacho (fork of Smooth by fursonek)")
        .set("OriginalFilename", "nacho-smooth.exe")
        .set("InternalName", "nacho-smooth")
        .set("LegalCopyright", "Nacho (fork of Smooth by fursonek), GPL-3.0");
    if let Err(e) = r.compile() {
        // The program works without it, for those who build without the resource compiler.
        println!("cargo:warning=no icon: {e}");
    }
}
