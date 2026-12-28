fn main() {
    println!("cargo:rerun-if-changed=tide.ico");
    println!("cargo:rerun-if-changed=tide.manifest");
    // Windows parts this program names are only ever taken from System32, never from beside it.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    // That holds for the parts named here, but not for what those bring along: Direct3D would take a dxgi.dll
    // lying beside the program. So they are fetched when first used, after main() has closed that door, too.
    for d in ["d3d11", "d2d1", "dwrite", "dwmapi", "coremessaging", "version", "rstrtmgr"] { println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{d}.dll"); }
    // One of them has no button yet, which is no reason to warn.
    println!("cargo:rustc-link-arg-bins=/IGNORE:4199");
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    winresource::WindowsResource::new().set_icon("tide.ico").set("ProductName", "Tide").set("FileDescription", "Tide").set("CompanyName", "Tide open source project").set("LegalCopyright", "MIT licence").set("InternalName", "tide").set("OriginalFilename", "tide.exe").set_manifest(include_str!("tide.manifest")).compile().unwrap();
}
