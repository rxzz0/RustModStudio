use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

mod windows_icon;

const THEME_DIR: &str = "RUST_MOD_STUDIO_THEME_DIR";
const WALLPAPER_ENV: &str = "RUST_MOD_STUDIO_WALLPAPER";
const WALLPAPER: &str = "red-alert-3/wallpaper.png";
const EMBLEM: &str = "studio-emblem.png";
const ARTWORK: &[&str] = &[
    "build.png",
    "cancel.png",
    "red-alert-3/button-idle.png",
    "red-alert-3/button-hover.png",
    "red-alert-3/button-highlight.png",
    "red-alert-3/button-pressed.png",
    "red-alert-3/button-disabled.png",
    "red-alert-3/dropdown-arrow.png",
    "red-alert-3/dropdown-disabled.png",
];

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-env-changed={THEME_DIR}");
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo provides OUT_DIR"));
    let mut source = fs::File::create(output.join("embedded_theme.rs"))?;
    writeln!(source, "&[")?;
    let emblem = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join(EMBLEM);
    println!("cargo:rerun-if-changed={}", emblem.display());
    write_image(&mut source, EMBLEM, &emblem)?;
    println!("cargo:rerun-if-env-changed={WALLPAPER_ENV}");
    if let Some(path) = env::var_os(WALLPAPER_ENV) {
        let path = fs::canonicalize(path)?;
        println!("cargo:rerun-if-changed={}", path.display());
        write_image(&mut source, WALLPAPER, &path)?;
    }
    if let Some(directory) = env::var_os(THEME_DIR) {
        let directory = fs::canonicalize(directory)?;
        println!("cargo:rerun-if-changed={}", directory.display());
        for name in ARTWORK {
            let file = directory.join(name);
            if file.is_file() {
                write_image(&mut source, name, &file)?;
            }
        }
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        let resource = output.join("studio-icon.res");
        windows_icon::write_resource(&emblem, &resource)?;
        println!(
            "cargo:rustc-link-arg-bin=RustModStudio={}",
            resource.display()
        );
    }
    writeln!(source, "]")
}

fn write_image(output: &mut fs::File, name: &str, file: &Path) -> io::Result<()> {
    let path = file.to_str().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "theme path must be valid Unicode",
        )
    })?;
    writeln!(output, "    ({name:?}, include_bytes!({path:?})),")
}
