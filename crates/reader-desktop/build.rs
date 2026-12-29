use std::{env, fs, path::PathBuf};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let resources = "../../resources";
        let name = env!("CARGO_PKG_NAME");
        let version = env!("CARGO_PKG_VERSION");
        let version_numbers = format!(
            "{},{},{},0",
            env!("CARGO_PKG_VERSION_MAJOR"),
            env!("CARGO_PKG_VERSION_MINOR"),
            env!("CARGO_PKG_VERSION_PATCH")
        );
        let macros = [
            format!("APP_NAME=\"{name}\""),
            format!("APP_FILENAME=\"{name}.exe\""),
            format!("APP_VERSION=\"{version}\""),
            format!("APP_VERSION_NUMBERS={version_numbers}"),
        ];
        println!("cargo:rerun-if-changed={resources}/{name}.ico");
        println!("cargo:rerun-if-changed={resources}/pan.cur");
        println!("cargo:rerun-if-changed={resources}/{name}.rc");
        embed_resource::compile(
            format!("{resources}/{name}.rc"),
            embed_resource::ParamsMacrosAndIncludeDirs(macros, [resources]),
        )
        .manifest_required()
        .expect("embed the Windows application icon and version information");
    }

    let dll = "../../packaging/windows/pdfium-x64/pdfium.dll";
    println!("cargo:rerun-if-changed={dll}");
    // Cargo puts build scripts under <profile>/build/.
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let dest = out
        .ancestors()
        .find(|p| p.ends_with("build"))
        .unwrap()
        .parent()
        .unwrap()
        .join("pdfium.dll");
    fs::copy(dll, dest).expect("copy the bundled x64 PDFium next to the executable");
}
