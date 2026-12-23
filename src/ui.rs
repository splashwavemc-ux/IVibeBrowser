use crate::{Msg, Proxy};
use aes_gcm::aead::{OsRng, rand_core::RngCore};
use anyhow::Result;
use serde_json::{Value, json};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::borrow::Cow;
use std::path::PathBuf;
use tao::window::Window;
use wry::{WebContext, WebView, WebViewBuilder, http::Response};
/// Папка медиа профиля на диске (аватар, логотип, фон, стикер, звук):
/// файлы лежат здесь и отдаются кастомным протоколом splashwave-media,
/// а НЕ base64-строками в состоянии/HTML (мегабайты в ОЗУ Rust и UI).
pub fn media_dir(profile: &str) -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_default()
        .join("SplashWaveMC")
        .join("media")
        .join(format!(
            "p-{}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(profile)
        ))
}
/// Миграция легаси-состояния: картинки/звук, сохранённые раньше как
/// data URL, записываются на диск в media_dir, а в состоянии остаются
/// только короткие ссылки http://splashwave-media.localhost/<файл>.
/// Downscale картинки при переносе на диск: обои не декодируются в
/// GPU-текстуру во весь исходный размер (4K/8K = 33-133 МБ в ОЗУ),
/// а логотип/аватар/стикер не держат мегапиксели ради миниатюры.
/// Кап по длинной стороне: bgimg 2560 (покрывает 1080p/1440p без
/// потери качества на экране), остальное 1024. None = оставить как есть.
fn shrink_image(bytes: &[u8], key: &str, ext: &str) -> Option<Vec<u8>> {
    let cap: u32 = match key {
        "bgimg" => 2560,
        "logo" | "avatar" | "png" => 1024,
        _ => return None,
    };
    let format = match ext {
        "jpg" => image::ImageFormat::Jpeg,
        "webp" => image::ImageFormat::WebP,
        "png" => image::ImageFormat::Png,
        _ => return None,
    };
    let img = image::load_from_memory(bytes).ok()?;
    if img.width().max(img.height()) <= cap {
        return None;
    }
    let img = img.resize(cap, cap, image::imageops::FilterType::Lanczos3);
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), format).ok()?;
    Some(out)
}

