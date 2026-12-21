use crate::{Msg, Proxy};
use aes_gcm::aead::{OsRng, rand_core::RngCore};
use anyhow::Result;
use serde_json::{Value, json};
use std::borrow::Cow;
use tao::window::Window;
use wry::{WebView, WebViewBuilder, http::Response};
/// Экономные аргументы WebView2 (общие для UI и вкладок): лимит
/// дискового кэша 32 МБ, без синхронизации, фоновых расширений,
/// дефолтных приложений и невостребованных подсистем движка —
/// меньше ОЗУ у браузерных процессов. Применяются при создании
/// environment WebView2 (первым webview с этим контекстом).
pub const SLIM_WEBVIEW_ARGS: &str = "--disk-cache-size=33554432 --disable-sync --disable-component-extensions-with-background-pages --disable-default-apps --disable-features=Translate,MediaRouter,OptimizationHints,AutofillServerCommunication";
pub fn create(
    win: &Window,
    proxy: Proxy,
    private: bool,
    profile: &str,
    state: &Value,
) -> Result<WebView> {
    let id = win.id();
    let token = format!("{:016x}{:016x}", OsRng.next_u64(), OsRng.next_u64());
    let init = format!(
        "if(self===top){{window.privateMode={private};window.initial={state};window.profile={};window.splashwavePost=(cmd,data)=>window.ipc.postMessage(JSON.stringify(['{token}',cmd,data]));}}",
        json!(profile)
    );
    let mut builder=WebViewBuilder::new().with_incognito(private).with_background_color((25,25,30,255)).with_custom_protocol("splashwave".into(),|_,request|{
 let (status,mime,body):(u16,_,&'static [u8])=match request.uri().path(){
 "/"|"/index.html"=>(200,"text/html; charset=utf-8",include_bytes!(concat!(env!("OUT_DIR"),"/index.html"))),
 "/dusk.jpg"=>(200,"image/jpeg",include_bytes!("../public/dusk.jpg")),
 "/logo.png"=>(200,"image/png",include_bytes!("../assets/my_logo.png")),
 _=>(404,"text/plain",b"Not found")};
 Response::builder().status(status).header("Content-Type",mime).header("X-Content-Type-Options","nosniff").header("Content-Security-Policy","default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src 'self' data:; media-src data: https: http:; frame-src https://www.youtube-nocookie.com; base-uri 'none'; form-action 'none'").body(Cow::Borrowed(body)).unwrap()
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
    Ok(view)
}
