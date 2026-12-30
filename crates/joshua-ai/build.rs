// ONNX Runtime's prebuilt Apple libraries call `__isPlatformVersionAtLeast`
// (from `@available`), which lives in clang's compiler-rt and is not linked
// automatically by rustc.
fn main() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let simulator = std::env::var("CARGO_CFG_TARGET_ABI").as_deref() == Ok("sim");
    // rustc cannot copy the iOS libraries into its own (they hold several
    // architectures), and it does not have to: Xcode links them into the app.
    let (kind, runtime) = match os.as_str() {
        "macos" => ("static", "clang_rt.osx"),
        "ios" if simulator => ("static:-bundle", "clang_rt.iossim"),
        "ios" => ("static:-bundle", "clang_rt.ios"),
        _ => return,
    };
    println!("cargo:rustc-link-lib=framework=Foundation");
    let resource_dir = std::process::Command::new("xcrun")
        .args(["clang", "--print-resource-dir"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok());
    if let Some(dir) = resource_dir {
        let lib_dir = std::path::Path::new(dir.trim()).join("lib").join("darwin");
        if lib_dir.join(format!("lib{runtime}.a")).is_file() {
            println!("cargo:rustc-link-search=native={}", lib_dir.display());
            println!("cargo:rustc-link-lib={kind}={runtime}");
        }
    }
}
