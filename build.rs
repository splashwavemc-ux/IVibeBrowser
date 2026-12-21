use std::{env, path::Path, process::Command};
fn main() {
    for file in [
        "src/App.tsx",
        "src/Vault.tsx",
        "src/index.css",
        "index.html",
        "src/main.tsx",
        "public/dusk.jpg",
    ] {
        println!("cargo:rerun-if-changed={file}");
    }
    let out = env::var_os("OUT_DIR").unwrap();
    let html = Path::new(&out).join("index.html");
    if !Path::new("node_modules/vite").exists() && Path::new("desktop/index.html").exists() {
        std::fs::copy("desktop/index.html", html).unwrap();
        return;
    }
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/c", "npm"]);
        c
    } else {
        Command::new("npm")
    };
    assert!(
        cmd.args(["run", "build"]).status().unwrap().success(),
        "Run npm ci first"
    );
    std::fs::copy("dist/index.html", html).unwrap();
}
