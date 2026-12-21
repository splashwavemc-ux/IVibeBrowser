use std::{env, path::Path, process::Command};

// Вшиваем assets/icon.ico в .exe (только для Windows-таргета).
// Если файла нет — сборка продолжается без иконки.
// Нужен Windows SDK (rc.exe) либо MinGW windres, см. assets/README.md.
fn embed_windows_icon() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return;
    }
    if !Path::new("assets/icon.ico").exists() {
        println!("cargo:warning=assets/icon.ico not found — .exe will be built without an icon");
        return;
    }
    let mut res = winres::WindowsResource::new();
    res.set_icon("assets/icon.ico")
        .set("ProductName", "SplashWaveMC - Браузер")
        .set("FileDescription", "SplashWaveMC - Браузер")
        .set("InternalName", "SplashWaveMC.exe")
        .set("OriginalFilename", "SplashWaveMC.exe");
    res.compile().expect(
        "winres: не удалось вшить icon.ico — установите Windows SDK (rc.exe) \
         и соберите заново из Developer PowerShell for VS, либо удалите assets/icon.ico",
    );
}

fn main() {
    embed_windows_icon();
    for file in [
        "src/App.tsx",
        "src/Vault.tsx",
        "src/index.css",
        "index.html",
        "src/main.tsx",
        "public/dusk.jpg",
        "public/logo.png",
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
