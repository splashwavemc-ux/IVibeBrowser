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
    top: u32,
    timer: u64,
    script: String,
    css: String,
    zoom: f64,
    #[serde(default)]
    inc: bool,
    #[serde(default)]
    menu_open: bool,
}
struct Page {
    view: WebView,
    last: Instant,
    url: String,
    inc: bool,
}

/// Строгая нормализация адреса (страховка на стороне Rust; основная — во фронтенде):
/// домен без протокола → https:// (localhost и IP-литералы → http://),
/// строка с пробелами или без точки → поисковый запрос Google через urlencoding.
fn normalize_url(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    let low = s.to_ascii_lowercase();
    if low.starts_with("https://") || low.starts_with("http://") {
        return s.to_owned();
    }
    let no_scheme = s.strip_prefix("//").unwrap_or(s);
    let host = no_scheme.split(['/', '?', '#']).next().unwrap_or("");
    let host_only = host.split(':').next().unwrap_or(host);
    let host_only = host_only.trim_matches(|c| c == '[' || c == ']');
    let lower = host_only.to_ascii_lowercase();
    let is_local = lower == "localhost"
        || lower == "127.0.0.1"
        || lower == "::1"
        || lower.starts_with("192.168.")
        || lower.starts_with("10.")
        || (lower.starts_with("172.")
            && lower
                .split('.')
                .nth(1)
                .and_then(|p| p.parse::<u32>().ok())
                .map(|n| (16..=31).contains(&n))
                .unwrap_or(false));
    let is_ip = host_only.split('.').count() == 4
        && host_only.split('.').all(|p| {
            !p.is_empty()
                && p.chars().all(|c| c.is_ascii_digit())
                && p.parse::<u32>().map(|n| n <= 255).unwrap_or(false)
        });
    let looks_domain = (host_only.contains('.') || is_local || is_ip)
        && host_only
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-.[]:".contains(c));
    if s.chars().any(char::is_whitespace) || !looks_domain {
        return format!(
            "https://www.google.com/search?q={}",
            urlencoding::encode(s)
        );
    }
    format!(
        "{}://{}",
        if is_local || is_ip { "http" } else { "https" },
        no_scheme
    )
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
    menu_open: bool,
    pub is_modal_open: bool,
}
const DEFAULT_ICON: &[u8] = include_bytes!("../assets/icon.ico");
fn default_icon() -> Option<Icon> {
    let img = image::load_from_memory(DEFAULT_ICON)
        .ok()?
        .thumbnail(256, 256)
        .into_rgba8();
    let (width, height) = img.dimensions();
    Icon::from_rgba(img.into_raw(), width, height).ok()
}
const MENU_WIDTH: f64 = 300.;
fn bounds(win: &Window, top: u32, menu_open: bool) -> Rect {
    let s = win.inner_size().to_logical::<u32>(win.scale_factor());
    let width = if menu_open {
        s.width.saturating_sub(MENU_WIDTH as u32)
    } else {
        s.width
    };
    Rect {
        position: LogicalPosition::new(0, top).into(),
        size: LogicalSize::new(width, s.height.saturating_sub(top).max(1)).into(),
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
            .with_title("SplashWaveMC")
            .with_window_icon(default_icon())
            .with_inner_size(LogicalSize::new(1280., 820.))
            .with_min_inner_size(LogicalSize::new(580., 460.))
            .with_decorations(false)
            .build(target)?;
        let mut state: Value = if private {
            json!({})
        } else {
            serde_json::from_str(&db.load(&profile))?
        };
        if !private {
            // История живёт в отдельной таблице SQLite; при первом запуске
            // старый журнал мигрирует из JSON-состояния в таблицу.
            let hist = db.take_history(&profile, &mut state);
            if let Some(obj) = state.as_object_mut() {
                obj.insert("history".into(), db::hist_json(&hist));
            }
        }

        let ui = ui::create(&window, proxy.clone(), private, &profile, &state)?;
        let path = if private {
            None
        } else {
            dirs::data_local_dir().map(|d| {
                d.join("SplashWaveMC").join(format!(
                    "p-{}",
                    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&profile)
                ))
            })
        };
        if let Some(dir) = &path {
            std::fs::create_dir_all(dir)?;
        }
        let ctx = WebContext::new(path);
        let mut b = Self {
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
            menu_open: false,
            is_modal_open: false,
        };
        b.update_layout();
        Ok(b)
    }
    // Единственное место управления видимостью tab_webview.
    // is_modal_open — единственный источник истины: другие вызовы
    // set_visible в коде запрещены, чтобы нельзя было случайно
    // показать страницу поверх внутренних панелей.
    pub fn update_layout(&mut self) {
        let _ = self.ui.set_bounds(bounds(&self.window, 0, false));
        for (id, p) in self.pages.iter_mut() {
            let is_current = id == &self.current;
            let _ = p.view.set_visible(is_current && !self.is_modal_open);
            if is_current {
                let _ = p.view.set_bounds(bounds(
                    &self.window,
                    self.top,
                    self.menu_open && !self.is_modal_open,
                ));
            }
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
            .evaluate_script(&format!("window.eventSplashWaveMC?.({},{d})", json!(k)));
    }
    fn view(&mut self, s: View) -> Result<()> {
        self.top = s.top;
        self.menu_open = s.menu_open;
        self.timeout = Duration::from_secs(s.timer.saturating_mul(60));
        if self.current != s.id {
            // Переключение вкладок сбрасывает модальное состояние;
            // видимостью всех страниц рулит update_layout().
            self.is_modal_open = false;
            if let Some(p) = self.pages.get_mut(&self.current) {
                p.last = Instant::now();
            }
        }
        self.pages.retain(|k, _| s.ids.contains(k));
        let url = normalize_url(&s.url);
        self.current = s.id;
        // Навигация на другой URL сбрасывает модальное состояние.
        // Переключения разделов внутри настроек URL не меняют —
        // is_modal_open остаётся true до явного закрытия/назад.
        if !url.is_empty()
            && self
                .pages
                .get(&self.current)
                .map(|p| &p.url != &url)
                .unwrap_or(true)
        {
            self.is_modal_open = false;
        }
        if url.is_empty() {
            self.pages.remove(&self.current);
            self.ui.focus()?;
            return Ok(());
        }
        if !url.starts_with("https://") && !url.starts_with("http://") {
            bail!("Разрешены только HTTP и HTTPS")
        }
        if let Some(p) = self.pages.get_mut(&self.current) {
            if p.url != url {
                // load_url не блокирует поток: лишь запускает навигацию.
                // p.url обновляем только при успешном запуске, иначе
                // повторный ввод того же адреса сможет повторить попытку.
                p.view.load_url(&url)?;
                p.url = url.clone();
            }
        } else {
            let id = self.window.id();
            let key = self.current.clone();
            let a = self.proxy.clone();
            let b = a.clone();
            let c = a.clone();
            let d = a.clone();
            let init=format!(r#"window.SplashWaveMC=Object.freeze({{version:'0.1.0',addStyle(css){{let el=document.createElement('style');el.textContent=css;document.documentElement.append(el)}}}});window.addEventListener('DOMContentLoaded',()=>{{SplashWaveMC.addStyle({});{}\n}});"#,json!(s.css),s.script).replace("\\n});","\n});");
            let view=WebViewBuilder::new_with_web_context(&mut self.ctx).with_incognito(self.private || s.inc).with_bounds(bounds(&self.window,self.top,self.menu_open && !self.is_modal_open)).with_visible(!self.is_modal_open).with_devtools(true)
 .with_navigation_handler(|s|s.starts_with("https://")||s.starts_with("http://"))
 .with_on_page_load_handler(move|event,url|{if matches!(event,PageLoadEvent::Finished){let _=a.send_event(Msg::Update(id,"location",json!([key,url])));}})
 .with_new_window_req_handler(move|url,_|{if url.starts_with("https://")||url.starts_with("http://"){let _=b.send_event(Msg::Update(id,"popup",json!(url)));}NewWindowResponse::Deny})
 .with_download_started_handler(move|url,_|{let _=c.send_event(Msg::Command(id,"download".into(),json!(url)));false})
 .with_initialization_script("addEventListener('keydown',e=>{if(e.isTrusted&&(e.key==='F11'||e.key==='Escape'||(e.ctrlKey||e.metaKey)&&['f','t','h','p','j','l','w'].includes(e.key.toLowerCase()))){e.preventDefault();window.ipc.postMessage(JSON.stringify({key:e.key,ctrlKey:e.ctrlKey,metaKey:e.metaKey,shiftKey:e.shiftKey}))}},true)")
 .with_ipc_handler(move|r|{if r.body().len()<140{if let Ok(data)=serde_json::from_str::<Value>(r.body()){if let Some("f"|"F"|"t"|"T"|"h"|"j"|"l"|"p"|"w"|"F11"|"Escape")=data["key"].as_str(){let _=d.send_event(Msg::Update(id,"key",data));}}}})
 .with_initialization_script(init).with_url(&url).build_as_child(&self.window)?;
            self.pages.insert(
                self.current.clone(),
                Page {
                    view,
                    last: Instant::now(),
                    url,
                    inc: self.private || s.inc,
                },
            );
        }
        self.update_layout();
        if self.is_modal_open {
            self.ui.focus()?;
        }
        if let Some(p) = self.pages.get(&self.current) {
            p.view.zoom(s.zoom / 100.)?;
        }
        // Видимость и геометрия страниц — только update_layout()
        // по is_modal_open; боковая панель меню учтена там же.
        Ok(())
    }
    fn save(&mut self, d: &Value, db: &Db) -> Result<()> {
        if !self.private {
            // История не хранится в JSON-состоянии (отдельная таблица),
            // а инкогнито-вкладки не должны попадать в сохранённую сессию.
            let mut stored = d.clone();
            if let Some(obj) = stored.as_object_mut() {
                obj.remove("history");
            }
            let filtered_tabs = stored["tabs"].as_array().map(|tabs| {
                let old_active = stored["active"].as_u64().unwrap_or(0) as usize;
                let mut kept: Vec<Value> = Vec::with_capacity(tabs.len());
                let mut new_active: Option<usize> = None;
                for (i, t) in tabs.iter().enumerate() {
                    if t.get("inc").and_then(Value::as_bool) == Some(true) {
                        continue;
                    }
                    if i == old_active {
                        new_active = Some(kept.len());
                    }
                    kept.push(t.clone());
                }
                if kept.is_empty() {
                    kept.push(
                        json!({"id": "fresh", "url": "", "back": [], "next": [], "inc": false}),
                    );
                }
                let idx =
                    new_active.unwrap_or_else(|| old_active.min(kept.len() - 1));
                (kept, idx)
            });
            if let Some((kept, idx)) = filtered_tabs {
                stored["tabs"] = json!(kept);
                stored["active"] = json!(idx);
            }
            db.save(&self.profile, &stored.to_string())?;
        }
        self.window
            .set_title(d["brand"].as_str().unwrap_or("SplashWaveMC"));
        let logo = d["logo"].as_str().unwrap_or_default();
        if logo != self.logo {
            // Пустой логотип = стандартный встроенный SplashWaveMC.
            let icon = if logo.is_empty() {
                default_icon()
            } else {
                let img = image::load_from_memory(&decode(logo)?)?
                    .thumbnail(128, 128)
                    .into_rgba8();
                let (width, height) = img.dimensions();
                Some(Icon::from_rgba(img.into_raw(), width, height)?)
            };
            self.logo = logo.into();
            if let Some(icon) = icon {
                self.window.set_window_icon(Some(icon));
            }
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
            "set_modal" => {
                self.is_modal_open = d.as_bool().unwrap_or(false);
                self.update_layout();
            }
            "save" => self.save(d, db)?,
            "history_add" => {
                if !self.private {
                    let (hid, ts) = db.add_history(&self.profile, text)?;
                    self.receive(
                        "history_add",
                        json!({"id": hid, "url": text, "ts": ts}),
                    );
                }
            }
            "history_del" => {
                if let Some(hid) = d.as_i64() {
                    db.delete_history(&self.profile, hid)?;
                }
            }
            "history_clear" => db.clear_history(&self.profile)?,
            "history_clear_from" => {
                if let Some(cutoff) = d.as_i64() {
                    db.clear_history_from(&self.profile, cutoff)?;
                }
            }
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
                    "bgimg" => ("bgimg", &["png", "jpg", "jpeg", "webp"]),
                    "avatar" => ("avatar", &["png", "jpg", "jpeg", "webp"]),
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
                        match image::guess_format(&bytes)? {
                            image::ImageFormat::Ico => "image/x-icon",
                            image::ImageFormat::Jpeg => "image/jpeg",
                            image::ImageFormat::WebP => "image/webp",
                            _ => "image/png",
                        }
                    };
                    // Аватарку сразу уменьшаем до 256×256 — так она занимает
                    // в разы меньше места в локальной БД и памяти.
                    let payload = if k == "avatar" {
                        let img = image::load_from_memory(&bytes)?.thumbnail(256, 256);
                        let mut buf = Vec::new();
                        img.write_to(
                            &mut std::io::Cursor::new(&mut buf),
                            image::ImageFormat::Png,
                        )?;
                        format!("data:image/png;base64,{}", STANDARD.encode(buf))
                    } else {
                        format!("data:{mime};base64,{}", STANDARD.encode(bytes))
                    };
                    self.receive(k, json!(payload))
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
            "cancel_download" => {
                // Удаление записи из списка: роняем отправителя —
                // загрузка остановится на следующей итерации цикла.
                self.jobs.remove(text);
            }
            "open_file" => {
                let path = std::path::Path::new(text);
                if path.is_file() {
                    download::open_path(path);
                }
            }
            "reveal_file" => {
                let path = std::path::Path::new(text);
                if path.exists() {
                    download::reveal_path(path);
                }
            }
            "clear" => {
                if let Some(p) = self.pages.values().next() {
                    p.view.clear_all_browsing_data()?;
                } else {
                    let inc = self.private
                        || self
                            .pages
                            .get(&self.current)
                            .map(|p| p.inc)
                            .unwrap_or(false);
                    let temp = WebViewBuilder::new_with_web_context(&mut self.ctx)
                        .with_incognito(inc)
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

#[cfg(test)]
mod tests {
    use super::normalize_url;

    #[test]
    fn normalization() {
        assert_eq!(normalize_url("youtube.com"), "https://youtube.com");
        assert_eq!(normalize_url("  vk.com/feed "), "https://vk.com/feed");
        assert_eq!(
            normalize_url("https://example.com/a"),
            "https://example.com/a"
        );
        assert_eq!(
            normalize_url("localhost:8080/dev"),
            "http://localhost:8080/dev"
        );
        assert_eq!(
            normalize_url("hello world"),
            "https://www.google.com/search?q=hello%20world"
        );
        assert_eq!(
            normalize_url("один"),
            "https://www.google.com/search?q=%D0%BE%D0%B4%D0%B8%D0%BD"
        );
        assert_eq!(normalize_url(""), "");
    }
}
