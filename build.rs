//! Records which commit the program was built from, for the version line in Settings, and
//! gives the Windows executable its icon.

use std::process::Command;

fn main() {
    let git = |args: &[&str]| {
        let out = Command::new("git").args(args).env("TZ", "UTC").output().ok().filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let mut commit = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "unknown".into());
    // Built with changes that are not in that commit.
    if git(&["status", "--porcelain"]).is_some_and(|changes| !changes.is_empty()) {
        commit.push_str("-dirty");
    }
    let date = git(&["log", "-1", "--format=%cs"]).unwrap_or_default();
    // As GitHub writes the time of a release's commit: what tells development builds apart.
    let committed = git(&["log", "-1", "--format=%cd", "--date=format-local:%Y-%m-%dT%H:%M:%SZ"]).unwrap_or_default();
    println!("cargo:rustc-env=BUILD_COMMIT={commit}");
    println!("cargo:rustc-env=BUILD_COMMITTED={committed}");
    println!("cargo:rustc-env=BUILD_DATE={date}");
    for path in [".git/HEAD", ".git/index", ".git/refs/heads", "src", "Cargo.toml", "assets/logo.ico"] {
        println!("cargo:rerun-if-changed={path}");
    }
    // Built on Windows, but not always for it.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        winresource::WindowsResource::new().set_icon("assets/logo.ico").compile().expect("embedding the icon");
    }
}
