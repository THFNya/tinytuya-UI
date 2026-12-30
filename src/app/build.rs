fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default());
    let res_obj = out_dir.join("app_res.o");
    let windres = std::env::var("WINDRES").unwrap_or_else(|_| {
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
            "windres".to_string()
        } else {
            "windres".to_string()
        }
    });
    let status = std::process::Command::new(&windres)
        .args(["-I", "assets", "-i", "assets/app.rc", "-o"])
        .arg(&res_obj)
        .status();
    match status {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg={}", res_obj.display());
        }
        Ok(s) => println!("cargo:warning=windres exited with {s}; building without the embedded icon"),
        Err(e) => println!("cargo:warning=windres not available ({e}); building without the embedded icon"),
    }
}
