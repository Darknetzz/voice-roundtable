fn main() {
    // When the exe was built, in Unix seconds, for the About page. Anything that rebuilds the
    // exe runs this again.
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    println!("cargo:rustc-env=BUILD_TIME={now}");
    for path in ["src", "ui", "../src", "../Cargo.toml", "../CHANGELOG.md", "../.git/index"] {
        println!("cargo:rerun-if-changed={path}");
    }
    tauri_build::build()
}
