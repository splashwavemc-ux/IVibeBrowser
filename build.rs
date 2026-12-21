use std::{env, path::Path, process::Command};

// Иконка берётся СТРОГО из assets/my_logo.png. Никакой программной
// отрисовки/генерации картинок в проекте нет: build.rs лишь конвертирует
// ваше фото в assets/icon.ico и вшивает его в .exe как есть.
fn main() {
    println!("cargo:rerun-if-changed=assets/my_logo.png");
    println!("cargo:rerun-if-changed=build.rs");

    let img = image::open("assets/my_logo.png")
        .expect("ОШИБКА: Положи своё фото в папку assets под именем my_logo.png!");

    // Сохраняем реальное фото как валидный .ico
    img.resize_exact(256, 256, image::imageops::FilterType::Lanczos3)
        .save_with_format("assets/icon.ico", image::ImageFormat::Ico)
        .expect("Не удалось сконвертировать my_logo.png в icon.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winres::WindowsResource::new();
        // Группа иконок с ID "1" — главная: именно её (первую, с наименьшим
        // ID) читают Диспетчер задач и Проводник из ресурсов .exe.
        res.set_icon_with_id("assets/icon.ico", "1");
        res.set("FileDescription", "SplashWaveMC - Браузер");
        res.set("ProductName", "SplashWaveMC - Браузер");
        res.set("InternalName", "SplashWaveMC.exe");
        res.set("OriginalFilename", "SplashWaveMC.exe");
        res.compile().expect("Не удалось вшить icon.ico в exe");
    }

    for file in [
        "src/App.tsx",
        "src/Vault.tsx",
        "src/index.css",
        "index.html",
        "src/main.tsx",
        "public/dusk.jpg",
        "assets/my_logo.png",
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
