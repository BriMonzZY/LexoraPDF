use std::{env, fs, path::PathBuf};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let resources = "../../resources";
        println!("cargo:rerun-if-changed={resources}/pdf-reader.ico");
        println!("cargo:rerun-if-changed={resources}/pdf-reader.rc");
        embed_resource::compile(
            format!("{resources}/pdf-reader.rc"),
            embed_resource::ParamsIncludeDirs([resources]),
        )
        .manifest_required()
        .expect("embed the PDF reader icon");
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
    fs::copy(dll, dest).expect("copy the bundled x64 PDFium next to pdf-reader.exe");
}
