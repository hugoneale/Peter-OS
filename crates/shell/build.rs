//! Puts Companion's icon inside the Windows program, so that the desktop, the
//! taskbar and the list of programs all show it.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../../assets/icon.ico")
        .set("ProductName", "Companion Desktop")
        .set("FileDescription", "Companion Desktop")
        .compile()
        .expect("the icon goes into the program");
}
