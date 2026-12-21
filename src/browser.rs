use crate::{
    Msg, Proxy,
    audio::Audio,
    db::{self, Db},
    download, ui,
};
use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event_loop::EventLoopWindowTarget,
    window::{Fullscreen, Icon, Window, WindowBuilder},
};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder};

#[derive(Deserialize)]
struct View {
    id: String,
    url: String,
    ids: Vec<String>,
    hidden: bool,
    top: u32,
    timer: u64,
    script: String,
    css: String,
    zoom: f64,
}
struct Page {
    view: WebView,
    last: Instant,
    url: String,
}
pub struct Browser {
    pages: HashMap<String, Page>,
    ui: WebView,
    ctx: WebContext,
    pub window: Window,
    proxy: Proxy,
    private: bool,
    profile: String,
    current: String,
    top: u32,
    timeout: Duration,
    sound: Option<Audio>,
    sound_src: String,
    logo: String,
    jobs: HashMap<String, tokio::sync::watch::Sender<bool>>,
}
fn bounds(win: &Window, top: u32) -> Rect {
    let s = win.inner_size().to_logical::<u32>(win.scale_factor());
    Rect {
        position: LogicalPosition::new(0, top).into(),
        size: LogicalSize::new(s.width, s.height.saturating_sub(top).max(1)).into(),
    }
}
fn decode(src: &str) -> Result<Vec<u8>> {
    Ok(STANDARD.decode(src.split_once(',').map(|p| p.1).unwrap_or(src))?)
}
impl Browser {
    pub fn new(
        target: &EventLoopWindowTarget<Msg>,
        proxy: Proxy,
        private: bool,
        profile: String,
        db: &Db,
    ) -> Result<Self> {
        let window = WindowBuilder::new()
            .with_title("Orbit")
            .with_inner_size(LogicalSize::new(1280., 820.))
            .with_min_inner_size(LogicalSize::new(580., 460.))
            .with_decorations(false)
            .build(target)?;
        let state: Value = if private {
            json!({})
        } else {
            serde_json::from_str(&db.load(&profile))?
        };

        let ui = ui::create(&window, proxy.clone(), private, &profile, &state)?;
        let path = if private {
            None
        } else {
            dirs::data_local_dir().map(|d| {
                d.join("Orbit").join(format!(
                    "p-{}",
                    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&profile)
                ))
            })
        };
        if let Some(dir) = &path {
            std::fs::create_dir_all(dir)?;
        }
        let ctx = WebContext::new(path);
        let b = Self {
            pages: HashMap::new(),
            ui,
            ctx,
            window,
            proxy,
            private,
            profile,
            current: String::new(),
            top: 92,
            timeout: Duration::from_secs(300),
            sound: None,
            sound_src: String::new(),
            logo: String::new(),
            jobs: HashMap::new(),
        };
        b.layout();
        Ok(b)
    }
    pub fn layout(&self) {
        let _ = self.ui.set_bounds(bounds(&self.window, 0));
        if let Some(p) = self.pages.get(&self.current) {
            let _ = p.view.set_bounds(bounds(&self.window, self.top));
        }
    }
    pub fn discard(&mut self) {
        self.pages
            .retain(|k, v| k == &self.current || v.last.elapsed() < self.timeout)
    }
    pub fn receive(&mut self, k: &str, d: Value) {
        if k == "location" {
            let Some(key) = d[0].as_str() else { return };
            let Some(page) = self.pages.get_mut(key) else {
                return;
            };
            let Some(url) = d[1].as_str() else { return };
            if page.view.url().ok().as_deref() != Some(url) {
                return;
            }
            page.url = url.into();
        }
        let _ = self
            .ui
            .evaluate_script(&format!("window.eventOrbit?.({},{d})", json!(k)));
    }
    fn view(&mut self, s: View) -> Result<()> {
        self.top = s.top;
        self.timeout = Duration::from_secs(s.timer.saturating_mul(60));
        if self.current != s.id {
            if let Some(p) = self.pages.get_mut(&self.current) {
                p.last = Instant::now();
                p.view.set_visible(false)?;
            }
        }
        self.pages.retain(|k, _| s.ids.contains(k));
        self.current = s.id;
        if s.url.is_empty() {
            self.pages.remove(&self.current);
            self.ui.focus()?;
            return Ok(());
        }
        if !s.url.starts_with("https://") && !s.url.starts_with("http://") {
            bail!("Разрешены только HTTP и HTTPS")
        }
        if let Some(p) = self.pages.get_mut(&self.current) {
            if p.url != s.url {
                p.view.load_url(&s.url)?;
                p.url = s.url;
            }
        } else {
            let id = self.window.id();
            let key = self.current.clone();
            let a = self.proxy.clone();
            let b = a.clone();
            let c = a.clone();
            let d = a.clone();
            let init=format!(r#"window.Orbit=Object.freeze({{version:'0.1.0',addStyle(css){{let el=document.createElement('style');el.textContent=css;document.documentElement.append(el)}}}});window.addEventListener('DOMContentLoaded',()=>{{Orbit.addStyle({});{}\n}});"#,json!(s.css),s.script).replace("\\n});","\n});");
            let view=WebViewBuilder::new_with_web_context(&mut self.ctx).with_incognito(self.private).with_bounds(bounds(&self.window,self.top)).with_devtools(true)
 .with_navigation_handler(|s|s.starts_with("https://")||s.starts_with("http://"))
 .with_on_page_load_handler(move|event,url|{if matches!(event,PageLoadEvent::Finished){let _=a.send_event(Msg::Update(id,"location",json!([key,url])));}})
 .with_new_window_req_handler(move|url,_|{if url.starts_with("https://")||url.starts_with("http://"){let _=b.send_event(Msg::Update(id,"popup",json!(url)));}NewWindowResponse::Deny})
 .with_download_started_handler(move|url,_|{let _=c.send_event(Msg::Command(id,"download".into(),json!(url)));false})
 .with_initialization_script("addEventListener('keydown',e=>{if(e.isTrusted&&(e.key==='F11'||(e.ctrlKey||e.metaKey)&&['f','t','h','p','j','l','w'].includes(e.key.toLowerCase()))){e.preventDefault();window.ipc.postMessage(JSON.stringify({key:e.key,ctrlKey:e.ctrlKey,metaKey:e.metaKey,shiftKey:e.shiftKey}))}},true)")
 .with_ipc_handler(move|r|{if r.body().len()<140{if let Ok(data)=serde_json::from_str::<Value>(r.body()){if let Some("f"|"F"|"t"|"T"|"h"|"j"|"l"|"p"|"w"|"F11")=data["key"].as_str(){let _=d.send_event(Msg::Update(id,"key",data));}}}})
 .with_initialization_script(init).with_url(&s.url).build_as_child(&self.window)?;
            self.pages.insert(
                self.current.clone(),
                Page {
                    view,
                    last: Instant::now(),
                    url: s.url,
                },
            );
        }
        self.layout();
        if let Some(p) = self.pages.get(&self.current) {
            p.view.zoom(s.zoom / 100.)?;
            p.view.set_visible(!s.hidden)?;
            if s.hidden {
                self.ui.focus()?;
            }
        }
        Ok(())
    }
    fn save(&mut self, d: &Value, db: &Db) -> Result<()> {
        if !self.private {
            db.save(&self.profile, &d.to_string())?;
        }
        self.window
            .set_title(d["brand"].as_str().unwrap_or("Orbit"));
        let logo = d["logo"].as_str().unwrap_or_default();
        if logo != self.logo {
            let img = image::load_from_memory(&decode(logo)?)?
                .thumbnail(128, 128)
                .into_rgba8();
            let (width, height) = img.dimensions();
            self.window
                .set_window_icon(Some(Icon::from_rgba(img.into_raw(), width, height)?));
            self.logo = logo.into();
        }
        let sound = d["sound"].as_str().unwrap_or_default();
        if sound != self.sound_src {
            self.sound_src = sound.into();
            self.sound = if sound.is_empty() {
                None
            } else {
                Some(Audio::load(decode(sound)?)?)
            }
        }
        Ok(())
    }
    pub fn command(&mut self, cmd: &str, d: &Value, db: &Db) -> Result<()> {
        let text = d.as_str().unwrap_or("");
        let id = self.window.id();
        match cmd {
            "tasks" => self.receive("awake", json!(self.pages.keys().collect::<Vec<_>>())),
            "fill" => {
                let page = self
                    .pages
                    .get(&self.current)
                    .ok_or_else(|| anyhow::anyhow!("Нет активной страницы"))?;
                let dest = reqwest::Url::parse(&page.view.url()?)?;
                if dest.scheme() != "https" || d["origin"] != dest.origin().ascii_serialization() {
                    bail!("Адрес страницы изменился")
                }
                let js=r#"(()=>{const r=__RECORD__;if(location.protocol!=='https:'||location.origin!==r.origin||window.top!==self)return;
 const fields={username:'[autocomplete=username],input[name=username],input[name=login]',password:'input[autocomplete=current-password],input[type=password]',name:'input[autocomplete=name]',email:'input[type=email]',street:'[autocomplete=street-address],[autocomplete=address-line1]',city:'[autocomplete=address-level2]',postal:'[autocomplete=postal-code]',card:'input[autocomplete=cc-number]',expires:'input[autocomplete=cc-exp]'};
 for(const [name,selector] of Object.entries(fields)){const node=document.querySelector(selector);if(r[name]&&node&&node.offsetWidth>0&&node.offsetHeight>0&&!node.disabled&&!node.readOnly){node.value=r[name];node.dispatchEvent(new Event('input',{bubbles:true}));node.dispatchEvent(new Event('change',{bubbles:true}))}}
 })()"#.replace("__RECORD__",&d.to_string());
                page.view.evaluate_script(&js)?;
            }
            "view" => self.view(serde_json::from_value(d.clone())?)?,
            "save" => self.save(d, db)?,
            "min" => self.window.set_minimized(true),
            "drag" => self.window.drag_window()?,
            "max" => self.window.set_maximized(!self.window.is_maximized()),
            "full" => self.window.set_fullscreen(
                self.window
                    .fullscreen()
                    .is_none()
                    .then_some(Fullscreen::Borderless(None)),
            ),
            "play" => {
                if let Some(s) = &self.sound {
                    s.play()
                }
            }
            "pick" => {
                let (k, types): (&'static str, &[&str]) = match text {
                    "png" => ("png", &["png"]),
                    "logo" => ("logo", &["png", "ico"]),
                    "sound" => ("sound", &["ogg", "wav", "mp3"]),
                    _ => return Ok(()),
                };
                if let Some(path) = rfd::FileDialog::new().add_filter(k, types).pick_file() {
                    if path.metadata()?.len() > 4_000_000 {
                        bail!("Максимальный размер 4 МБ")
                    }
                    let bytes = std::fs::read(path)?;
                    let mime = if k == "sound" {
                        "audio/mpeg"
                    } else {
                        let img = image::load_from_memory(&bytes)?;
                        if img.width() > 8192 || img.height() > 8192 {
                            bail!("Изображение слишком большое")
                        }
                        if image::guess_format(&bytes)? == image::ImageFormat::Ico {
                            "image/x-icon"
                        } else {
                            "image/png"
                        }
                    };
                    self.receive(
                        k,
                        json!(format!("data:{mime};base64,{}", STANDARD.encode(bytes))),
                    )
                }
            }
            "vault" => {
                let msg = d.clone();
                let proxy = self.proxy.clone();
                tokio::task::spawn_blocking(move || {
                    let r = db::crypt(
                        msg[0].as_str().unwrap_or(""),
                        msg[1].as_str().unwrap_or(""),
                        msg[2] == true,
                    );
                    let _ = proxy.send_event(Msg::Update(id, "vault", json!([msg[3], r.ok()])));
                });
            }
            "download" => {
                if let Some((name, tx)) = download::start(text, id, self.proxy.clone())? {
                    self.jobs.insert(name, tx);
                }
            }
            "pause" => {
                if let Some(job) = self.jobs.get(text) {
                    job.send_modify(|v| *v = !*v)
                }
            }
            "clear" => {
                if let Some(p) = self.pages.values().next() {
                    p.view.clear_all_browsing_data()?;
                } else {
                    let temp = WebViewBuilder::new_with_web_context(&mut self.ctx)
                        .with_incognito(self.private)
                        .with_visible(false)
                        .build_as_child(&self.window)?;
                    temp.clear_all_browsing_data()?;
                }
            }
            "reload" | "find" | "dev" | "print" => {
                let view = self
                    .pages
                    .get(&self.current)
                    .map(|p| &p.view)
                    .unwrap_or(&self.ui);
                match cmd {
                    "reload" => view.reload()?,
                    "print" => view.print()?,
                    "dev" => view.open_devtools(),
                    _ => view.evaluate_script(&format!(
                        "window.find?.({},false,false,true)",
                        json!(text)
                    ))?,
                }
            }
            _ => {}
        }
        Ok(())
    }
}