/// Downscale уже лежащих в медиа-папке картинок (мигрированы до
/// shrink_image или загружены файлом): проверка только заголовка
/// (into_dimensions, без полного декода), пережатие — только если
/// длинная сторона больше капа. Выполняется на старте, один раз.
pub fn shrink_existing_media(profile: &str, state: &Value) {
    let dir = media_dir(profile);
    for key in ["bgimg", "logo", "avatar", "png"] {
        let Some(s) = state[key].as_str() else {
            continue;
        };
        let Some(name) = s.rsplit('/').next() else {
            continue;
        };
        let name = name.split('?').next().unwrap_or(name);
        let cap: u32 = if key == "bgimg" { 2560 } else { 1024 };
        let path = dir.join(name);
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let Some(fmt) = image::ImageFormat::from_extension(ext) else {
            continue;
        };
        let Ok(mut reader) = image::ImageReader::open(&path) else {
            continue;
        };
        reader.set_format(fmt);
        let Ok((w, h)) = reader.into_dimensions() else {
            continue;
        };
        if w.max(h) <= cap {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(img) = image::load_from_memory(&bytes) else {
            continue;
        };
        let img = img.resize(cap, cap, image::imageops::FilterType::Lanczos3);
        let mut out = Vec::new();
        if img
            .write_to(&mut std::io::Cursor::new(&mut out), fmt)
            .is_ok()
        {
            let _ = std::fs::write(&path, out);
        }
    }
}

pub fn migrate_data_urls(profile: &str, state: &mut Value) {
    let Some(obj) = state.as_object_mut() else {
        return;
    };
    for key in ["logo", "png", "bgimg", "avatar", "sound"] {
        let Some(s) = obj.get(key).and_then(Value::as_str).map(str::to_owned) else {
            continue;
        };
        // Легаси-ссылки splashwave-media:// на Windows/WebView2 не
        // перехватываются (wry фильтрует только http://<scheme>.localhost/*):
        // переписываем хранимые URL в workaround-форму, иначе <img> в UI
        // получает ERR_UNKNOWN_URL_SCHEME. ?v=... при этом сохраняется.
        if let Some(rest) = s.strip_prefix("splashwave-media://localhost/") {
            obj.insert(
                key.into(),
                json!(format!("http://splashwave-media.localhost/{rest}")),
            );
            continue;
        }
        let Some(rest) = s.strip_prefix("data:") else {
            continue;
        };
        let Some((header, payload)) = rest.split_once(',') else {
            continue;
        };
        let mime = header.split(';').next().unwrap_or("");
        let ext = match mime {
            "image/jpeg" => "jpg",
            "image/webp" => "webp",
            "image/gif" => "gif",
            "image/svg+xml" => "svg",
            "image/x-icon" => "ico",
            "audio/mpeg" => "mp3",
            "audio/wav" | "audio/x-wav" => "wav",
            "audio/ogg" => "ogg",
            _ => "png",
        };
        let Ok(bytes) = STANDARD.decode(payload) else {
            continue;
        };
        let bytes = shrink_image(&bytes, key, ext).unwrap_or(bytes);
        let dir = media_dir(profile);
        if std::fs::create_dir_all(&dir).is_ok() {
            let file = format!("{key}.{ext}");
            if std::fs::write(dir.join(&file), &bytes).is_ok() {
                obj.insert(
                    key.into(),
                    json!(format!("http://splashwave-media.localhost/{file}")),
                );
            }
        }
    }
}
/// Жёсткие экономные аргументы Chromium/WebView2 (общие для UI и
/// вкладок, применяются при создании environment): один рендерер на
/// сайт и лимит в 2 рендер-процесса, кэши диска ограничены, без
/// фоновой сети/component-update/sync/translate, отключён
/// BackForwardCache (не держит замороженные копии страниц в ОЗУ).
/// User-Agent всех WebView проекта: актуальный Chromium (Chrome/131)
/// без упоминания Edg/ и с токеном SplashWaveMC в конце — сайты
/// (Telegram Web и др.) видят SplashWaveMC, а не Microsoft Edge,
/// и не блокируют вход из-за «устаревшего»/чужого браузера.
pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36 SplashWaveMC/1.0";
/// Флаги окружения WebView2: кучи V8 не урезать ниже 512 МБ, без
/// --optimize-for-size и малого --max-semi-space-size — тяжёлые SPA
/// (Telegram Web A/K: WASM, воркеры, IndexedDB) иначе упираются в
/// OOM/GC-трэшинг и висят на загрузке. Лимит renderer-процессов и
/// --max-unused-resource-memory-usage НЕ задаём (дефолты Chromium):
/// эти рычаги оптимизации под давлением памяти от тяжёлого
/// Telegram выбивали рендерер главного UI — верхняя панель
/// оставалась белой и неживой.
pub const SLIM_WEBVIEW_ARGS: &str = "--process-per-site --disk-cache-size=268435456 --media-cache-size=8388608 --disable-background-networking --disable-component-update --disable-spell-checking --disable-default-apps --disable-sync --disable-translate --disable-component-extensions-with-background-pages --disable-features=BackForwardCache,Translate,OptimizationHints,MediaRouter,CalculateNativeWinOcclusion,AutofillServerCommunication,SpareRendererForSitePerProcess,InterestFeedContentSuggestions --js-flags=\"--max-old-space-size=512\" --disable-dev-shm-usage --no-pings --disable-breakpad --disable-crash-reporter --disable-domain-reliability";
pub fn create(
    win: &Window,
    proxy: Proxy,
    private: bool,
    profile: &str,
    state: &Value,
    ctx: &mut WebContext,
) -> Result<WebView> {
    let id = win.id();
    let token = format!("{:016x}{:016x}", OsRng.next_u64(), OsRng.next_u64());
    let init = format!(
        "if(self===top){{window.privateMode={private};window.initial={state};window.profile={};window.splashwavePost=(cmd,data)=>window.ipc.postMessage(JSON.stringify(['{token}',cmd,data]));}}",
        json!(profile)
    );
    let media = media_dir(profile);
    // Общий WebContext окна (тот же, что у вкладок): UI и страницы делят
    // один браузерный и GPU-процессы движка вместо отдельных env.
    let mut builder=WebViewBuilder::new_with_web_context(ctx).with_incognito(private).with_background_color((25,25,30,255)).with_user_agent(USER_AGENT).with_custom_protocol("splashwave".into(),|_,request|{
 let (status,mime,body):(u16,_,&'static [u8])=match request.uri().path(){
 "/"|"/index.html"=>(200,"text/html; charset=utf-8",include_bytes!(concat!(env!("OUT_DIR"),"/index.html"))),
 "/dusk.jpg"=>(200,"image/jpeg",include_bytes!("../public/dusk.jpg")),
 "/logo.png"=>(200,"image/png",include_bytes!("../assets/my_logo.png")),
 _=>(404,"text/plain",b"Not found")};
 Response::builder().status(status).header("Content-Type",mime).header("X-Content-Type-Options","nosniff").header("Content-Security-Policy","default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src 'self' data: blob: splashwave-media: http://splashwave-media.localhost https: http:; font-src 'self' data: splashwave-media: http://splashwave-media.localhost; media-src data: https: http: splashwave-media: http://splashwave-media.localhost; frame-src https://www.youtube-nocookie.com; base-uri 'none'; form-action 'none'").body(Cow::Borrowed(body)).unwrap()
 }).with_custom_protocol("splashwave-media".into(),move|_,request|{
 // Медиа профиля напрямую с диска (без base64 в памяти): аватар, логотип,
 // фон, PNG-стикер и звук. Имя файла — только basename без traversal.
 let name=request.uri().path().trim_start_matches('/').rsplit('/').next().unwrap_or("");
 let safe:String=name.chars().filter(|c|c.is_ascii_alphanumeric()||*c=='.'||*c=='-'||*c=='_').collect();
 let (status,mime,body):(u16,_,Vec<u8>)=match std::fs::read(media.join(&safe)){
  Ok(bytes)=>{
   let ext=safe.rsplit('.').next().unwrap_or("");
   let mime=match ext{"jpg"|"jpeg"=>"image/jpeg","webp"=>"image/webp","gif"=>"image/gif","svg"=>"image/svg+xml","ico"=>"image/x-icon","mp3"=>"audio/mpeg","wav"=>"audio/wav","ogg"=>"audio/ogg","ttf"=>"font/ttf","otf"=>"font/otf","woff2"=>"font/woff2","woff"=>"font/woff","cur"=>"image/x-icon",_=>"image/png"};
   (200,mime,bytes)
  }
  Err(_)=>(404,"text/plain",Vec::new())
 };
 Response::builder().status(status).header("Content-Type",mime).header("X-Content-Type-Options","nosniff").header("Cache-Control","no-store").body(Cow::Owned(body)).unwrap()
 }).with_initialization_script(init).with_ipc_handler(move|r|{
 if let Ok((key,cmd,data))=serde_json::from_str::<(String,String,Value)>(r.body()){if key==token{let _=proxy.send_event(Msg::Command(id,cmd,data));}}
 }).with_navigation_handler(|url|matches!(url.as_str(),"splashwave://localhost/"|"http://splashwave.localhost/"|"https://splashwave.localhost/"|"about:blank"))
 .with_url("splashwave://localhost/");
    // Экономные флаги WebView2 (Windows): лимит дискового кэша 32 МБ и
    // отключение невостребованных браузерных подсистем — меньше ОЗУ
    // у браузерного процесса движка. Применяются при создании env.
    #[cfg(target_os = "windows")]
    {
        use wry::WebViewBuilderExtWindows as _;
        builder = builder.with_additional_browser_args(SLIM_WEBVIEW_ARGS);
    }
    let view=builder.build_as_child(win)?;
    // Встроенный экран ошибок Edge не нужен и главному окну: при сбое
    // загрузки UI показываем пустой фон, а не edge://-страницу.
    #[cfg(target_os = "windows")]
    {
        use wry::WebViewExtWindows as _;
        let _ = unsafe {
            // Settings() — метод ICoreWebView2 (view.webview()), не контроллера.
            if let Ok(settings) = view.webview().Settings() {
                let _ = settings.SetIsBuiltInErrorPageEnabled(false);
            }
        };
    }
    Ok(view)
}
