//! Sets `cfg(desktop)` on every system but Android, for what only desktops have, such as a tray and
//! the window's geometry.

fn main() {
    println!("cargo::rustc-check-cfg=cfg(desktop)");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        println!("cargo::rustc-cfg=desktop");
    }
}
