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
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event_loop::EventLoopWindowTarget,
    window::{Icon, Window, WindowBuilder, WindowId},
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
    /// Панель UI: -1 — нет, 20 — боковое меню ☰, иначе номер раздела.
    /// Из неё Rust выводит единственный ViewMode (см. from_panel).
    #[serde(default)]
    panel: Option<i32>,
    #[serde(default)]
    engine: String,
}
struct Page {
    view: WebView,
    last: Instant,
    url: String,
    inc: bool,
    /// Идёт загрузка: (целевой URL, момент старта). По ней таймаут отсекает
    /// зависшие навигации и показывает локальную заглушку.
    loading: Option<(String, Instant)>,
    /// Вкладка заморожена WebView2 (TrySuspend) — фоновая страница на паузе.
    suspended: bool,
    /// Вкладка содержит HTML5-fullscreen элемент (видео на весь экран):
    /// окно браузера — fullscreen поверх панели задач, тулбар скрыт.
    is_video_fullscreen: bool,
    /// Показана наша страница-заглушка ошибки навигации (нет сети и т.п.):
    /// повторные nav_failed её не перезагружают, reload идёт по p.url.
    is_error: bool,
}

/// Железобетонная нормализация адреса на стороне Rust (страховка к фронтовой):
/// trim по краям; пусто или голый протокол без хоста → "" (load_url("") запрещён —
/// WebView2 уходит в чёрный экран); http/https как есть (схема — к нижнему регистру);
/// localhost и IP-литералы → http://, прочие домены → https://;
/// пробелы внутри или не-домен → поисковый запрос выбранного движка через urlencoding.
fn normalize_url(raw: &str, engine: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    let engine = if engine.starts_with("https://") && !engine.chars().any(char::is_whitespace) {
        engine
    } else {
        "https://www.google.com/search?q="
    };
    let search = |q: &str| format!("{engine}{}", urlencoding::encode(q));
    // Пробел внутри строки: валидный URL пробелов не содержит — это поиск.
    // (Раньше "https://example.com/a b" уходила в load_url как есть.)
    if s.chars().any(char::is_whitespace) {
        return search(s);
    }
    let low = s.to_ascii_lowercase();
    for scheme in ["https://", "http://"] {
        if low.starts_with(scheme) {
            let rest = &s[scheme.len()..];
            let host = rest.split(['/', '?', '#']).next().unwrap_or("");
            // Голый протокол без хоста ("https://") никуда не ведёт:
            // load_url туда — прямой путь в чёрный экран WebView2.
            return if host.is_empty() {
                String::new()
            } else {
                format!("{scheme}{rest}")
            };
        }
    }
    let no_scheme = s.strip_prefix("//").unwrap_or(s);
    let authority = no_scheme.split(['/', '?', '#']).next().unwrap_or("");
    // Хост из authority: у "[::1]:8080" хост — "::1", порт и путь отбрасываем.
    let host_only = if authority.starts_with('[') {
        match authority.find(']') {
            Some(i) => &authority[1..i],
            None => authority,
        }
    } else {
        authority.split(':').next().unwrap_or(authority)
    };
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
        && !host_only.is_empty()
        && host_only
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-.[]:".contains(c));
    if !looks_domain {
        return search(s);
    }
    format!(
        "{}://{}",
        if is_local || is_ip { "http" } else { "https" },
        no_scheme
    )
}

/// Локальная страница-заглушка SplashWaveMC при зависшей загрузке и
/// ошибках навигации (нет сети, сервер недоступен):
/// вместо бесконечного чёрного экрана — объяснение и кнопка «Обновить».
const ERROR_PAGE_TEMPLATE: &str = r##"<!doctype html><html lang="ru"><head><meta charset="utf-8"><title>Не удалось загрузить страницу</title><style>body{margin:0;min-height:100vh;display:grid;place-items:center;background:#191526;color:#e8e6f5;font-family:system-ui,sans-serif;text-align:center;padding:24px;box-sizing:border-box}h1{font-size:22px;margin:0 0 10px}p{opacity:.75;margin:6px 0;overflow-wrap:anywhere}.url{color:#b599ff;opacity:1;font-size:14px}a.btn{display:inline-block;margin-top:18px;padding:10px 22px;border-radius:999px;background:#7c5cd6;color:#fff;text-decoration:none;font-size:15px}a.btn:hover{background:#9471eb}</style></head><body><div><h1>Не удалось загрузить страницу</h1><p class="url">__URL__</p><p>__MSG__</p><a class="btn" href="__URL__">Обновить</a></div></body></html>"##;
fn error_page(url: &str) -> String {
    error_page_msg(url, "Сайт не ответил за 40 секунд. Проверьте соединение<br>или попробуйте загрузить страницу ещё раз.")
}
/// Та же заглушка, но для ошибки навигации (нет интернета и т.п.).
fn error_page_net(url: &str) -> String {
    error_page_msg(url, "Нет соединения с интернетом или сайт недоступен.<br>Проверьте сеть и попробуйте загрузить страницу ещё раз.")
}
fn error_page_msg(url: &str, msg: &str) -> String {
    // Без format!: фигурные скобки CSS внутри format! ломают компиляцию.
    let esc = url
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    ERROR_PAGE_TEMPLATE.replace("__URL__", &esc).replace("__MSG__", msg)
}

/// Разрешения сайтов и настройки из состояния фронта (SQLite):
/// глобальные значения по умолчанию + переопределения по origin.
#[derive(Clone, Default)]
struct PermState {
    global: HashMap<String, String>,
    sites: HashMap<String, HashMap<String, String>>,
    popups: String,
    js_disabled: bool,
}
impl PermState {
    fn from_state(state: &Value) -> Self {
        let mut global = HashMap::new();
        for k in ["camera", "mic", "geo", "notifications", "popups", "js"] {
            let def = if k == "js" { "allow" } else { "ask" };
            global.insert(
                k.to_owned(),
                state["sitePerms"][k]
                    .as_str()
                    .unwrap_or(def)
                    .to_owned(),
            );
        }
        let mut sites = HashMap::new();
        if let Some(obj) = state["sitePermsSites"].as_object() {
            for (origin, perms) in obj {
                let mut m = HashMap::new();
                if let Some(po) = perms.as_object() {
                    for (k, v) in po {
                        if let Some(s) = v.as_str() {
                            m.insert(k.clone(), s.to_owned());
                        }
                    }
                }
                sites.insert(origin.clone(), m);
            }
        }
        let js_disabled = global.get("js").map(|s| s == "block").unwrap_or(false);
        let popups = global
            .get("popups")
            .cloned()
            .unwrap_or_else(|| "ask".into());
        Self {
            global,
            sites,
            popups,
            js_disabled,
        }
    }
    /// Some(true) — разрешить, Some(false) — запретить, None — спрашивать
    /// (решение не навязываем: остаётся дефолтное поведение WebView2).
    fn decide(&self, kind: &str, origin: &str) -> Option<bool> {
        let v = self
            .sites
            .get(origin)
            .and_then(|m| m.get(kind))
            .or_else(|| self.global.get(kind));
        match v.map(|s| s.as_str()) {
            Some("allow") => Some(true),
            Some("block") => Some(false),
            _ => None,
        }
    }
}
fn search_url(engine: &str, query: &str) -> String {
    let enc = urlencoding::encode(query);
    match engine {
        "Яндекс" => format!("https://yandex.ru/search/?text={enc}"),
        "DuckDuckGo" => format!("https://duckduckgo.com/?q={enc}"),
        "Bing" => format!("https://www.bing.com/search?q={enc}"),
        _ => format!("https://www.google.com/search?q={enc}"),
    }
}
fn origin_of(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    rest.split('/')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .to_owned()
}
fn download_dir_from(state: &Value) -> PathBuf {
    if let Some(s) = state["downloadDir"].as_str().filter(|s| !s.is_empty()) {
        return PathBuf::from(s);
    }
    dirs::download_dir().unwrap_or_else(|| {
        dirs::home_dir()
            .map(|h| h.join("Downloads"))
            .unwrap_or_else(|| PathBuf::from("."))
    })
}
/// Нормализация языка перевода к строгому ISO-коду API: принимает
/// "Русский"/"Russian"/"rus"/"RU"/"zh_CN" и т.п., отдаёт "ru"/"en"/"de"
/// (региональные коды вида zh-CN/pt-BR сохраняются с верхним регионом).
/// Неизвестное значение — "ru" (дефолт настроек).
fn normalize_lang(raw: &str) -> String {
    let s = raw.trim().to_lowercase().replace('_', "-");
    let named: Option<&str> = match s.as_str() {
        "русский" | "russian" | "rus" | "ru" => Some("ru"),
        "английский" | "english" | "eng" | "en" => Some("en"),
        "немецкий" | "german" | "deutsch" | "ger" | "deu" | "de" => Some("de"),
        "французский" | "french" | "français" | "francais" | "fre" | "fra" | "fr" => Some("fr"),
        "испанский" | "spanish" | "español" | "espanol" | "spa" | "es" => Some("es"),
        "итальянский" | "italian" | "italiano" | "ita" | "it" => Some("it"),
        "португальский" | "portuguese" | "português" | "por" | "pt" => Some("pt"),
        "польский" | "polish" | "pol" | "pl" => Some("pl"),
        "украинский" | "ukrainian" | "ukr" | "uk" => Some("uk"),
        "казахский" | "kazakh" | "kaz" | "kk" => Some("kk"),
        "китайский" | "chinese" | "chi" | "zho" | "zh" | "zh-cn" | "zh-hans" => Some("zh-CN"),
        "zh-tw" | "zh-hant" => Some("zh-TW"),
        "японский" | "japanese" | "jpn" | "ja" => Some("ja"),
        "корейский" | "korean" | "kor" | "ko" => Some("ko"),
        "турецкий" | "turkish" | "tur" | "tr" => Some("tr"),
        "арабский" | "arabic" | "ara" | "ar" => Some("ar"),
        "хинди" | "hindi" | "hin" | "hi" => Some("hi"),
        "голландский" | "нидерландский" | "dutch" | "nederlands" | "dut" | "nld" | "nl" => {
            Some("nl")
        }
        "шведский" | "swedish" | "swe" | "sv" => Some("sv"),
        "финский" | "finnish" | "fin" | "fi" => Some("fi"),
        "норвежский" | "norwegian" | "nor" | "no" | "nb" | "nn" => Some("no"),
        "датский" | "danish" | "dan" | "da" => Some("da"),
        "чешский" | "czech" | "ces" | "cze" | "cs" => Some("cs"),
        "венгерский" | "hungarian" | "hun" | "hu" => Some("hu"),
        "румынский" | "romanian" | "rum" | "ron" | "ro" => Some("ro"),
        "греческий" | "greek" | "gre" | "ell" | "el" => Some("el"),
        "иврит" | "hebrew" | "heb" | "he" | "iw" => Some("he"),
        "вьетнамский" | "vietnamese" | "vie" | "vi" => Some("vi"),
        "индонезийский" | "indonesian" | "ind" | "id" => Some("id"),
        "тайский" | "thai" | "tha" | "th" => Some("th"),
        "персидский" | "фарси" | "persian" | "farsi" | "per" | "fas" | "fa" => Some("fa"),
        "урду" | "urdu" | "urd" | "ur" => Some("ur"),
        "бенгальский" | "bengali" | "ben" | "bn" => Some("bn"),
        "белорусский" | "belarusian" | "bel" | "be" => Some("be"),
        "болгарский" | "bulgarian" | "bul" | "bg" => Some("bg"),
        "хорватский" | "croatian" | "hrv" | "hr" => Some("hr"),
        "сербский" | "serbian" | "srp" | "sr" => Some("sr"),
        "словенский" | "slovenian" | "slv" | "sl" => Some("sl"),
        "словацкий" | "slovak" | "slk" | "sk" => Some("sk"),
        "литовский" | "lithuanian" | "lit" | "lt" => Some("lt"),
        "латышский" | "latvian" | "lav" | "lv" => Some("lv"),
        "эстонский" | "estonian" | "est" | "et" => Some("et"),
        "исландский" | "icelandic" | "isl" | "is" => Some("is"),
        "ирландский" | "irish" | "gle" | "ga" => Some("ga"),
        "каталонский" | "catalan" | "cat" | "ca" => Some("ca"),
        "азербайджанский" | "azerbaijani" | "aze" | "az" => Some("az"),
        "грузинский" | "georgian" | "kat" | "ka" => Some("ka"),
        "армянский" | "armenian" | "hye" | "hy" => Some("hy"),
        "филиппинский" | "filipino" | "tagalog" | "tgl" | "tl" => Some("tl"),
        "малайский" | "malay" | "msa" | "may" | "ms" => Some("ms"),
        "суахили" | "swahili" | "swa" | "sw" => Some("sw"),
        "эсперанто" | "esperanto" | "epo" | "eo" => Some("eo"),
        "латинь" | "латинский" | "latin" | "lat" | "la" => Some("la"),
        _ => None,
    };
    if let Some(code) = named {
        return code.to_owned();
    }
    // Код с регионом (pt-BR) или чистый двухбуквенный — нормализуем регистр.
    let mut it = s.split('-');
    let base = it.next().unwrap_or("");
    if base.len() == 2 && base.chars().all(|c| c.is_ascii_alphabetic()) {
        return match it.next() {
            Some(region) if region.len() == 2 => {
                format!("{}-{}", base, region.to_uppercase())
            }
            _ => base.to_owned(),
        };
    }
    "ru".to_owned()
}
/// Сбор текстовых узлов страницы для бэкенд-перевода (без инжекта
/// внешних скриптов — CSP сайтов их блокирует): TreeWalker по тексту,
/// пропуск script/style/пустых/без букв; повторный вызов возвращает
/// оригиналы (переключатель туда-обратно целиком на стороне страницы).
fn collect_script(lang: &str) -> String {
    const TEMPLATE: &str = r##"(()=>{try{
if(window.__swTranslated&&window.__swNodes&&window.__swOrig){window.__swToken=(window.__swToken||0)+1;for(var i=0;i<window.__swNodes.length;i++){var n0=window.__swNodes[i];if(n0&&n0.parentNode)n0.nodeValue=window.__swOrig[i];}window.__swTranslated=false;return;}
var tok=(window.__swToken=(window.__swToken||0)+1);
var list=[];var texts=[];
var root=document.body||document.documentElement;if(!root)return;
var w=document.createTreeWalker(root,NodeFilter.SHOW_TEXT,{acceptNode:function(n){
if(!n.nodeValue||!n.nodeValue.trim())return NodeFilter.FILTER_REJECT;
var p=n.parentElement;if(!p)return NodeFilter.FILTER_REJECT;
var tag=p.tagName;if(tag==='SCRIPT'||tag==='STYLE'||tag==='NOSCRIPT'||tag==='TEXTAREA'||tag==='INPUT'||tag==='SELECT')return NodeFilter.FILTER_REJECT;
return NodeFilter.FILTER_ACCEPT;}});
var node;
while(node=w.nextNode()){
var t=node.nodeValue;
if(!/[\p{L}]/u.test(t))continue;
list.push(node);texts.push(t);
if(texts.length>=400)break;
}
window.__swNodes=list;window.__swOrig=texts.slice();
var __msg=JSON.stringify({type:'translate_dom',token:tok,target_lang:__LANG__,texts:texts});
try{window.ipc.postMessage(__msg);}
catch(e1){try{window.chrome.webview.postMessage(__msg);}
catch(e2){window.__swTranslated=false;return;}}
window.__swTranslated=true;
}catch(e){}})()"##;
    TEMPLATE.replace("__LANG__", &json!(normalize_lang(lang)).to_string())
}
/// Замена текстовых узлов переводами (ответ бэкенда): только если токен
/// выдачи совпал с текущим на странице, иначе страница уже ушла вперёд.
fn apply_script(token: u64, texts: &[String]) -> String {
    const TEMPLATE: &str = r##"(()=>{try{if(window.__swToken!==__TOKEN__)return;var L=window.__swNodes||[];var T=__TEXTS__;for(var i=0;i<T.length&&i<L.length;i++){var n=L[i];if(n&&n.parentNode){n.nodeValue=T[i];if(n.parentElement)n.parentElement.setAttribute('data-sw-orig','1');}}}catch(e){}})()"##;
    TEMPLATE
        .replace("__TOKEN__", &token.to_string())
        .replace(
            "__TEXTS__",
            &serde_json::to_string(texts).unwrap_or_else(|_| "[]".to_owned()),
        )
}
/// Один запрос к неофициальному endpoint перевода Google (POST q=...):
/// выполняется из Rust, поэтому CSP/CORS страницы не при чём.
async fn translate_one(client: &reqwest::Client, lang: &str, q: &str) -> Result<String> {
    let lang = normalize_lang(lang);
    let url = format!(
        "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl={lang}&dt=t"
    );
    // Пачки идут GET-запросом с q в query (классический рабочий путь
    // эндпоинта gtx); очень длинные одиночные тексты — POST формой,
    // чтобы не упираться в лимит длины URL.
    let req = if q.len() > 1800 {
        client
            .post(&url)
            .header("User-Agent", "Mozilla/5.0")
            .form(&[("q", q)])
    } else {
        client
            .get(&url)
            .header("User-Agent", "Mozilla/5.0")
            .query(&[("q", q)])
    };
    let text = req.send().await?.error_for_status()?.text().await?;
    let resp: Value = serde_json::from_str(&text)?;
    let mut out = String::new();
    if let Some(parts) = resp[0].as_array() {
        for part in parts {
            if let Some(s) = part[0].as_str() {
                out.push_str(s);
            }
        }
    }
    if out.is_empty() && !q.trim().is_empty() {
        bail!("Пустой ответ API перевода");
    }
    Ok(out)
}
/// Пакетный перевод: строки идут пачками по 15–20 штук (и не длиннее
/// ~1000 символов в склейке — без гигантских запросов) с разделителем
/// "\n|||\n"; если разделитель потерялся или запрос упал — поштучный
/// фолбэк, а сбой отдельной строки оставляет её оригинал. Ошибки — в
/// консоль через eprintln!("Translate error: ...").
async fn translate_batch(lang: &str, texts: &[String]) -> Result<Vec<String>> {
    let lang = normalize_lang(lang);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()?;
    const SEP: &str = "\n|||\n";
    const BATCH: usize = 20;
    const MAX_JOIN: usize = 1000;
    let mut chunks: Vec<Vec<String>> = Vec::new();
    let mut cur: Vec<String> = Vec::new();
    let mut cur_len = 0usize;
    for t in texts {
        if !cur.is_empty() {
            let would = cur_len + SEP.len() + t.len();
            if cur.len() >= BATCH || would > MAX_JOIN {
                chunks.push(std::mem::take(&mut cur));
                cur_len = 0;
            }
        }
        if !cur.is_empty() {
            cur_len += SEP.len();
        }
        cur_len += t.len();
        cur.push(t.clone());
    }
    if !cur.is_empty() {
        chunks.push(cur);
    }
    let mut out: Vec<String> = Vec::with_capacity(texts.len());
    for chunk in &chunks {
        let joined = chunk.join(SEP);
        match translate_one(&client, &lang, &joined).await {
            Ok(translated) => {
                let parts: Vec<&str> = translated.split(SEP).collect();
                if parts.len() == chunk.len() {
                    out.extend(parts.iter().map(|s| s.to_string()));
                    continue;
                }
                eprintln!(
                    "Translate error: разделитель потерян ({} из {}), поштучный fallback",
                    parts.len(),
                    chunk.len()
                );
            }
            Err(e) => eprintln!("Translate error: {:?}", e),
        }
        for item in chunk {
            match translate_one(&client, &lang, item).await {
                Ok(s) => out.push(s),
                Err(e) => {
                    eprintln!("Translate error: {:?}", e);
                    out.push(item.clone());
                }
            }
        }
    }
    Ok(out)
}
/// Разрешения WebView2 (камера/микрофон/геолокация/уведомления) по правилам
/// пользователя. В wry 0.53 публичного permission-handler нет, поэтому
/// вешаем PermissionRequested напрямую на ICoreWebView2 (как это делает
/// сам wry для clipboard). Не-Windows — заглушка.
#[cfg(target_os = "windows")]
fn attach_permissions(view: &WebView, perms: Arc<Mutex<PermState>>) {
    // Типы WebView2 — из webview2-com (как у самого wry), windows — только PWSTR.
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PERMISSION_KIND, COREWEBVIEW2_PERMISSION_KIND_CAMERA,
        COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION, COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
        COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS, COREWEBVIEW2_PERMISSION_STATE_ALLOW,
        COREWEBVIEW2_PERMISSION_STATE_DENY,
    };
    use webview2_com::PermissionRequestedEventHandler;
    use wry::WebViewExtWindows;
    let wv = view.webview();
    let _ = unsafe {
        wv.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                args.PermissionKind(&mut kind)?;
                let key = match kind {
                    COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => "mic",
                    COREWEBVIEW2_PERMISSION_KIND_CAMERA => "camera",
                    COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => "geo",
                    COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => "notifications",
                    // Прочие виды (буфер обмена, midi, датчики и т.п.):
                    // завершаем явным DENY — оставленный без ответа
                    // запрос остаётся pending навсегда, и JS-промисы
                    // страницы (Telegram) висят, не резолвясь.
                    _ => {
                        let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
                        return Ok(());
                    }
                };
                let mut uri = windows::core::PWSTR::null();
                args.Uri(&mut uri)?;
                let origin = origin_of(&uri.to_string().unwrap_or_default());
                // Без блокировки COM-потока: если Mutex занят UI-потоком,
                // не ждём (иначе взаимная блокировка с циклом событий).
                let decision = perms.try_lock().ok().and_then(|p| p.decide(key, &origin));
                // Решения нет (или Mutex не взяли через try_lock): явный
                // DENY для ЛЮБОГО вида, не только notifications. Раньше
                // mic/camera/geo без сохранённого решения уходили в
                // вечный pending — промисы разрешений не резолвились.
                let allow = decision.unwrap_or(false);
                args.SetState(if allow {
                    COREWEBVIEW2_PERMISSION_STATE_ALLOW
                } else {
                    COREWEBVIEW2_PERMISSION_STATE_DENY
                })?;
                Ok(())
            })),
            &mut 0,
        )
    };
}
#[cfg(not(target_os = "windows"))]
fn attach_permissions(_view: &WebView, _perms: Arc<Mutex<PermState>>) {}

/// HTML5-fullscreen видео (кнопка разворота в плеере YouTube и т.п.):
/// подписываемся на ContainsFullScreenElementChanged базовой
/// ICoreWebView2. При входе элемента страницы в fullscreen главное
/// окно переходит в полноэкранный режим поверх панели задач и прячет
/// тулбар (см. Browser::set_video_fullscreen); при выходе — восстанавливает
/// хром и размер (если не включён ручной F11). Событие шлём в event
/// loop через Msg::Update("fullscreen", {"id": tabId, "on": bool}).
#[cfg(target_os = "windows")]
fn attach_video_fullscreen(view: &WebView, id: String, win: WindowId, proxy: Proxy) {
    use webview2_com::ContainsFullScreenElementChangedEventHandler;
    use wry::WebViewExtWindows;
    let wv = view.webview();
    let _ = unsafe {
        wv.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(
                move |sender, _| {
                    let on = sender
                        .as_ref()
                        .and_then(|s| {
                            let mut flag = Default::default();
                            s.ContainsFullScreenElement(&mut flag).ok()?;
                            Some(flag.as_bool())
                        })
                        .unwrap_or(false);
                    let _ = proxy.send_event(Msg::Update(
                        win,
                        "fullscreen",
                        json!({ "id": id.clone(), "on": on }),
                    ));
                    Ok(())
                },
            )),
            &mut 0,
        )
    };
}
#[cfg(not(target_os = "windows"))]
fn attach_video_fullscreen(_view: &WebView, _id: String, _win: WindowId, _proxy: Proxy) {}

/// Ошибки навигации без стандартного экрана Edge: отключаем встроенную
/// страницу ошибок WebView2 (IsBuiltInErrorPageEnabled = false) и ловим
/// NavigationCompleted с IsSuccess == false — Rust подгружает нашу
/// заглушку SplashWaveMC (см. receive "nav_failed").
#[cfg(target_os = "windows")]
fn attach_error_page_guard(view: &WebView, id: String, win: WindowId, proxy: Proxy) {
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_ERROR_STATUS;
    use webview2_com::NavigationCompletedEventHandler;
    use wry::WebViewExtWindows;
    // Settings() принадлежит ICoreWebView2, а не контроллеру: берём тот
    // же объект, что controller.CoreWebView2() (wry view.webview()).
    let wv = view.webview();
    let _ = unsafe {
        if let Ok(settings) = wv.Settings() {
            let _ = settings.SetIsBuiltInErrorPageEnabled(false);
        }
    };
    let _ = unsafe {
        wv.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_sender, args| {
                let Some(args) = args else { return Ok(()) };
                let mut ok = windows::core::BOOL::default();
                args.IsSuccess(&mut ok)?;
                if !ok.as_bool() {
                    let mut st = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                    let _ = args.WebErrorStatus(&mut st);
                    let _ = proxy.send_event(Msg::Update(
                        win,
                        "nav_failed",
                        json!({ "id": id.clone(), "status": st.0 }),
                    ));
                }
                Ok(())
            })),
            &mut 0,
        )
    };
}
#[cfg(not(target_os = "windows"))]
fn attach_error_page_guard(_view: &WebView, _id: String, _win: WindowId, _proxy: Proxy) {}

/// Подстроки рекламных/аналитических хостов: запросы к ним на уровне
/// сети WebView2 получают пустой ответ 403 вместо настоящих ресурсов.
#[cfg(target_os = "windows")]
fn is_blocked_url(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    const SUBS: [&str; 10] = [
        "doubleclick.net",
        "googlesyndication.com",
        "google-analytics.com",
        "googletagmanager.com",
        "googleadservices.com",
        "analytics.google.com",
        "adservice.google.",
        "imasdk.googleapis.com",
        "mc.yandex.ru",
        "google.com/pagead",
    ];
    SUBS.iter().any(|s| u.contains(s))
}

/// RAM: сетевой фильтр WebView2 для вкладки. Регистрирует URI-паттерны
/// рекламных/аналитических хостов (AddWebResourceRequestedFilter) и
/// обработчик WebResourceRequested: совпавшим запросам отвечает 403
/// с пустым телом (CreateWebResourceResponse). Главные документы
/// (контекст DOCUMENT) никогда не блокируются — переход на google.com
/// и подобные сайты работает как обычно, режутся только субресурсы.
#[cfg(target_os = "windows")]
fn attach_memory_slim(view: &WebView) {
    use std::ffi::c_void;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
    };
    use webview2_com::WebResourceRequestedEventHandler;
    use windows::core::Interface as _;
    use wry::WebViewExtWindows;
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn SHCreateMemStream(pcb: *const u8, cb: u32, ppstm: *mut *mut c_void) -> i32;
        fn CoTaskMemFree(pv: *mut c_void);
    }
    let wv = view.webview();
    let env = view.environment();
    let _ = unsafe {
        for pat in [
            "*doubleclick.net*",
            "*googlesyndication.com*",
            "*google-analytics.com*",
            "*googletagmanager.com*",
            "*googleadservices.com*",
            "*analytics.google.com*",
            "*adservice.google.*",
            "*imasdk.googleapis.com*",
            "*mc.yandex.ru*",
            "*google.com/pagead*",
        ] {
            let pat_h = windows::core::HSTRING::from(pat);
            let _ = wv.AddWebResourceRequestedFilter(
                &pat_h,
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            );
        }
        wv.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
                args.ResourceContext(&mut ctx)?;
                if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
                    return Ok(());
                }
                let req = args.Request()?;
                let mut uri = windows::core::PWSTR::null();
                req.Uri(&mut uri)?;
                let url = uri.to_string().unwrap_or_default();
                if !uri.0.is_null() {
                    CoTaskMemFree(uri.0.cast::<c_void>());
                }
                if !is_blocked_url(&url) {
                    return Ok(());
                }
                // 403 с пустым телом: поток создаём через SHCreateMemStream.
                let mut stream_ptr: *mut c_void = std::ptr::null_mut();
                if SHCreateMemStream(std::ptr::null(), 0, &mut stream_ptr) == 0
                    && !stream_ptr.is_null()
                {
                    let stream = windows::Win32::System::Com::IStream::from_raw(stream_ptr);
                    if let Ok(resp) = env.CreateWebResourceResponse(
                        &stream,
                        403,
                        &windows::core::HSTRING::from("Forbidden"),
                        &windows::core::HSTRING::from("Content-Type: text/plain\r\n"),
                    ) {
                        let _ = args.SetResponse(&resp);
                    }
                }
                Ok(())
            })),
            &mut 0,
        )
    };
}
#[cfg(not(target_os = "windows"))]
fn attach_memory_slim(_view: &WebView) {}

/// RAM: заморозка фоновой вкладки. Ставим низкий уровень памяти
/// (MemoryUsageLevel::Low) и просим WebView2 приостановить вкладку
/// (TrySuspend из ICoreWebView2_3): таймеры и анимации встают, память
/// рендерера уходит ОС. Работает только у скрытой вкладки — вызывать
/// после update_layout(), когда IsVisible уже false.
#[cfg(target_os = "windows")]
fn suspend_page(p: &mut Page) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
    use webview2_com::TrySuspendCompletedHandler;
    use windows::core::Interface as _;
    use wry::WebViewExtWindows;
    if p.suspended {
        return;
    }
    let _ = p.view.set_memory_usage_level(wry::MemoryUsageLevel::Low);
    // Явно прячем контроллер: композитор выгружает графический слой
    // неактивной вкладки (идемпотентно с wry set_visible в view()).
    let _ = unsafe { p.view.controller().SetIsVisible(false) };
    let wv = p.view.webview();
    if let Ok(w3) = wv.cast::<ICoreWebView2_3>() {
        let handler = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
        if unsafe { w3.TrySuspend(&handler) }.is_ok() {
            p.suspended = true;
        }
    }
}
#[cfg(not(target_os = "windows"))]
fn suspend_page(_p: &mut Page) {}

/// RAM: пробуждение вкладки при возврате на неё: Resume() (если была
/// заморожена) и обычный уровень памяти.
#[cfg(target_os = "windows")]
fn resume_page(p: &mut Page) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
    use windows::core::Interface as _;
    use wry::{MemoryUsageLevel, WebViewExtWindows};
    // Сначала показываем контроллер, затем Resume: слой возвращается
    // в композитор до восстановления рендерера.
    let _ = unsafe { p.view.controller().SetIsVisible(true) };
    let _ = p.view.set_memory_usage_level(MemoryUsageLevel::Normal);
    if p.suspended {
        let wv = p.view.webview();
        if let Ok(w3) = wv.cast::<ICoreWebView2_3>() {
            let _ = unsafe { w3.Resume() };
        }
        p.suspended = false;
    }
}
#[cfg(not(target_os = "windows"))]
fn resume_page(_p: &mut Page) {}

/// Корректное закрытие webview перед удалением вкладки из таблицы:
/// Close() у ICoreWebView2Controller. Без него преждевременный дроп
/// wry-обёртки оставляет полуживой контроллер до следующего GC COM.
#[cfg(target_os = "windows")]
fn close_page(p: &Page) {
    use wry::WebViewExtWindows;
    let _ = unsafe { p.view.controller().Close() };
}
#[cfg(not(target_os = "windows"))]
fn close_page(_p: &Page) {}

/// Единый режим экрана. Три состояния взаимоисключающие: SideMenu и
/// InternalPage не могут быть активны одновременно ни на миг.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewMode {
    /// Обычный режим: видна активная вкладка (или стартовая Speed Dial).
    WebTab,
    /// Открыта только боковая панель ☰ справа, сайт виден слева (ужат на 300px).
    SideMenu,
    /// Открыт конкретный раздел: справа компактная панель 440px,
    /// вкладка слева остаётся видимой (сужена на ширину панели).
    InternalPage(String),
}
fn page_name(panel: i32) -> &'static str {
    match panel {
        3 => "bookmarks",
        4 => "history",
        5 => "downloads",
        6 => "passwords",
        7 => "clear_data",
        8 => "extensions",
        9 => "zoom",
        10 => "share",
        11 => "find",
        12 => "tasks",
        13 => "customization",
        14 => "settings",
        15 => "about",
        17 => "add_site",
        18 => "profile",
        19 => "search",
        21 => "branding",
        22 => "behavior",
        23 => "privacy",
        _ => "settings",
    }
}
impl ViewMode {
    fn from_panel(panel: i32) -> Self {
        match panel {
            20 => ViewMode::SideMenu,
            -1 | 0 => ViewMode::WebTab,
            n => ViewMode::InternalPage(page_name(n).into()),
        }
    }
    fn from_json(d: &Value) -> Self {
        if let Some(s) = d.as_str() {
            return if s == "side" {
                ViewMode::SideMenu
            } else {
                ViewMode::WebTab
            };
        }
        if let Some(a) = d.as_array() {
            if a.first().and_then(Value::as_str) == Some("internal") {
                let page = a.get(1).and_then(Value::as_str).unwrap_or("settings");
                return ViewMode::InternalPage(page.to_owned());
            }
        }
        ViewMode::WebTab
    }
    fn is_internal(&self) -> bool {
        matches!(self, ViewMode::InternalPage(_))
    }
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
    /// Сохранённая геометрия окна для ручного полноэкранного режима:
    /// (позиция, размер, было ли окно максимизировано); None = обычный режим.
    fs_saved: Option<(PhysicalPosition<i32>, PhysicalSize<u32>, bool)>,
    /// Момент последнего переключения полноэкранного режима (дебаунс:
    /// одна F11 может прийти и из tao, и из JS-перехвата страницы).
    fs_last_toggle: Option<Instant>,
    /// Состояние ручного (F11) полноэкранного режима: активен ли он и
    /// был ли включён element-fullscreen поверх него (видео на весь
    /// экран внутри ручного F11). Ручной F11 и HTML5-fullscreen видео —
    /// два независимых состояния, нельзя их смешивать: ручной F11
    /// главный (восстановление окна только по его отмене).
    manual_fs: bool,
    pub is_video_fullscreen: bool,
    timeout: Duration,
    sound: Option<Audio>,
    /// SFX-слоты кастомизации (звуки действий UI): декодированы в
    /// Audio при смене URL в state, пустой URL = выключено.
    typing_sfx: Option<Audio>,
    typing_sfx_src: String,
    click_sfx: Option<Audio>,
    click_sfx_src: String,
    newtab_sfx: Option<Audio>,
    newtab_sfx_src: String,
    closetab_sfx: Option<Audio>,
    closetab_sfx_src: String,
    sound_src: String,
    logo: String,
    jobs: HashMap<String, tokio::sync::watch::Sender<bool>>,
    /// Порядок вкладок по версии фронта (для reorder_tabs): обновляется
    /// из каждого view payload; активная вкладка при этом — по ID (current).
    tab_ids: Vec<String>,
    /// Единственный источник истины о режиме экрана (взаимоисключающе).
    pub view_mode: ViewMode,
    /// Честный стек маршрутов экранов (верхний элемент == текущий
    /// view_mode): кнопка «← Назад» снимает верхний экран; если стек
    /// опустел — открывается боковое меню ☰.
    nav_stack: Vec<ViewMode>,
    /// Момент последнего UI-взаимодействия (команды фронта): hover-фокус
    /// вкладки не перехватывает ввод, пока пользователь печатает в UI.
    ui_active: Instant,
    /// Последний hover-фокус (троттлинг для событий движения мыши).
    hover_at: Instant,
    perms: Arc<Mutex<PermState>>,
    translate: bool,
    translate_lang: String,
    engine: String,
    cookies_mode: String,
    download_dir: PathBuf,
    /// Внешний URL из аргументов запуска (браузер по умолчанию):
    /// ждёт подтверждения фронта ("external_done") — до тех пор
    /// повторяется на каждом view, чтобы не потеряться при старте.
    pending_open_url: Option<String>,
    /// Последний применённый MemoryUsageLevel главного webview:
    /// Low — только пока UI физически скрыт в fullscreen, иначе
    /// всегда Normal. Init true: первый update_layout явно
    /// выставит Normal.
    ui_low: bool,
}
// Стандартная иконка окна — строго фото пользователя assets/my_logo.png
// (никаких сгенерированных картинок: файл читается как есть).
const DEFAULT_ICON: &[u8] = include_bytes!("../assets/my_logo.png");
fn default_icon() -> Option<Icon> {
    let img = image::load_from_memory(DEFAULT_ICON)
        .ok()?
        .thumbnail(256, 256)
        .into_rgba8();
    let (width, height) = img.dimensions();
    Icon::from_rgba(img.into_raw(), width, height).ok()
}
const MENU_WIDTH: f64 = 300.;
/// Ширина компактной панели внутренних разделов справа
/// (синхронно с .overlay.internal article в CSS).
const INTERNAL_WIDTH: f64 = 440.;
fn bounds(win: &Window, top: u32, shrink_right: f64) -> Rect {
    // Только физические пиксели: раньше inner_size делился на
    // scale_factor с усечением до u32 — при 125/150/175% это отрезало
    // 1-2 физических пикселя по правому/нижнему краю, и в fullscreen
    // сквозь щель просвечивал рабочий стол. top и shrink_right
    // заданы в логических пикселях — умножаем на scale с round().
    let sf = win.scale_factor();
    let s = win.inner_size();
    let top_phys = (top as f64 * sf).round() as u32;
    let shrink_phys = (shrink_right * sf).round() as u32;
    Rect {
        position: PhysicalPosition::new(0, top_phys).into(),
        size: PhysicalSize::new(
            s.width.saturating_sub(shrink_phys).max(1),
            s.height.saturating_sub(top_phys).max(1),
        )
        .into(),
    }
}
/// Гарантированная иконка главного окна в Диспетчере задач/на панели задач:
/// грузим группу иконок ID 1 из ресурсов самого .exe (её вшивает build.rs)
/// и ставим окну через WM_SETICON — ICON_SMALL 16x16 и ICON_BIG 32x32.
/// Дополняет with_window_icon: тот задаёт иконку окну tao, а WM_SETICON —
/// ту же картинку напрямую окну Win32 из ресурсной секции.
#[cfg(target_os = "windows")]
fn apply_win32_icon(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::c_void;

    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
        fn LoadImageW(
            inst: *mut c_void,
            name: *const u16,
            typ: u32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> *mut c_void;
        fn SendMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
    }
    const WM_SETICON: u32 = 0x0080;
    const ICON_SMALL: usize = 0;
    const ICON_BIG: usize = 1;
    const IMAGE_ICON: u32 = 1;
    const LR_SHARED: u32 = 0x8000;

    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = win32.hwnd.get() as *mut c_void;
    unsafe {
        let inst = GetModuleHandleW(std::ptr::null());
        if inst.is_null() || hwnd.is_null() {
            return;
        }
        // MAKEINTRESOURCE(1): главная группа иконок .exe.
        let res = 1usize as *const u16;
        for (kind, size) in [(ICON_SMALL, 16), (ICON_BIG, 32)] {
            let icon = LoadImageW(inst, res, IMAGE_ICON, size, size, LR_SHARED);
            if !icon.is_null() {
                let _ = SendMessageW(hwnd, WM_SETICON, kind, icon as isize);
            }
        }
    }
}
#[cfg(not(target_os = "windows"))]
fn apply_win32_icon(_window: &Window) {}

/// HWND окна tao для нативных Win32-вызовов fullscreen-режима.
#[cfg(target_os = "windows")]
fn window_hwnd(window: &Window) -> Option<windows::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return None;
    };
    Some(windows::Win32::Foundation::HWND(
        win32.hwnd.get() as *mut std::ffi::c_void,
    ))
}
/// Полноэкранный режим по-правильному, без always_on_top (он ломал
/// Alt+Tab): окно строго по монитору (rcMonitor), SetWindowPos
/// SWP_NOZORDER|FRAMECHANGED|SHOWWINDOW; z-order не трогаем —
/// панель задач прячет MarkFullscreenWindow, окно поднимает фокус.
#[cfg(target_os = "windows")]
/// Полный прямоугольник монитора окна (rcMonitor) через Win32:
/// MonitorFromWindow(MONITOR_DEFAULTTONEAREST) + GetMonitorInfoW.
#[cfg(target_os = "windows")]
fn monitor_rect(
    hwnd: windows::Win32::Foundation::HWND,
) -> Option<(i32, i32, i32, i32)> {
    #[repr(C)]
    struct RECT {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct MONITORINFO {
        cb_size: u32,
        rc_monitor: RECT,
        rc_work: RECT,
        flags: u32,
        device: [u16; 32],
    }
    unsafe extern "system" {
        fn MonitorFromWindow(hwnd: *mut std::ffi::c_void, flags: u32) -> *mut std::ffi::c_void;
        fn GetMonitorInfoW(monitor: *mut std::ffi::c_void, info: *mut MONITORINFO) -> i32;
    }
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    unsafe {
        let mon = MonitorFromWindow(hwnd.0, MONITOR_DEFAULTTONEAREST);
        if mon.is_null() {
            return None;
        }
        let mut info = MONITORINFO {
            cb_size: std::mem::size_of::<MONITORINFO>() as u32,
            rc_monitor: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            rc_work: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            flags: 0,
            device: [0; 32],
        };
        if GetMonitorInfoW(mon, &mut info) == 0 {
            return None;
        }
        let r = info.rc_monitor;
        Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
}
fn set_fullscreen_window_pos(window: &Window, x: i32, y: i32, w: i32, h: i32) {
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, SetWindowPos, HWND_TOP, SWP_FRAMECHANGED, SWP_NOSENDCHANGING,
        SWP_SHOWWINDOW,
    };
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut std::ffi::c_void,
            attr: u32,
            val: *const std::ffi::c_void,
            size: u32,
        ) -> i32;
    }
    let Some(hwnd) = window_hwnd(window) else {
        return;
    };
    // Геометрия — rcMonitor (Win32 GetMonitorInfoW приоритетнее tao mon.*).
    let (x, y, w, h) = monitor_rect(hwnd).unwrap_or((x, y, w, h));
    unsafe {
        // Системная 1px рамка DWM вокруг безрамочного WS_POPUP-окна
        // (DWMWA_BORDER_COLOR=34, значение DWMWA_COLOR_NONE) — видна
        // белой полосой по краям в fullscreen, отключаем полностью.
        let no_border: u32 = 0xFFFF_FFFE;
        let _ = DwmSetWindowAttribute(
            hwnd.0,
            34,
            (&no_border as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        // Окно вынесено на 10px за края монитора во все стороны:
        // прозрачная зона ресайза tao/DWM по краям уходит за пределы
        // экрана, просветов не остаётся. SWP_NOSENDCHANGING — tao не
        // перехватывает WM_WINDOWPOSCHANGING и не сдвигает окно.
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            x - 10,
            y - 10,
            w + 20,
            h + 20,
            SWP_FRAMECHANGED | SWP_SHOWWINDOW | SWP_NOSENDCHANGING,
        );
        // Нижний край: поднимаем окно поверх пикселей панели задач
        // в обычном z-order (без always_on_top — Alt+Tab работает).
        let _ = BringWindowToTop(hwnd);
    }
}
#[cfg(not(target_os = "windows"))]
fn set_fullscreen_window_pos(_window: &Window, _x: i32, _y: i32, _w: i32, _h: i32) {}
/// Вкл/выкл WS_THICKFRAME окна: безрамочное окно сохраняет невидимую
/// зону ресайза DWM по краям (щели в fullscreen и окно тянулось за
/// край экрана). В fullscreen стиль снимаем (окно не тянется и не
/// ресайзится, щелей нет), при выходе возвращаем обратно.
#[cfg(target_os = "windows")]
fn set_win32_resizable(window: &Window, resizable: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    };
    unsafe extern "system" {
        fn GetWindowLongW(hwnd: *mut std::ffi::c_void, index: i32) -> i32;
        fn SetWindowLongW(
            hwnd: *mut std::ffi::c_void,
            index: i32,
            new_long: i32,
        ) -> i32;
    }
    const GWL_STYLE: i32 = -16;
    const WS_THICKFRAME: i32 = 0x0004_0000;
    let Some(hwnd) = window_hwnd(window) else {
        return;
    };
    unsafe {
        let style = GetWindowLongW(hwnd.0, GWL_STYLE);
        let new_style = if resizable {
            style | WS_THICKFRAME
        } else {
            style & !WS_THICKFRAME
        };
        if new_style != style {
            SetWindowLongW(hwnd.0, GWL_STYLE, new_style);
            // Применяем смену фрейма, не двигая окно и не трогая z-order.
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
        }
    }
}
#[cfg(not(target_os = "windows"))]
fn set_win32_resizable(_window: &Window, _resizable: bool) {}
/// Нативно уведомляем панель задач Windows: ITaskbarList2::
/// MarkFullscreenWindow(true) — Shell сам прячет панель задач под
/// полноэкранным окном, а по Alt+Tab/Win свободно возвращает её и
/// переключает окно (в отличие от always_on_top, который окно
/// не отпускал). false — снимаем отметку при выходе из fullscreen.
#[cfg(target_os = "windows")]
fn mark_taskbar_fullscreen(window: &Window, on: bool) {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{ITaskbarList2, TaskbarList};
    let Some(hwnd) = window_hwnd(window) else {
        return;
    };
    unsafe {
        // Поток event loop обычно уже в COM-апартаменте (WebView2);
        // если нет — инициализируем. Повторный вызов безопасен:
        // вернёт S_FALSE / RPC_E_CHANGED_MODE, ошибку игнорируем.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Ok(tb) = CoCreateInstance::<_, ITaskbarList2>(&TaskbarList, None, CLSCTX_ALL) {
            let _ = tb.HrInit();
            let _ = tb.MarkFullscreenWindow(hwnd, on);
        }
    }
}
#[cfg(not(target_os = "windows"))]
fn mark_taskbar_fullscreen(_window: &Window, _on: bool) {}

fn decode(src: &str) -> Result<Vec<u8>> {
    Ok(STANDARD.decode(src.split_once(',').map(|p| p.1).unwrap_or(src))?)
}
/// Байты медиа из state: сначала файл профиля по basename URL
/// (splashwave-media), иначе data URL (веб-фолбэк пикера).
fn media_bytes(profile: &str, src: &str) -> Result<Vec<u8>> {
    let name = src.rsplit('/').next().unwrap_or("").split('?').next().unwrap_or("");
    if !name.is_empty() && !src.starts_with("data:") {
        if let Ok(b) = std::fs::read(ui::media_dir(profile).join(name)) {
            return Ok(b);
        }
    }
    decode(src)
}
/// Кастомный курсор (.png/.ico/.cur) -> PNG строго 32x32: Windows и
/// CSS-курсоры не любят огромные картинки, а 32x32 — системный стандарт.
/// CUR — контейнер как ICO: берём самую большую запись; PNG внутри —
/// напрямую, DIB — через синтезированный заголовок BMP.
fn cursor_png(bytes: &[u8]) -> Result<Vec<u8>> {
    let img = match image::load_from_memory(bytes) {
        Ok(i) => i,
        Err(_) => {
            if bytes.len() < 6 || u16::from_le_bytes([bytes[2], bytes[3]]) != 2 {
                bail!("Не удалось прочитать файл курсора");
            }
            let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
            let mut best: Option<&[u8]> = None;
            let mut best_area = 0usize;
            for i in 0..count {
                let o = 6 + i * 16;
                if o + 16 > bytes.len() {
                    break;
                }
                let w = if bytes[o] == 0 { 256 } else { bytes[o] as usize };
                let h = if bytes[o + 1] == 0 { 256 } else { bytes[o + 1] as usize };
                let size = u32::from_le_bytes([bytes[o + 8], bytes[o + 9], bytes[o + 10], bytes[o + 11]]) as usize;
                let off = u32::from_le_bytes([bytes[o + 12], bytes[o + 13], bytes[o + 14], bytes[o + 15]]) as usize;
                if off + size <= bytes.len() && w * h > best_area {
                    best_area = w * h;
                    best = Some(&bytes[off..off + size]);
                }
            }
            let data = best.ok_or_else(|| anyhow::anyhow!("Пустой файл курсора"))?;
            if data.starts_with(&[137, 80, 78, 71]) {
                image::load_from_memory(data)?
            } else {
                let mut bmp = Vec::with_capacity(14 + data.len());
                bmp.extend_from_slice(b"BM");
                bmp.extend_from_slice(&((14 + data.len()) as u32).to_le_bytes());
                bmp.extend_from_slice(&[0, 0, 0, 0]);
                bmp.extend_from_slice(&14u32.to_le_bytes());
                bmp.extend_from_slice(data);
                image::load_from_memory(&bmp)?
            }
        }
    };
    let img = img.thumbnail(32, 32);
    let mut buf = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)?;
    Ok(buf)
}
/// Текущий рабочий набор процесса браузера, МБ (виджет RAM на стартовой).
#[cfg(windows)]
fn process_memory_mb() -> u64 {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::GetCurrentProcess;
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    match unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) } {
        Ok(()) => (counters.WorkingSetSize / 1024 / 1024) as u64,
        Err(_) => 0,
    }
}
#[cfg(not(windows))]
fn process_memory_mb() -> u64 {
    0
}
impl Browser {
    pub fn new(
        target: &EventLoopWindowTarget<Msg>,
        proxy: Proxy,
        private: bool,
        profile: String,
        db: &Db,
        open_url: Option<String>,
    ) -> Result<Self> {
        let window = WindowBuilder::new()
            .with_title("SplashWaveMC - Браузер")
            .with_window_icon(default_icon())
            .with_inner_size(LogicalSize::new(1280., 820.))
            .with_min_inner_size(LogicalSize::new(580., 460.))
            .with_decorations(false)
            .build(target)?;
        apply_win32_icon(&window);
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

        // Настройки из сохранённой сессии применяем сразу на старте:
        // папка загрузок, переводчик, разрешения, cookie и сессия вкладок.
        let download_dir = download_dir_from(&state);
        if state["downloadDir"]
            .as_str()
            .map(|s| s.is_empty())
            .unwrap_or(true)
        {
            if let Some(obj) = state.as_object_mut() {
                obj.insert(
                    "downloadDir".into(),
                    json!(download_dir.display().to_string()),
                );
            }
        }
        if state["saveTabs"].as_bool() == Some(false) {
            // Сохранение вкладок выключено: старт только с чистой Speed Dial.
            if let Some(obj) = state.as_object_mut() {
                obj.insert(
                    "tabs".into(),
                    json!([{"id": "fresh", "url": "", "back": [], "next": [], "inc": false}]),
                );
                obj.insert("active".into(), json!(0));
            }
        }
        let perms = Arc::new(Mutex::new(PermState::from_state(&state)));
        let translate = state["translate"].as_bool().unwrap_or(false);
        let translate_lang = normalize_lang(state["translateLang"].as_str().unwrap_or("ru"));
        let engine = state["engine"].as_str().unwrap_or("Google").to_owned();
        let cookies_mode = state["cookies"].as_str().unwrap_or("allow").to_owned();

        // Легаси-картинки (data URL в сохранённом состоянии) переносим
        // на диск: в ОЗУ Rust и в инжекте window.initial остаются только
        // короткие ссылки splashwave-media://.
        if !private {
            ui::migrate_data_urls(&profile, &mut state);
            ui::shrink_existing_media(&profile, &state);
        }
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
        // Один общий WebContext на окно: UI-webview и все вкладки делят
        // один браузерный, GPU и сетевой процессы движка вместо отдельных.
        let mut ctx = WebContext::new(path);
        let ui = ui::create(&window, proxy.clone(), private, &profile, &state, &mut ctx)?;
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
            fs_saved: None,
            fs_last_toggle: None,
            manual_fs: false,
            is_video_fullscreen: false,
            timeout: Duration::from_secs(120),
            sound: None,
            sound_src: String::new(),
            typing_sfx: None,
            typing_sfx_src: String::new(),
            click_sfx: None,
            click_sfx_src: String::new(),
            newtab_sfx: None,
            newtab_sfx_src: String::new(),
            closetab_sfx: None,
            closetab_sfx_src: String::new(),
            logo: String::new(),
            jobs: HashMap::new(),
            tab_ids: Vec::new(),
            view_mode: ViewMode::WebTab,
            nav_stack: vec![ViewMode::WebTab],
            ui_active: Instant::now(),
            hover_at: Instant::now(),
            perms,
            translate,
            translate_lang,
            engine,
            cookies_mode,
            download_dir,
            pending_open_url: open_url,
            ui_low: true,
        };
        b.update_layout();
        Ok(b)
    }
    // Видимость и геометрия вкладок — исключительно по ViewMode, только
    // Split Layout (без наложения поверх native webview): текущая вкладка
    // всегда видна и сужается справа ровно на ширину активной панели —
    // SideMenu на 300px, InternalPage на 440px, WebTab на всю ширину.
    /// Ручной полноэкранный режим по геометрии монитора. Стандартный
    /// set_fullscreen(Fullscreen::Borderless) на безрамочном окне с
    /// WebView2 ломает пересчёт клиентской области: окно перекрывает
    /// панель задач, но по бокам остаётся чернота и артефакты. Поэтому
    /// сами запоминаем геометрию, ставим окно ровно на монитор и
    /// принудительно пересчитываем layout; выход — восстанавливаем
    /// сохранённые позицию/размер (или максимизированное состояние).
    pub fn toggle_fullscreen(&mut self) {
        // Дебаунс: одна и та же F11 может прилететь одновременно из tao
        // KeyboardInput и из JS-перехвата страницы — повторно не дёргаем.
        if let Some(t) = self.fs_last_toggle {
            if t.elapsed() < Duration::from_millis(350) {
                return;
            }
        }
        self.fs_last_toggle = Some(Instant::now());
        self.manual_fs = !self.manual_fs;
        if let Some((pos, size, maximized)) = self.fs_saved.take() {
            // Выход из ручного F11: снимаем fullscreen-отметку панели
            // задач (MarkFullscreenWindow false ниже) и always-on-top.
            // Если при этом открыто HTML5-fullscreen видео,
            // set_video_fullscreen снова отметит окно и растянет его
            // на монитор.
            self.window.set_always_on_top(false);
            if maximized {
                self.window.set_maximized(true);
            } else {
                self.window.set_decorations(false);
                self.window.set_outer_position(pos);
                self.window.set_inner_size(size);
            }
            // HTML5-fullscreen видео поверх ручного F11: после выхода
            // из F11 восстанавливаем его состояние (или прячем хром,
            // если видео ещё на весь экран).
            mark_taskbar_fullscreen(&self.window, false);
            let was_html = self.is_video_fullscreen;
            if !was_html {
                set_win32_resizable(&self.window, true);
            }
            if was_html {
                self.is_video_fullscreen = false;
                self.set_video_fullscreen(true);
            }
        } else {
            // tao 0.34: outer_position() возвращает Result — при ошибке
            // откатываемся к позиции текущего монитора (без паники).
            let pos = self.window.outer_position().unwrap_or_else(|_| {
                self.window
                    .current_monitor()
                    .or_else(|| self.window.primary_monitor())
                    .map(|m| m.position())
                    .unwrap_or_else(|| PhysicalPosition::new(0, 0))
            });
            // Сохраняем именно inner_size: восстанавливать его будем
            // через set_inner_size (set_outer_size в tao 0.34 нет).
            let size = self.window.inner_size();
            let maximized = self.window.is_maximized();
            self.fs_saved = Some((pos, size, maximized));
            self.window.set_decorations(false);
            set_win32_resizable(&self.window, false);
            if maximized {
                self.window.set_maximized(false);
            }
            if let Some(mon) = self
                .window
                .current_monitor()
                .or_else(|| self.window.primary_monitor())
            {
                // Без tao set_outer_position/set_inner_size: они
                // добавляют поправку на рамку и сдвигают окно за
                // SetWindowPos — дальше только Win32-геометрия.
                set_fullscreen_window_pos(
                    &self.window,
                    mon.position().x,
                    mon.position().y,
                    mon.size().width as i32,
                    mon.size().height as i32,
                );
            }
            // Панель задач прячем нативным MarkFullscreenWindow(true):
            // Shell сам уводит её под полноэкранное окно, но Alt+Tab
            // и Win по-прежнему свободно переключают окна. Без
            // always_on_top — он окно не отпускал к другим программам.
            mark_taskbar_fullscreen(&self.window, true);
            self.window.set_focus();
        }
        let _ = self.ui.evaluate_script(&format!(
            "window.eventSplashWaveMC?(\"manual_fullscreen\",{})",
            self.manual_fs
        ));
        self.update_layout();
    }
    /// Эффективная высота тулбара: 0 в любом полноэкранном режиме —
    /// и HTML5-видео, и ручной F11 (manual_fs): кастомный заголовок
    /// скрыт, страница занимает окно строго от y = 0. Раньше manual_fs
    /// здесь не учитывался, и верхняя полоса оставалась за UI-webview
    /// с фоном главного меню. На выходе из F11 self.top снова в силе.
    fn eff_top(&self) -> u32 {
        if self.is_video_fullscreen || self.manual_fs {
            0
        } else if self.top == 0 {
            // Страховка: фронт всегда шлёт 92/126. Ноль вне fullscreen
            // означал бы bounds страницы от самого верха окна —
            // контент накрыл бы верхнюю панель белым фоном загрузки.
            92
        } else {
            self.top
        }
    }
    /// HTML5-fullscreen видео (кнопка разворота в плеере YouTube и т.п.):
    /// on = окно на весь экран поверх панели задач + скрыт тулбар
    /// браузера (вкладка занимает 100% окна от (0,0)); off = хром
    /// обратно и обычный размер окна, ТОЛЬКО если пользователь
    /// сам не включил ручной F11 (manual_fs) — ручной режим главный.
    fn set_video_fullscreen(&mut self, on: bool) {
        if self.is_video_fullscreen == on {
            return;
        }
        self.is_video_fullscreen = on;
        if on {
            // Обычный режим (ручной F11 выключен, fs_saved пуст):
            // запоминаем текущую геометрию, чтобы при выходе из
            // element-fullscreen восстановить именно её. При ручном
            // F11 геометрия уже сохранена в fs_saved — не перезаписываем.
            if !self.manual_fs && self.fs_saved.is_none() {
                let pos = self.window.outer_position().unwrap_or_else(|_| {
                    self.window
                        .current_monitor()
                        .or_else(|| self.window.primary_monitor())
                        .map(|m| m.position())
                        .unwrap_or_else(|| PhysicalPosition::new(0, 0))
                });
                let size = self.window.inner_size();
                let maximized = self.window.is_maximized();
                self.fs_saved = Some((pos, size, maximized));
            }
            self.window.set_decorations(false);
            set_win32_resizable(&self.window, false);
            if self.window.is_maximized() {
                self.window.set_maximized(false);
            }
            if let Some(mon) = self
                .window
                .current_monitor()
                .or_else(|| self.window.primary_monitor())
            {
                // Без tao set_outer_position/set_inner_size: они
                // добавляют поправку на рамку и сдвигают окно за
                // SetWindowPos — дальше только Win32-геометрия.
                set_fullscreen_window_pos(
                    &self.window,
                    mon.position().x,
                    mon.position().y,
                    mon.size().width as i32,
                    mon.size().height as i32,
                );
            }
            // Без always_on_top (иначе Alt+Tab не переключает окна):
            // панель задач уводит под видео сам Shell по отметке
            // MarkFullscreenWindow(true); фокус — окну.
            mark_taskbar_fullscreen(&self.window, true);
            self.window.set_focus();
        } else if !self.manual_fs {
            // Выходим из element-fullscreen: возвращаем обычный
            // размер/позицию окна (если ручной F11 не включён).
            self.window.set_always_on_top(false);
            if let Some((pos, size, maximized)) = self.fs_saved.take() {
                if maximized {
                    self.window.set_maximized(true);
                } else {
                    self.window.set_decorations(false);
                    self.window.set_outer_position(pos);
                    self.window.set_inner_size(size);
                }
            }
            mark_taskbar_fullscreen(&self.window, false);
            set_win32_resizable(&self.window, true);
        }
        self.update_layout();
    }
    /// Переподтверждение геометрии fullscreen после потери фокуса
    /// (Alt+Tab на другое окно) и ресайзов: при смене активного окна
    /// DWM может ужать/сдвинуть окно — заново ставим его строго по
    /// rcMonitor через Win32 SetWindowPos и пересобираем layout.
    /// Родной безрамочный стиль tao (with_decorations(false)) при
    /// этом не трогаем: подмена GWL_STYLE на WS_POPUP конфликтовала
    /// с WM_NCACTIVATE/WM_NCPAINT tao и рисовала классический
    /// заголовок при потере фокуса. Вне fullscreen — no-op.
    pub fn reassert_fullscreen(&mut self) {
        if self.manual_fs || self.is_video_fullscreen {
            // Страховка: только флаг WS_THICKFRAME снят (родной стиль
            // tao не трогаем) — после Alt+Tab прозрачной зоны
            // ресайза по краям не появляется.
            set_win32_resizable(&self.window, false);
            if let Some(mon) = self
                .window
                .current_monitor()
                .or_else(|| self.window.primary_monitor())
            {
                set_fullscreen_window_pos(
                    &self.window,
                    mon.position().x,
                    mon.position().y,
                    mon.size().width as i32,
                    mon.size().height as i32,
                );
            }
            self.update_layout();
        }
    }
    /// Время жизни окна: если текущая вкладка ещё в HTML5-fullscreen,
    /// возвращаем хром перед уничтожением событиями навигации.
    fn page_is_video_fullscreen(&self, id: &str) -> bool {
        self.pages.get(id).map(|p| p.is_video_fullscreen).unwrap_or(false)
    }
    pub fn update_layout(&mut self) {
        // В полноэкранном режиме (видео или ручной F11) главный
        // UI-webview физически скрыт (set_visible(false)): одного CSS
        // display:none недостаточно — нативный webview сам занимает
        // верх окна, и его фон просвечивал полосой над страницей.
        // Сюда же приходит WindowEvent::Resized из main.rs — top=0 и
        // скрытый UI держатся при любом ресайзе.
        // КРИТИЧНО: главный UI-webview НЕЛЬЗЯ прятать через
        // set_visible(false) и НЕЛЬЗЯ переводить в
        // MemoryUsageLevel::Low, пока окно НЕ в fullscreen.
        // Контентная вкладка занимает только область НИЖЕ верхней
        // панели (bounds от eff_top, ~92px сверху) — полоса вкладок
        // и адресная строка живут именно в UI-webview на этой полосе.
        // Скрытие UI при открытой вкладке (WebTab) оставляло сверху
        // белый фон окна и полностью убивало верхнее меню.
        // SetIsVisible(false)/Low применяются СТРОГО только к фоновым
        // контентным страницам (suspend_page/resume_page и цикл
        // страниц ниже) — главный webview сюда не входит и не должен
        // входить никогда.
        let _ = self.ui.set_visible(!self.is_video_fullscreen && !self.manual_fs);
        let _ = self.ui.set_bounds(bounds(&self.window, 0, 0.));
        // Инвариант уровня памяти UI: Low — ТОЛЬКО пока он физически
        // скрыт в fullscreen; во всех остальных режимах всегда
        // Normal. Видимая панель не должна попадать под сброс
        // рендерера при давлении памяти от тяжёлой страницы.
        let ui_want_low = self.is_video_fullscreen || self.manual_fs;
        if ui_want_low != self.ui_low {
            use wry::WebViewExtWindows;
            self.ui_low = ui_want_low;
            let _ = self.ui.set_memory_usage_level(if ui_want_low {
                wry::MemoryUsageLevel::Low
            } else {
                wry::MemoryUsageLevel::Normal
            });
        }
        // Split Layout: tab_webview не скрывается и не перекрывает панели UI —
        // он сужается справа на ширину активной панели. Справа в UI-webview
        // видна только сама панель, остальное закрыто вкладкой: фон главного
        // меню вместо раздела всплыть не может ни в одном режиме.
        let shrink = if self.is_video_fullscreen {
            0.
        } else {
            match &self.view_mode {
                ViewMode::SideMenu => MENU_WIDTH,
                ViewMode::InternalPage(_) => INTERNAL_WIDTH,
                ViewMode::WebTab => 0.,
            }
        };
        // При HTML5-fullscreen верхняя полоса скрыта: вкладка с видео
        // занимает всё окно от (0, 0) до (width, height).
        let top = self.eff_top();
        // Полноэкранный режим: Rect вкладки задаём по ПОЛНОМУ
        // прямоугольнику монитора (rcMonitor) в физических пикселях,
        // а не по inner_size окна (невидимая DWM-рамка забирала
        // 7-8px по краям). Оба fullscreen-режима: весь монитор
        // строго от (0, 0) — заголовок скрыт, top = 0, каждый
        // пиксель окна занят webview, фона главного меню сверху нет.
        let fs_rect: Option<Rect> =
            if self.is_video_fullscreen || self.manual_fs {
                self.window
                    .current_monitor()
                    .or_else(|| self.window.primary_monitor())
                    .map(|mon| {
                        let ms = mon.size();
                        let top_phys = if self.is_video_fullscreen || self.manual_fs {
                            0
                        } else {
                            (top as f64 * self.window.scale_factor()).round() as u32
                        };
                        Rect {
                            position: PhysicalPosition::new(0, top_phys).into(),
                            size: PhysicalSize::new(ms.width + 20, ms.height + 20)
                            .into(),
                        }
                    })
            } else {
                None
            };
        for (id, p) in self.pages.iter_mut() {
            let is_current = id == &self.current;
            let _ = p.view.set_visible(is_current);
            if is_current {
                if let Some(rect) = fs_rect {
                    let _ = p.view.set_bounds(rect);
                    // И напрямую в контроллер WebView2 физические
                    // пиксели монитора: wry set_bounds идёт через
                    // логические координаты окна и мог оставлять
                    // дыру по краям — SetBounds(RECT) ставит рендер
                    // строго до последнего пикселя монитора.
                    #[cfg(target_os = "windows")]
                    {
                        use wry::WebViewExtWindows;
                        use windows::Win32::Foundation::RECT;
                        if let Some(hwnd) = window_hwnd(&self.window) {
                            if let Some((_, _, mw, mh)) = monitor_rect(hwnd) {
                                let top_phys = if self.is_video_fullscreen || self.manual_fs {
                                    0
                                } else {
                                    (top as f64 * self.window.scale_factor()).round() as i32
                                };
                                // Те же +20px запаса, что и у окна:
                                // прозрачные края webview уходят за
                                // пределы экрана, видео — на весь монитор.
                                let _ = unsafe {
                                    p.view.controller().SetBounds(RECT {
                                        left: 0,
                                        top: if self.is_video_fullscreen || self.manual_fs {
                                            0
                                        } else {
                                            top_phys
                                        },
                                        right: mw + 20,
                                        bottom: mh + 20,
                                    })
                                };
                            }
                        }
                    }
                } else {
                    let _ = p.view.set_bounds(bounds(&self.window, top, shrink));
                }
            }
        }
    }
    /// Единственная точка смены режима экрана: запоминает новый
    /// взаимоисключающий ViewMode и сразу синхронизирует webview и JS.
    pub fn set_view_mode(&mut self, mode: ViewMode) {
        let changed = self.view_mode != mode;
        if changed {
            self.route_to(&mode);
        }
        self.view_mode = mode;
        if changed {
            self.sync_ui_state();
        } else {
            self.update_layout();
        }
    }
    /// Стек маршрутов: как переход (текущий режим -> `to`) меняет nav_stack.
    /// Инвариант: верхний элемент стека всегда равен view_mode.
    fn route_to(&mut self, to: &ViewMode) {
        // Подкатегории Настроек (уровень ниже корня InternalPage("settings")).
        const SUB: [&str; 5] = [
            "customization",
            "profile",
            "branding",
            "behavior",
            "privacy",
        ];
        match to {
            ViewMode::WebTab => {
                // Полное закрытие панелей: стек начинается заново с вкладки.
                self.nav_stack.clear();
                self.nav_stack.push(ViewMode::WebTab);
            }
            ViewMode::SideMenu => {
                if matches!(self.view_mode, ViewMode::InternalPage(_)) {
                    // ☰ изнутри раздела: меню открывается поверх «чистого»
                    // стека, чтобы «← Назад» из раздела снова вёл в меню.
                    self.nav_stack = vec![ViewMode::WebTab, ViewMode::SideMenu];
                } else if !matches!(self.nav_stack.last(), Some(ViewMode::SideMenu)) {
                    self.nav_stack.push(ViewMode::SideMenu);
                }
            }
            ViewMode::InternalPage(next) => {
                let cur_is_settings = matches!(&self.view_mode, ViewMode::InternalPage(p) if p == "settings");
                let cur_is_subpage =
                    matches!(&self.view_mode, ViewMode::InternalPage(p) if SUB.contains(&p.as_str()));
                if next == "settings" && cur_is_subpage {
                    // «← К категориям»: шаг на уровень ВЫШЕ к корню Настроек,
                    // а НЕ новый элемент поверх подкатегории (иначе петля:
                    // settings -> «← Назад» -> customization). Если корень
                    // Настроек уже в стеке — всплываем к нему, иначе заменяем
                    // верхнюю подкатегорию корнем.
                    if let Some(pos) = self.nav_stack.iter().rposition(
                        |m| matches!(m, ViewMode::InternalPage(p) if p == "settings"),
                    ) {
                        self.nav_stack.truncate(pos + 1);
                    } else if let Some(top) = self.nav_stack.last_mut() {
                        *top = ViewMode::InternalPage("settings".to_owned());
                    }
                } else if cur_is_settings {
                    // Корень Настроек -> подкатегория: кладём поверх.
                    self.nav_stack.push(to.clone());
                } else if matches!(self.view_mode, ViewMode::InternalPage(_)) {
                    // Переход между прочими разделами — заменяем верх стека.
                    if let Some(top) = self.nav_stack.last_mut() {
                        *top = to.clone();
                    }
                } else {
                    // WebTab/SideMenu -> раздел: кладём поверх текущего экрана.
                    self.nav_stack.push(to.clone());
                }
            }
        }
    }
    /// Кнопка «← Назад»: снимаем текущий экран со стека маршрутов и
    /// показываем предыдущий. Если стек опустел (позади больше некуда) —
    /// открываем боковое меню ☰, чтобы сразу выбрать другой пункт,
    /// не нажимая ☰ повторно.
    pub fn go_back(&mut self) {
        self.nav_stack.pop();
        let mode = match self.nav_stack.last().cloned() {
            Some(m) => m,
            None => {
                self.nav_stack.push(ViewMode::SideMenu);
                ViewMode::SideMenu
            }
        };
        if mode != self.view_mode {
            self.view_mode = mode;
            self.sync_ui_state();
        }
    }
    /// Фокус вкладке при наведении мыши на область сайта: первый клик
    /// по странице никогда не уходит впустую на активацию WebView2.
    /// Не срабатывает при открытой панели и пока пользователь активно
    /// работает в UI (адресная строка); не чаще раза в 400 мс.
    pub fn maybe_focus_hover(&mut self, x: f64, y: f64) {
        if self.view_mode != ViewMode::WebTab
            || self.ui_active.elapsed() < Duration::from_millis(1500)
            || self.hover_at.elapsed() < Duration::from_millis(400)
        {
            return;
        }
        let scale = self.window.scale_factor();
        let lx = x / scale;
        let ly = y / scale;
        let w = self.window.inner_size().width as f64 / scale;
        // Тулбар скрыт при HTML5-fullscreen: hover-детект отключён.
        let top = self.eff_top();
        if ly < top as f64 || lx > w {
            return;
        }
        self.hover_at = Instant::now();
        if let Some(p) = self.pages.get(&self.current) {
            let _ = p.view.focus();
        }
    }
    /// Кнопка ☰: SideMenu -> WebTab; из любого другого режима
    /// (в т.ч. InternalPage) -> SideMenu.
    pub fn toggle_side_menu(&mut self) {
        let next = if self.view_mode == ViewMode::SideMenu {
            ViewMode::WebTab
        } else {
            ViewMode::SideMenu
        };
        self.set_view_mode(next);
    }
    /// Синхронизация после смены режима: геометрия tab_webview строго по
    /// ViewMode (WebTab — 100% ширины; SideMenu — ужат на 300px;
    /// InternalPage — ужат на 440px под компактную панель раздела)
    /// + авторитетная нота в JS,
    /// чтобы фронт принудительно спрятал меню и показал нужный раздел.
    pub fn sync_ui_state(&mut self) {
        self.update_layout();
        let payload = match &self.view_mode {
            ViewMode::WebTab => json!("web"),
            ViewMode::SideMenu => json!("side"),
            ViewMode::InternalPage(page) => json!(["internal", page]),
        };
        let _ = self.ui.evaluate_script(&format!(
            "window.eventSplashWaveMC?.(\"view_mode\",{payload})"
        ));
    }
    /// Сброс рабочих наборов памяти в Windows: EmptyWorkingSet для
    /// текущего процесса и всех дочерних msedgewebview2 (браузерный
    /// процесс движка, GPU, сеть, рендереры вкладок) — Windows сразу
    /// выгружает неиспользуемые страницы из ОЗУ. Не-Windows — заглушка.
    /// ВАЖНО: вызывается ТОЛЬКО вручную (кнопка «Очистить память» /
    /// RAM-виджет, команда trim_memory). Автоматические вызовы из
    /// таймера discard(), при закрытии/смене вкладок и навигации
    /// выбивали GPU-текстуры активного WebView2 и давали тусклые
    /// прямоугольные артефакты перерисовки — их больше нет; страницы
    /// при этом и так уничтожаются обычным путём (close_page).
    #[cfg(target_os = "windows")]
    fn trim_working_set_impl() {
        use std::ffi::c_void;
        #[repr(C)]
        struct ProcessEntryW {
            dw_size: u32,
            cnt_usage: u32,
            th32_process_id: u32,
            th32_default_heap_id: usize,
            th32_module_id: u32,
            cnt_threads: u32,
            th32_parent_process_id: u32,
            pc_pri_class_base: i32,
            dw_flags: u32,
            sz_exe_file: [u16; 260],
        }
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut c_void;
            fn GetCurrentProcessId() -> u32;
            fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> *mut c_void;
            fn Process32FirstW(snap: *mut c_void, entry: *mut ProcessEntryW) -> i32;
            fn Process32NextW(snap: *mut c_void, entry: *mut ProcessEntryW) -> i32;
            fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
            fn EmptyWorkingSet(process: *mut c_void) -> i32;
            fn CloseHandle(handle: *mut c_void) -> i32;
        }
        const SNAPPROCESS: u32 = 0x0000_0002;
        const INVALID_HANDLE_VALUE: *mut c_void = -1_isize as *mut c_void;
        unsafe {
            let _ = EmptyWorkingSet(GetCurrentProcess());
            let snap = CreateToolhelp32Snapshot(SNAPPROCESS, 0);
            if snap.is_null() || snap == INVALID_HANDLE_VALUE {
                return;
            }
            let mut procs: Vec<(u32, u32, String)> = Vec::new();
            let mut entry = ProcessEntryW {
                dw_size: std::mem::size_of::<ProcessEntryW>() as u32,
                cnt_usage: 0,
                th32_process_id: 0,
                th32_default_heap_id: 0,
                th32_module_id: 0,
                cnt_threads: 0,
                th32_parent_process_id: 0,
                pc_pri_class_base: 0,
                dw_flags: 0,
                sz_exe_file: [0; 260],
            };
            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    let name = String::from_utf16_lossy(&entry.sz_exe_file)
                        .trim_end_matches('\0')
                        .to_lowercase();
                    procs.push((
                        entry.th32_process_id,
                        entry.th32_parent_process_id,
                        name,
                    ));
                    if Process32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
            // Потомки нашего процесса: процесс браузера WebView2 и его дети
            // (GPU, сеть, рендереры UI и вкладок).
            let me = GetCurrentProcessId();
            let mut frontier = vec![me];
            let mut seen = vec![me];
            let mut targets: Vec<u32> = Vec::new();
            loop {
                let mut next: Vec<u32> = Vec::new();
                for (pid, ppid, name) in &procs {
                    if frontier.contains(ppid) && !seen.contains(pid) {
                        seen.push(*pid);
                        next.push(*pid);
                        if name == "msedgewebview2.exe" {
                            targets.push(*pid);
                        }
                    }
                }
                if next.is_empty() {
                    break;
                }
                frontier = next;
            }
            for pid in targets {
                let h = OpenProcess(0x0100 | 0x0400, 0, pid);
                if !h.is_null() && h != INVALID_HANDLE_VALUE {
                    let _ = EmptyWorkingSet(h);
                    let _ = CloseHandle(h);
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    fn trim_working_set_impl() {}
    fn trim_working_set() {
        Self::trim_working_set_impl()
    }
    pub fn discard(&mut self) {
        self.pages.retain(|k, v| {
            let keep = k == &self.current || v.last.elapsed() < self.timeout;
            if !keep {
                close_page(v);
            }
            keep
        });
        // Жёсткий потолок живых webview: даже если таймер не истёк,
        // держим не больше MAX_LIVE_PAGES вкладок с живыми рендерерами —
        // остальные выгружаем (при возврате на них страница пересоздаётся
        // и перезагружается, как после таймаута). Текущая вкладка
        // защищена всегда; Split Layout показывает только её одну.
        const MAX_LIVE_PAGES: usize = 6;
        if self.pages.len() > MAX_LIVE_PAGES {
            let current = self.current.clone();
            let mut by_last: Vec<(String, Instant)> = self
                .pages
                .iter()
                .filter(|(k, _)| *k != &current)
                .map(|(k, v)| (k.clone(), v.last))
                .collect();
            by_last.sort_by(|a, b| b.1.cmp(&a.1));
            let keep: Vec<String> = by_last
                .into_iter()
                .take(MAX_LIVE_PAGES - 1)
                .map(|(k, _)| k)
                .collect();
            self.pages.retain(|k, v| {
                let still = k == &current || keep.contains(k);
                if !still {
                    close_page(v);
                }
                still
            });
        }
    }
    pub fn receive(&mut self, k: &str, d: Value) {
        // HTML5-fullscreen видео: COM-событие WebView2 ("fullscreen") и
        // JS-перехват fullscreenchange страницы ("video_fullscreen")
        // приходят через Msg::Update именно сюда, в receive().
        // d = {"id": tabId, "on": bool}. Применяем только к текущей
        // вкладке; фоновая вкладка с fullscreen не должна трогать
        // главное окно.
        if k == "fullscreen" || k == "video_fullscreen" {
            let id = d.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let on = d.get("on").and_then(|v| v.as_bool()).unwrap_or(false);
            if let Some(p) = self.pages.get_mut(id) {
                p.is_video_fullscreen = on;
            }
            if id == self.current {
                self.set_video_fullscreen(on);
                let _ = self.ui.evaluate_script(&format!(
                    "window.eventSplashWaveMC?.(\"video_fullscreen\",{on})"
                ));
            }
            return;
        }
        // Предложение сохранить пароль (перехват страницы): в инкогнито
        // (приватное окно или страница inc) пароли не предлагаем.
        // Дальше карточку во фронте показывает и дедуплицирует UI:
        // если такой же логин с тем же паролем уже в vault — молчим.
        // Метаданные страницы (title + favicon из init-скрипта):
        // пересылаем фронту для вкладки по id — настоящие иконка и
        // заголовок вместо голого домена. Инкогнито не отсекаем:
        // заголовок вкладка и так показывает у себя.
        if k == "page_meta" {
            let payload = json!({
                "id": d.get("id").and_then(|v| v.as_str()).unwrap_or(""),
                "title": d.get("title").and_then(|v| v.as_str()).unwrap_or(""),
                "favicon": d.get("favicon").and_then(|v| v.as_str()).unwrap_or(""),
            });
            let _ = self.ui.evaluate_script(&format!(
                "window.eventSplashWaveMC?.(\"page_meta\",{payload})"
            ));
            return;
        }
        if k == "prompt_save_password" {
            let tab_id = d.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let incognito = self.private
                || self
                    .pages
                    .get(tab_id)
                    .map(|p| p.inc)
                    .unwrap_or(false);
            if !incognito {
                let payload = json!({
                    "origin": d.get("origin").and_then(|v| v.as_str()).unwrap_or(""),
                    "username": d.get("username").and_then(|v| v.as_str()).unwrap_or(""),
                    "password": d.get("password").and_then(|v| v.as_str()).unwrap_or(""),
                });
                let _ = self.ui.evaluate_script(&format!(
                    "window.eventSplashWaveMC?.(\"prompt_save_password\",{payload})"
                ));
            }
            return;
        }
        if k == "nav_start" {
            // Старт навигации вкладки: запоминаем (url, момент) и взводим
            // таймаут — зависшая загрузка не должна висеть чёрным экраном.
            let (Some(key), Some(url)) = (d[0].as_str(), d[1].as_str()) else {
                return;
            };
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return;
            }
            let (key, url) = (key.to_owned(), url.to_owned());
            let known = self
                .pages
                .get_mut(&key)
                .map(|p| {
                    p.loading = Some((url.clone(), Instant::now()));
                    true
                })
                .unwrap_or(false);
            if known {
                self.arm_nav_timeout(&key, &url);
                // Нота фронту: Started — полоса загрузки бежит к 75%.
                // Вкладку здесь не трогаем: она видна с самой навигации.
                let _ = self.ui.evaluate_script(&format!(
                    "window.eventSplashWaveMC?.({},{d})",
                    json!("nav_start")
                ));
            }
            return;
        }
        if k == "nav_failed" {
            // NavigationCompleted с IsSuccess == false (нет сети, DNS,
            // сервер недоступен): встроенный экран Edge отключён,
            // показываем нашу заглушку SplashWaveMC. Циклы гасит is_error.
            let tab_id = d.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(p) = self.pages.get_mut(tab_id) {
                if !p.is_error {
                    let failed = p
                        .loading
                        .as_ref()
                        .map(|(u, _)| u.clone())
                        .filter(|u| !u.is_empty())
                        .unwrap_or_else(|| p.url.clone());
                    p.is_error = true;
                    p.loading = None;
                    if !failed.is_empty() {
                        let _ = p.view.load_html(&error_page_net(&failed));
                    }
                    let _ = self.ui.evaluate_script(&format!(
                        "window.eventSplashWaveMC?.({},{d})",
                        json!("nav_error")
                    ));
                }
            }
            return;
        }
        if k == "nav_state" {
            // Ответ страницы на запрос в nav_timeout: document.readyState.
            // Если DOM уже живой — контент начался, заглушку не показываем
            // ни при каких условиях. Если по-прежнему 'loading' и прошло
            // 40+ секунд — страница реально зависла, показываем заглушку.
            let tab_id = d.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let state = d.get("state").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(p) = self.pages.get_mut(tab_id) {
                let pending = p.loading.clone();
                if let Some((u, t)) = pending {
                    if state == "loading" && t.elapsed() >= Duration::from_secs(40) {
                        p.loading = None;
                        p.is_error = true;
                        let _ = p.view.load_html(&error_page(&u));
                        let _ = self.ui.evaluate_script(&format!(
                            "window.eventSplashWaveMC?.({},{d})",
                            json!("nav_error")
                        ));
                    } else if state != "loading" {
                        p.loading = None;
                    }
                }
            }
            return;
        }
        if k == "nav_timeout" {
            let (Some(key), Some(url)) = (d[0].as_str(), d[1].as_str()) else {
                return;
            };
            let force = d.get(2).and_then(|v| v.as_bool()).unwrap_or(false);
            if let Some(p) = self.pages.get_mut(key) {
                let stuck = p
                    .loading
                    .as_ref()
                    .map(|(u, t)| u == url && t.elapsed() >= Duration::from_secs(40))
                    .unwrap_or(false);
                if !stuck {
                    return;
                }
                // Страница фактически ушла на другой адрес (редирект
                // завершился): не перезаписываем загруженный сайт.
                let view_url = p.view.url().ok();
                let redirected = p.url != url
                    || view_url
                        .as_deref()
                        .map(|v| {
                            v != url
                                && (v.starts_with("http://") || v.starts_with("https://"))
                        })
                        .unwrap_or(false);
                if redirected && !force {
                    p.loading = None;
                    return;
                }
                if force {
                    // Hard-таймаут (страница не ответила на запрос
                    // readyState: JS выключен или поток завис) — заглушка.
                    p.loading = None;
                    p.is_error = true;
                    let _ = p.view.load_html(&error_page(url));
                    let _ = self.ui.evaluate_script(&format!(
                        "window.eventSplashWaveMC?.({},{d})",
                        json!("nav_error")
                    ));
                } else {
                    // Спрашиваем саму страницу, жив ли уже DOM
                    // (ответ придёт как nav_state по IPC).
                    let _ = p.view.evaluate_script(
                        "try{window.ipc.postMessage(JSON.stringify({type:'nav_state',state:document.readyState}))}catch(e){}",
                    );
                }
            }
            return;
        }
        let mut loc: Option<(String, String)> = None;
        if k == "location" {
            let Some(key) = d[0].as_str() else { return };
            let Some(url) = d[1].as_str() else { return };
            // Локальные переходы (заглушка таймаута, about:blank) — не адреса
            // для JS: иначе фронт ушёл бы по ним в поиск по кругу.
            let local = url.is_empty()
                || url == "about:blank"
                || url.starts_with("data:")
                || url.starts_with("splashwave://");
            let Some(page) = self.pages.get_mut(key) else {
                return;
            };
            // Любое завершение загрузки (PageLoadEvent::Finished)
            // снимает таймаут БЕЗУСЛОВНО: при редиректе (site.com ->
            // https://site.com) финальный URL отличается от целевого
            // в loading, и сравнение u == url оставляло таймер
            // взведённым — через положенное время он ложно показывал
            // заглушку поверх уже загруженного сайта.
            page.loading = None;
            if url.starts_with("http://") || url.starts_with("https://") {
                page.is_error = false;
            }
            if local {
                return;
            }
            if page.view.url().ok().as_deref() != Some(url) {
                return;
            }
            page.url = url.into();
            loc = Some((key.to_owned(), url.to_owned()));
        }
        if let Some((key, url)) = loc {
            self.after_location(&key, &url);
        }
        let _ = self
            .ui
            .evaluate_script(&format!("window.eventSplashWaveMC?.({},{d})", json!(k)));
    }
    /// Взводит таймаут загрузки: тяжёлые страницы с медиа могут
    /// догружаться дольше прежних 15 секунд, поэтому мягкая проверка
    /// — через 40 секунд (nav_timeout спрашивает у страницы
    /// document.readyState и показывает заглушку только если DOM
    /// так и не ожил), а жёсткая (force) — ещё через 35 секунд для
    /// случаев, когда страница на запрос не отвечает вовсе.
    fn arm_nav_timeout(&self, key: &str, url: &str) {
        let proxy = self.proxy.clone();
        let id = self.window.id();
        let (key, url) = (key.to_owned(), url.to_owned());
        let (key2, url2, proxy2) = (key.clone(), url.clone(), proxy.clone());
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(40)).await;
            let _ = proxy.send_event(Msg::Update(id, "nav_timeout", json!([key, url])));
        });
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(75)).await;
            let _ = proxy2.send_event(Msg::Update(id, "nav_timeout", json!([key2, url2, true])));
        });
    }
    /// Перезагрузка активной страницы. Если сейчас показана локальная
    /// заглушка таймаута (about:blank), reload() перегрузил бы её саму —
    /// вместо этого заново грузим целевой адрес страницы.
    /// После загрузки страницы: автоперевод (если включён) и удаление
    /// сторонних cookie по выбранному режиму.
    fn after_location(&mut self, key: &str, url: &str) {
        if self.translate
            && key == self.current
            && (url.starts_with("http://") || url.starts_with("https://"))
        {
            if let Some(p) = self.pages.get(key) {
                let _ = p.view.evaluate_script(&collect_script(&self.translate_lang));
            }
        }
        let sweep = match self.cookies_mode.as_str() {
            "block_all" => true,
            "block_incognito" => self
                .pages
                .get(key)
                .map(|p| p.inc)
                .unwrap_or(false),
            _ => false,
        };
        if sweep {
            let host = origin_of(url);
            if let Some(p) = self.pages.get(key) {
                if let Ok(cookies) = p.view.cookies_for_url(url) {
                    for c in &cookies {
                        let dom = c.domain().unwrap_or("").trim_start_matches('.');
                        let party = !dom.is_empty()
                            && dom != host
                            && !host.ends_with(&format!(".{dom}"))
                            && !dom.ends_with(&format!(".{host}"));
                        if party {
                            let _ = p.view.delete_cookie(c);
                        }
                    }
                }
            }
        }
    }
    /// Применить скрипт замены переведённого текста (пришёл из tokio-задачи
    /// перевода через Msg::ApplyTranslate в event loop потоке).
    pub fn apply_translate(&mut self, key: &str, script: &str) {
        if let Some(p) = self.pages.get(key) {
            let _ = p.view.evaluate_script(script);
        }
    }
    pub fn reload_current(&mut self) -> Result<()> {
        let retry = self.pages.get(&self.current).and_then(|p| {
            let cur = p.view.url().ok()?;
            let local = cur.is_empty()
                || cur == "about:blank"
                || cur.starts_with("data:")
                || cur.starts_with("splashwave://");
            local.then(|| p.url.clone())
        });
        if let Some(u) = retry.filter(|u| !u.is_empty()) {
            if let Some(p) = self.pages.get_mut(&self.current) {
                p.view.load_url(&u)?;
                p.is_error = false;
                p.loading = Some((u, Instant::now()));
                let _ = p.view.focus();
            }
            return Ok(());
        }
        match self.pages.get(&self.current) {
            Some(p) => {
                p.view.reload()?;
                // Фокус странице: первый клик после перезагрузки — сразу по делу.
                let _ = p.view.focus();
            }
            None => self.ui.reload()?,
        }
        Ok(())
    }
    /// Внешняя ссылка (аргумент запуска): просим фронт открыть её
    /// НОВОЙ ВКЛАДКОЙ внутри обычного UI — страница грузится штатным
    /// путём view()/update_layout() под шапкой, полноэкранные флаги
    /// не трогаем. Фронт отвечает external_done; до этого повторяем
    /// отправку на каждом view (страховка от гонки на старте).
    fn flush_pending_open_url(&mut self) {
        if let Some(url) = self.pending_open_url.clone() {
            let _ = self.ui.evaluate_script(&format!(
                "window.eventSplashWaveMC?.(\"open_external\",{})",
                json!(url)
            ));
        }
    }
    fn view(&mut self, s: View) -> Result<()> {
        self.top = s.top;
        self.timeout = Duration::from_secs(s.timer.saturating_mul(60));
        self.tab_ids = s.ids.clone();
        // Смена вкладки по правилу режима — всегда WebTab (ниже ещё навигация).
        let switched = self.current != s.id;
        if switched {
            if let Some(p) = self.pages.get_mut(&self.current) {
                p.last = Instant::now();
            }
        }
        self.pages.retain(|k, v| {
            let keep = s.ids.contains(k);
            if !keep {
                // Закрытую вкладку сначала корректно закрываем в WebView2.
                close_page(v);
            }
            keep
        });
        let url = normalize_url(&s.url, &s.engine);
        let prev_key = self.current.clone();
        self.current = s.id.clone();
        // Смена вкладки во время HTML5-fullscreen видео: новая вкладка
        // не в fullscreen — возвращаем хром и обычный размер окна
        // (если вручную не включён F11) и уведомляем фронт.
        if switched && self.is_video_fullscreen && !self.page_is_video_fullscreen(&self.current) {
            self.set_video_fullscreen(false);
            let _ = self
                .ui
                .evaluate_script("window.eventSplashWaveMC?.(\"video_fullscreen\",false)");
        }
        // Настоящая навигация (новый URL или страницы ещё нет — переход
        // со стартовой страницы на внешний сайт): страница обязана
        // подняться на передний план, иначе поверх настроек останется
        // чёрный/пустой экран.
        let navigates = !url.is_empty()
            && self
                .pages
                .get(&self.current)
                .map(|p| &p.url != &url)
                .unwrap_or(true);
        // Рабочие наборы здесь НЕ сбрасываем (EmptyWorkingSet выбивал
        // GPU-текстуры активного окна — артефакты). Сброс — только
        // вручную по кнопке «Очистить память» (trim_memory).
        // Режим экрана взаимоисключающий: смена вкладки или навигация по
        // URL -> WebTab; иначе ровно из panel фронта (20 -> SideMenu,
        // номер раздела -> InternalPage, -1 -> WebTab). Подпанели внутри
        // настроек остаются InternalPage — меню ☰ не открывается.
        let mode = if switched || navigates {
            ViewMode::WebTab
        } else {
            ViewMode::from_panel(s.panel.unwrap_or(-1))
        };
        self.set_view_mode(mode);
        if switched {
            // RAM: ушедшую вкладку замораживаем (TrySuspend + Low),
            // вернувшуюся — пробуждаем (Resume + Normal). Сначала явно
            // прячем старую: IsVisible=false обязателен для TrySuspend.
            if let Some(p) = self.pages.get_mut(&prev_key) {
                let _ = p.view.set_visible(false);
                suspend_page(p);
            }
            if let Some(p) = self.pages.get_mut(&self.current) {
                let _ = p.view.set_visible(true);
                resume_page(p);
            }
        }
        if url.is_empty() {
            // Пустой адрес = стартовая страница: load_url("") запрещён,
            // показываем UI со Speed Dial и убираем страницу.
            if let Some(p) = self.pages.remove(&self.current) {
                close_page(&p);
            }
            self.update_layout();
            self.ui.focus()?;
            self.flush_pending_open_url();
            return Ok(());
        }
        if !url.starts_with("https://") && !url.starts_with("http://") {
            bail!("Разрешены только HTTP и HTTPS")
        }
        if navigates {
            // Поднимаем tab_webview ДО старта навигации: видимость и размеры
            // гарантируем явно, чтобы WebView2 не остался с bounds 0x0 под UI
            // (чёрный экран). Mutex/RwLock вокруг webview в проекте нет: всё
            // живёт в потоке event loop, заимствование HashMap — не блокировка.
            // eff_top до изменяемого заимствования self.pages (E0502).
            // При navigate-скрытии HTML5-fullscreen хром не должен
            // снова всплывать под видео: bounds от eff_top.
            let top = self.eff_top();
            if let Some(p) = self.pages.get_mut(&self.current) {
                let _ = p.view.set_visible(true);
                let _ = p.view.set_bounds(bounds(&self.window, top, 0.));
                p.loading = None;
            }
            self.update_layout();
        }
        if let Some(p) = self.pages.get_mut(&self.current) {
            if p.url != url {
                // load_url не блокирует поток: лишь запускает навигацию.
                // p.url обновляем только при успешном запуске, иначе
                // повторный ввод того же адреса сможет повторить попытку.
                p.view.load_url(&url)?;
                p.url = url.clone();
                p.loading = Some((url.clone(), Instant::now()));
                // Сразу после load_url отдаём фокус вкладке: сейчас фокус
                // в UI (адресная строка), без этого первый клик по
                // результатам поиска уходит на активацию WebView2.
                let _ = p.view.focus();
            }
        } else {
            let id = self.window.id();
            let key = self.current.clone();
            let a = self.proxy.clone();
            let b = a.clone();
            let c = a.clone();
            let d = a.clone();
            let e = a.clone();
            let js_off = self.perms.lock().map(|p| p.js_disabled).unwrap_or(false);
            let perms_popup = self.perms.clone();
            let key_popup = key.clone();
            let key_tr = key.clone();
            let key_fs = key.clone();
            let key_pw = key.clone();
            let key_meta = key.clone();
            let init=format!(r#"window.SplashWaveMC=Object.freeze({{version:'0.1.0',addStyle(css){{let el=document.createElement('style');el.textContent=css;document.documentElement.append(el)}}}});window.addEventListener('DOMContentLoaded',()=>{{SplashWaveMC.addStyle({});{}\n}});"#,json!(s.css),s.script).replace("\\n});","\n});");
            let navp = a.clone();
            let mut builder=WebViewBuilder::new_with_web_context(&mut self.ctx).with_incognito(self.private || s.inc).with_bounds(bounds(&self.window,self.top,0.)).with_visible(true).with_background_color((25,25,30,255)).with_user_agent(ui::USER_AGENT).with_devtools(true)
 .with_navigation_handler(move |u|{if u.starts_with("https://")||u.starts_with("http://")||u.starts_with("about:")||u.starts_with("data:")||u.starts_with("blob:"){return true;}if u.starts_with("tg:")||u.contains("://"){let _=navp.send_event(Msg::Command(id,"open_external_url".into(),json!(u.to_owned())));}false})
 .with_on_page_load_handler(move|event,url|{match event{PageLoadEvent::Started=>{let _=e.send_event(Msg::Update(id,"nav_start",json!([key,url])));}PageLoadEvent::Finished=>{let _=a.send_event(Msg::Update(id,"location",json!([key,url])));}}})
 .with_new_window_req_handler(move|url,_|{if url.starts_with("https://")||url.starts_with("http://"){let mode=perms_popup.try_lock().ok().map(|p|p.popups.clone()).unwrap_or_else(||"block".to_owned());if mode=="block"{return NewWindowResponse::Deny;}let _=b.send_event(Msg::Command(id,"open_here".into(),json!([key_popup,url])));}NewWindowResponse::Deny})
 .with_download_started_handler(move|url,_|{let _=c.send_event(Msg::Command(id,"download".into(),json!(url)));false})
 .with_initialization_script("addEventListener('keydown',e=>{if(e.isTrusted&&(e.key==='F11'||e.key==='Escape'||(e.ctrlKey||e.metaKey)&&['f','t','h','p','j','l','w'].includes(e.key.toLowerCase()))){e.preventDefault();window.ipc.postMessage(JSON.stringify({key:e.key,ctrlKey:e.ctrlKey,metaKey:e.metaKey,shiftKey:e.shiftKey}))}},true)")
 .with_ipc_handler(move|r|{let body=r.body();if body.len()<2000000{if let Ok(data)=serde_json::from_str::<Value>(body){if let Some("search_new_tab")=data["type"].as_str(){if let Some(q)=data["query"].as_str(){let _=d.send_event(Msg::Command(id,"search_new_tab".into(),json!(q)));}}else if let Some("translate_dom")=data["type"].as_str(){let _=d.send_event(Msg::Command(id,"translate_dom".into(),json!([key_tr,data])));}else if let Some("translate_page")=data["type"].as_str(){let _=d.send_event(Msg::Command(id,"translate_page".into(),json!([key_tr])));}else if let Some("prompt_save_password")=data["type"].as_str(){let _=d.send_event(Msg::Update(id,"prompt_save_password",json!({"id":key_pw,"origin":data["origin"].as_str().unwrap_or(""),"username":data["username"].as_str().unwrap_or(""),"password":data["password"].as_str().unwrap_or("")})));}else if let Some("nav_state")=data["type"].as_str(){let _=d.send_event(Msg::Update(id,"nav_state",json!({"id":key_meta,"state":data["state"].as_str().unwrap_or("")})));}else if let Some("page_meta")=data["type"].as_str(){let _=d.send_event(Msg::Update(id,"page_meta",json!({"id":key_meta,"title":data["title"].as_str().unwrap_or(""),"favicon":data["favicon"].as_str().unwrap_or("")})));}else if let Some("video_fullscreen")=data["type"].as_str(){let on=data["active"].as_bool().unwrap_or(false);println!("FS event: {:?}",on);let _=d.send_event(Msg::Update(id,"video_fullscreen",json!({"id":key_fs,"on":on})));}else if let Some("f"|"F"|"t"|"T"|"h"|"j"|"l"|"p"|"w"|"F11"|"Escape")=data["key"].as_str(){let _=d.send_event(Msg::Update(id,"key",data));}}}})
 .with_initialization_script("try{var swFs=function(){var el=document.fullscreenElement||document.webkitFullscreenElement||null;try{if(el){if(!document.getElementById('sw-fs-fix')){var st=document.createElement('style');st.id='sw-fs-fix';st.textContent='html,body{background:#000!important;overflow:hidden!important;margin:0!important;padding:0!important}:fullscreen,:-webkit-full-screen{width:100vw!important;height:100vh!important;background:#000!important}';(document.head||document.documentElement).appendChild(st);}}else{var old=document.getElementById('sw-fs-fix');if(old)old.remove();}}catch(err){}try{window.ipc.postMessage(JSON.stringify({type:'video_fullscreen',active:!!el}));}catch(err){}};document.addEventListener('fullscreenchange',swFs,true);document.addEventListener('webkitfullscreenchange',swFs,true);}catch(err){}")
 .with_initialization_script("try{(function(){var lastK='',lastT=0;function vis(el){return el&&el.getClientRects().length>0&&!el.disabled;}function findUser(pw){var f=pw.closest?pw.closest('form'):null;var roots=f?[f,document]:[document];var sels=['input[autocomplete=\"username\"]','input[type=\"email\"]','input[name*=\"user\" i]','input[name*=\"login\" i]','input[name*=\"email\" i]','input[id*=\"user\" i]','input[id*=\"login\" i]'];for(var r=0;r<roots.length;r++){for(var s=0;s<sels.length;s++){var n=roots[r].querySelector(sels[s]);if(n&&vis(n))return n.value||'';}}var all=Array.prototype.slice.call((f||document).querySelectorAll('input'));var idx=all.indexOf(pw);for(var i=idx-1;i>=0;i--){var t=all[i].type;if((t==='text'||t==='tel'||t==='')&&vis(all[i]))return all[i].value||'';}return '';}function fire(){var h=location.hostname;if(location.protocol!=='https:'&&h!=='localhost'&&h!=='127.0.0.1'&&h!=='[::1]')return;var pws=document.querySelectorAll('input[type=\"password\"]');var pw=null;for(var i=0;i<pws.length;i++){if(pws[i].value){pw=pws[i];break;}}if(!pw)return;var user=findUser(pw);var k=location.origin+'|'+user;var now=Date.now();if(k===lastK&&now-lastT<2000)return;lastK=k;lastT=now;try{window.ipc.postMessage(JSON.stringify({type:'prompt_save_password',origin:location.origin,username:user,password:pw.value}));}catch(err){}}document.addEventListener('submit',function(){setTimeout(fire,0);},true);document.addEventListener('keydown',function(e){if(e.key==='Enter'&&e.target&&e.target.type==='password')setTimeout(fire,50);},true);document.addEventListener('click',function(e){var t=e.target;if(t&&t.closest&&t.closest('button[type=\"submit\"],input[type=\"submit\"],button:not([type])'))setTimeout(fire,50);},true);})();}catch(err){}")
 .with_initialization_script("try{window.open=function(u){if(u)window.location.href=u;return null;};document.addEventListener('click',function(e){if(e.button!==0||e.ctrlKey||e.metaKey||e.shiftKey||e.altKey)return;var a=e.target&&e.target.closest?e.target.closest('a[href]'):null;if(!a||a.hasAttribute('download'))return;var h=a.href||'';if((h.indexOf('http://')===0||h.indexOf('https://')===0)&&(a.getAttribute('target')||'').toLowerCase()==='_blank'){e.preventDefault();e.stopPropagation();window.location.href=h;}},true);}catch(err){}")
 .with_initialization_script("try{var cm=null;function cmClose(){if(cm){cm.remove();cm=null;}}document.addEventListener('mousedown',function(e){if(cm&&e.button===0&&!cm.contains(e.target))cmClose();},true);document.addEventListener('keydown',function(e){if(e.key==='Escape')cmClose();},true);window.addEventListener('blur',cmClose);document.addEventListener('contextmenu',function(e){if(e.defaultPrevented)return;var sel0=window.getSelection();var selText0=sel0?sel0.toString().trim():'';if(!selText0&&e.target&&e.target.closest&&e.target.closest('canvas,wc-chess-board,.board'))return;e.preventDefault();e.stopPropagation();cmClose();var sel=window.getSelection();var text=sel?sel.toString():'';var selText=text.trim();var tgt=e.target;var field=tgt&&tgt.closest?tgt.closest('input,textarea'):null;var editable=!!(tgt&&tgt.isContentEditable);var items=[];function item(label,fn){items.push({label:label,fn:fn});}if(selText.length>0){item('Копировать',function(){var ok=false;try{ok=document.execCommand('copy');}catch(err){}if(!ok&&navigator.clipboard&&navigator.clipboard.writeText){navigator.clipboard.writeText(text).catch(function(){});}});var snip=selText.slice(0,25)+(selText.length>25?'...':'');item('Найти «'+snip+'» в браузере',function(){try{window.ipc.postMessage(JSON.stringify({type:'search_new_tab',query:selText.slice(0,1000)}));}catch(err){}});item('Перевести страницу',function(){try{window.ipc.postMessage(JSON.stringify({type:'translate_page'}));}catch(err){}});item('Выделить всё',function(){try{document.execCommand('selectAll');}catch(err){}});}else{item('Назад',function(){window.history.back();});item('Вперёд',function(){window.history.forward();});item('Перезагрузить',function(){window.location.reload();});item('Перевести страницу',function(){try{window.ipc.postMessage(JSON.stringify({type:'translate_page'}));}catch(err){}});item('Выделить всё',function(){try{document.execCommand('selectAll');}catch(err){}});if(field||editable){item('Вставить',function(){var el=field||tgt;var paste=function(t){try{el.focus();if(el.setRangeText){var s=typeof el.selectionStart==='number'?el.selectionStart:0;var en=typeof el.selectionEnd==='number'?el.selectionEnd:s;el.setRangeText(t,s,en,'end');el.dispatchEvent(new Event('input',{bubbles:true}));}else{document.execCommand('paste');}}catch(err){try{document.execCommand('paste');}catch(e2){}}};if(navigator.clipboard&&navigator.clipboard.readText){navigator.clipboard.readText().then(paste).catch(function(){try{document.execCommand('paste');}catch(err){}});}else{try{document.execCommand('paste');}catch(err){}}});}}cm=document.createElement('div');cm.style.cssText='position:fixed;z-index:2147483647;min-width:190px;padding:5px;background:#1d1f26;color:#e8e8f2;border:1px solid rgba(255,255,255,0.12);border-radius:9px;box-shadow:0 10px 32px rgba(0,0,0,0.5);font:13px system-ui,sans-serif;';items.forEach(function(it){var b=document.createElement('div');b.textContent=it.label;b.style.cssText='padding:6px 11px;border-radius:6px;cursor:pointer;white-space:nowrap;';b.addEventListener('mouseenter',function(){b.style.background='rgba(167,139,250,0.25)';});b.addEventListener('mouseleave',function(){b.style.background='transparent';});b.addEventListener('click',function(ev){ev.stopPropagation();cmClose();it.fn();});cm.appendChild(b);});document.body.appendChild(cm);var x=e.clientX,y=e.clientY;var mw=cm.offsetWidth,mh=cm.offsetHeight;if(x+mw>window.innerWidth-6)x=Math.max(6,window.innerWidth-mw-6);if(y+mh>window.innerHeight-6)y=Math.max(6,window.innerHeight-mh-6);cm.style.left=x+'px';cm.style.top=y+'px';},false);}catch(err){}")
 .with_initialization_script("try{(function(){var last='';function bestIcon(){var best='',bs=-1;document.querySelectorAll('link[rel~=icon],link[rel=\"apple-touch-icon\"],link[rel=\"apple-touch-icon-precomposed\"]').forEach(function(l){var href=l.href;if(!href||href.indexOf('blob:')===0)return;var rel=l.getAttribute('rel')||'';var sizes=(l.getAttribute('sizes')||'').trim();var mx=0;if(rel.indexOf('apple')<0&&/\\bany\\b/i.test(sizes))mx=512;else sizes.split(/\\s+/).forEach(function(s){var m=/^(\\d+)x(\\d+)$/i.exec(s);if(m)mx=Math.max(mx,parseInt(m[1],10));});var svg=/svg/i.test(l.getAttribute('type')||'')||/\\.svg($|[?#])/i.test(href);var sc=svg?10000:0;if(rel.indexOf('apple-touch-icon')>=0)sc+=5000;sc+=mx||(rel.indexOf('apple-touch-icon')>=0?180:16);if(sc>bs){bs=sc;best=href;}});return best;}function send(){try{var m=JSON.stringify({type:'page_meta',title:document.title||'',favicon:bestIcon()});if(m===last)return;last=m;window.ipc.postMessage(m);}catch(err){}}document.addEventListener('DOMContentLoaded',send);window.addEventListener('load',send);function watch(){try{var h=document.head||document.documentElement;if(h)new MutationObserver(send).observe(h,{childList:true,subtree:true,characterData:true,attributes:true,attributeFilter:['href','rel','sizes','type']});}catch(err){}}if(document.head)watch();else document.addEventListener('DOMContentLoaded',watch);setTimeout(send,300);})();}catch(err){}")
 .with_initialization_script(init).with_url(&url);
            if js_off {
                builder = builder.with_javascript_disabled();
            }
            // Экономные флаги WebView2 (Windows): лимит дискового кэша
            // 32 МБ и отключение невостребованных подсистем движка
            // (свой переводчик ходит в API сам, кастинг/подсказки не нужны).
            #[cfg(target_os = "windows")]
            {
                use wry::WebViewBuilderExtWindows as _;
                builder = builder.with_additional_browser_args(ui::SLIM_WEBVIEW_ARGS);
            }
            let view = builder.build_as_child(&self.window)?;
            attach_permissions(&view, self.perms.clone());
            attach_memory_slim(&view);
            attach_video_fullscreen(
                &view,
                self.current.clone(),
                self.window.id(),
                self.proxy.clone(),
            );
            attach_error_page_guard(
                &view,
                self.current.clone(),
                self.window.id(),
                self.proxy.clone(),
            );
            let loading = Some((url.clone(), Instant::now()));
            self.pages.insert(
                self.current.clone(),
                Page {
                    view,
                    last: Instant::now(),
                    url,
                    inc: self.private || s.inc,
                    loading,
                    suspended: false,
                    is_video_fullscreen: false,
                    is_error: false,
                },
            );
        }
        self.update_layout();
        if self.view_mode.is_internal() {
            self.ui.focus()?;
        }
        if let Some(p) = self.pages.get(&self.current) {
            p.view.zoom(s.zoom / 100.)?;
        }
        if self.view_mode == ViewMode::WebTab {
            // Фокус — вкладке: после навигации/смены вкладки/открытия
            // попапа первый клик по странице полноценный, а панель
            // (InternalPage/SideMenu) фокус не перехватывает.
            if let Some(p) = self.pages.get(&self.current) {
                let _ = p.view.focus();
            }
        }
        // Финальную видимость/геометрию подтверждает update_layout()
        // по ViewMode; боковая панель (SideMenu) учтена там же.
        self.flush_pending_open_url();
        Ok(())
    }
    fn save(&mut self, d: &Value, db: &Db) -> Result<()> {
        // Живые настройки из фронта фиксируем в Rust сразу: переводчик,
        // cookie, разрешения и папка загрузок действуют без перезапуска.
        self.translate = d["translate"].as_bool().unwrap_or(self.translate);
        if let Some(lang) = d["translateLang"].as_str() {
            self.translate_lang = normalize_lang(lang);
        }
        if let Some(eng) = d["engine"].as_str() {
            self.engine = eng.to_owned();
        }
        if let Some(mode) = d["cookies"].as_str() {
            self.cookies_mode = mode.to_owned();
        }
        if let Some(dir) = d["downloadDir"].as_str().filter(|s| !s.is_empty()) {
            self.download_dir = PathBuf::from(dir);
        }
        if let Ok(mut p) = self.perms.lock() {
            *p = PermState::from_state(d);
        }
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
            if stored["saveTabs"].as_bool() == Some(false) {
                // Сессия вкладок выключена: в БД только чистая стартовая.
                if let Some(obj) = stored.as_object_mut() {
                    obj.insert(
                        "tabs".into(),
                        json!([{"id": "fresh", "url": "", "back": [], "next": [], "inc": false}]),
                    );
                    obj.insert("active".into(), json!(0));
                }
            }
            db.save(&self.profile, &stored.to_string())?;
        }
        self.window
            .set_title(d["brand"].as_str().unwrap_or("SplashWaveMC - Браузер"));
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
                Some(Audio::load(media_bytes(&self.profile, sound)?)?)
            }
        }
        self.sync_sfx("typing", d["typingSfx"].as_str().unwrap_or(""));
        self.sync_sfx("click", d["clickSfx"].as_str().unwrap_or(""));
        self.sync_sfx("newtab", d["newTabSfx"].as_str().unwrap_or(""));
        self.sync_sfx("closetab", d["closeTabSfx"].as_str().unwrap_or(""));
        if let Some(a) = &mut self.typing_sfx {
            a.set_volume(d["typingVol"].as_f64().unwrap_or(70.0) as f32 / 100.0);
        }
        Ok(())
    }
    /// Синхронизация SFX-слота со state: декодируем только при смене URL
    /// (файл перечитывается с диска медиа-папки). Ошибка загрузки молча
    /// оставляет слот пустым — звук не должен ломать синхронизацию UI.
    fn sync_sfx(&mut self, kind: &str, src: &str) {
        let (slot, cur): (&mut Option<Audio>, &mut String) = match kind {
            "typing" => (&mut self.typing_sfx, &mut self.typing_sfx_src),
            "click" => (&mut self.click_sfx, &mut self.click_sfx_src),
            "newtab" => (&mut self.newtab_sfx, &mut self.newtab_sfx_src),
            _ => (&mut self.closetab_sfx, &mut self.closetab_sfx_src),
        };
        if src == cur.as_str() {
            return;
        }
        *cur = src.to_owned();
        *slot = if src.is_empty() {
            None
        } else {
            media_bytes(&self.profile, src)
                .ok()
                .and_then(|b| Audio::load(b).ok())
        };
    }
    pub fn command(&mut self, cmd: &str, d: &Value, db: &Db) -> Result<()> {
        self.ui_active = Instant::now();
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
            "open_external_url" => {
                // Внешний протокол (tg://resolve?... и т.п.): отдаём
                // системе в отдельном потоке, цикл событий не ждёт.
                let url = text.to_owned();
                std::thread::spawn(move || {
                    let _ = std::process::Command::new("cmd")
                        .args(["/C", "start", "", &url])
                        .spawn();
                });
            }
            "external_done" => {
                self.pending_open_url = None;
            }
            "set_view_mode" => {
                self.set_view_mode(ViewMode::from_json(d));
            }
            "toggle_menu" => {
                self.toggle_side_menu();
            }
            "back" => {
                self.go_back();
            }
            "translate_dom" => {
                // Тексты из страницы -> перевод на бэкенде (без CSP/CORS) ->
                // замена в DOM исходной вкладки по токену этой выдачи.
                let key = d[0].as_str().unwrap_or_default().to_owned();
                let token = d[1]["token"].as_u64().unwrap_or(0);
                let raw_lang = d[1]["target_lang"].as_str().unwrap_or("");
                let lang = if raw_lang.trim().is_empty() {
                    normalize_lang(&self.translate_lang.clone())
                } else {
                    normalize_lang(raw_lang)
                };
                let texts: Vec<String> = d[1]["texts"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_owned()))
                            .collect()
                    })
                    .unwrap_or_default();
                if !texts.is_empty() && !key.is_empty() {
                    let proxy = self.proxy.clone();
                    let wid = self.window.id();
                    tokio::spawn(async move {
                        match translate_batch(&lang, &texts).await {
                            Ok(out) => {
                                let _ = proxy.send_event(Msg::ApplyTranslate(
                                    wid,
                                    key,
                                    apply_script(token, &out),
                                ));
                            }
                            Err(e) => eprintln!("Translate error: {:?}", e),
                        }
                    });
                }
            }
            "translate_page" => {
                // Пункт контекстного меню той же страницы: сбор узлов
                // именно в ней (ключ вкладки приходит из IPC-замыкания).
                let key = d[0].as_str().unwrap_or_default();
                let script = collect_script(&self.translate_lang.clone());
                if let Some(p) = self.pages.get(key) {
                    let _ = p.view.evaluate_script(&script);
                }
            }
            "search_new_tab" => {
                // Контекстное меню страницы: новая соседняя вкладка с
                // поиском выделенного текста в движке по умолчанию.
                let url = search_url(&self.engine.clone(), text);
                self.receive("search_new_tab", json!(url));
            }
            "open_here" => {
                // Гарантированная загрузка перехваченного target=_blank /
                // window.open в исходной вкладке (JS-перехватчик в странице
                // обычно справляется сам — это железобетонный тыл в Rust).
                let key = d[0].as_str().unwrap_or_default().to_owned();
                let url = d[1].as_str().unwrap_or_default().to_owned();
                if (url.starts_with("http://") || url.starts_with("https://"))
                    && !key.is_empty()
                {
                    if let Some(p) = self.pages.get_mut(&key) {
                        let _ = p.view.load_url(&url);
                        p.url = url.clone();
                        p.loading = Some((url.clone(), Instant::now()));
                        let _ = p.view.focus();
                    }
                    // Геометрию/видимость подтверждает layout: страница
                    // остаётся строго в рабочей области под шапкой,
                    // UI не перекрывается даже после внешней навигации.
                    self.update_layout();
                }
            }
            "reset_background" => {
                // Сброс фона стартовой страницы: затираем пути/ссылки
                // пользовательского фото и видео в SQLite (KV-состояние
                // профиля) и уведомляем фронт — Speed Dial мгновенно
                // возвращается к стандартному фону SplashWaveMC.
                if !self.private {
                    let mut state: Value =
                        serde_json::from_str(&db.load(&self.profile))
                            .unwrap_or_else(|_| json!({}));
                    if let Some(obj) = state.as_object_mut() {
                        obj.insert("bgimg".into(), json!(""));
                        obj.insert("video".into(), json!(""));
                    }
                    db.save(&self.profile, &state.to_string())?;
                }
                self.receive(
                    "background_reset",
                    json!({"bgimg": "", "video": ""}),
                );
            }
            "remove_png_sticker" | "clear_sticker" => {
                // Кнопка «Удалить PNG-объект» (Настройки → Кастомизация):
                // Rust затирает путь и координаты стикера в SQLite
                // (clear_png_sticker) и уведомляет фронт нотой
                // png_removed — перетаскиваемый PNG на стартовой
                // странице исчезает мгновенно, без перезапуска.
                if !self.private {
                    db.clear_png_sticker(&self.profile)?;
                }
                self.receive("png_removed", json!({ "png": "", "x": 10, "y": 20 }));
            }
            "reorder_tabs" => {
                // Перестановка вкладок drag-and-drop. Фронт уже применил порядок
                // локально; здесь фиксируем тот же в self.tab_ids — по готовому
                // списку ids, либо индексами с проверкой границ. Активная
                // вкладка хранится по ID (self.current) и не переключается.
                let ids: Option<Vec<String>> = d["ids"].as_array().map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(|s: &str| s.to_owned())
                        .collect()
                });
                if let Some(ids) = ids.filter(|v| !v.is_empty()) {
                    self.tab_ids = ids;
                } else if let (Some(from), Some(to)) = (
                    d["from_index"].as_u64().map(|n| n as usize),
                    d["to_index"].as_u64().map(|n| n as usize),
                ) {
                    if from < self.tab_ids.len() && to < self.tab_ids.len() {
                        let tab = self.tab_ids.remove(from);
                        self.tab_ids.insert(to, tab);
                    }
                }
                self.receive("tabs_reordered", json!(self.tab_ids));
            }
            "save" => self.save(d, db)?,
            "history_add" => {
                if !self.private
                    && (text.starts_with("http://") || text.starts_with("https://"))
                {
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
            "drag" => {
                // В полноэкранном режиме окно не двигаем: ручной F11
                // (manual_fs) и HTML5-видео на весь экран
                // (is_video_fullscreen) — жёсткая блокировка. Окно в
                // maximized перетаскивание по-прежнему разрешено (как
                // в Chrome), поэтому is_maximized здесь не проверяем.
                if !self.manual_fs && !self.is_video_fullscreen {
                    self.window.drag_window()?;
                }
            }
            "max" => self.window.set_maximized(!self.window.is_maximized()),
            // Ручной полноэкранный режим по геометрии монитора (см.
            // toggle_fullscreen): стандартный Borderless оставляет
            // чёрные поля по бокам на безрамочном окне с WebView2.
            "full" => self.toggle_fullscreen(),
            "play" => {
                if let Some(s) = &self.sound {
                    s.play()
                }
            }
            // Звуки действий UI (кастомизация): typing — печать в адресной/
            // поисковой строке (громкость — typingVol), остальные — клик
            // по кнопке, новая/закрытая вкладка. Пустой слот — молчание.
            "sfx" => {
                let play = |s: &Option<Audio>| {
                    if let Some(a) = s {
                        a.play()
                    }
                };
                match text {
                    "typing" => play(&self.typing_sfx),
                    "click" => play(&self.click_sfx),
                    "newtab" => play(&self.newtab_sfx),
                    "closetab" => play(&self.closetab_sfx),
                    _ => {}
                }
            }
            // Виджет RAM на стартовой странице: рабочий набор процесса, МБ.
            "ram_info" => {
                self.receive("ram_info", json!(process_memory_mb()));
            }
            "pick" => {
                let (k, types): (&'static str, &[&str]) = match text {
                    "png" => ("png", &["png"]),
                    "logo" => ("logo", &["png", "ico"]),
                    "sound" => ("sound", &["ogg", "wav", "mp3"]),
                    "bgimg" => ("bgimg", &["png", "jpg", "jpeg", "webp"]),
                    "avatar" => ("avatar", &["png", "jpg", "jpeg", "webp"]),
                    "typingSfx" => ("typingSfx", &["ogg", "wav", "mp3"]),
                    "clickSfx" => ("clickSfx", &["ogg", "wav", "mp3"]),
                    "newTabSfx" => ("newTabSfx", &["ogg", "wav", "mp3"]),
                    "closeTabSfx" => ("closeTabSfx", &["ogg", "wav", "mp3"]),
                    "fontUrl" => ("fontUrl", &["ttf", "otf", "woff2", "woff"]),
                    "cursorUrl" => ("cursorUrl", &["png", "cur", "ico"]),
                    "tileicon" => ("tileicon", &["png", "jpg", "jpeg", "webp", "ico"]),
                    _ => return Ok(()),
                };
                if let Some(path) = rfd::FileDialog::new().add_filter(k, types).pick_file() {
                    if path.metadata()?.len() > 4_000_000 {
                        bail!("Максимальный размер 4 МБ")
                    }
                    let bytes = std::fs::read(&path)?;
                    let mime = if k == "sound" || k.ends_with("Sfx") {
                        "audio/mpeg"
                    } else if k == "fontUrl" || k == "cursorUrl" {
                        "application/octet-stream"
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
                    let (payload_bytes, ext): (Vec<u8>, String) = if k == "avatar" {
                        let img = image::load_from_memory(&bytes)?.thumbnail(256, 256);
                        let mut buf = Vec::new();
                        img.write_to(
                            &mut std::io::Cursor::new(&mut buf),
                            image::ImageFormat::Png,
                        )?;
                        (buf, "png".to_owned())
                    } else if k == "sound" || k.ends_with("Sfx") {
                        (
                            bytes,
                            path.extension()
                                .and_then(|e| e.to_str())
                                .unwrap_or("mp3")
                                .to_lowercase(),
                        )
                    } else if k == "fontUrl" {
                        (
                            bytes,
                            path.extension()
                                .and_then(|e| e.to_str())
                                .unwrap_or("ttf")
                                .to_lowercase(),
                        )
                    } else if k == "cursorUrl" {
                        // Сразу уменьшаем до системных 32x32 PNG.
                        (cursor_png(&bytes)?, "png".to_owned())
                    } else {
                        let ext = match mime {
                            "image/jpeg" => "jpg",
                            "image/webp" => "webp",
                            "image/x-icon" => "ico",
                            _ => "png",
                        }
                        .to_owned();
                        (bytes, ext)
                    };
                    // Файл — на диск в медиа-папку профиля; в состояние,
                    // Rust и фронт уходит только короткая ссылка
                    // splashwave-media:// (сервится кастомным протоколом
                    // из ui.rs напрямую с диска, без base64 в ОЗУ).
                    let dir = ui::media_dir(&self.profile);
                    std::fs::create_dir_all(&dir)?;
                    let file = format!("{k}.{ext}");
                    std::fs::write(dir.join(&file), &payload_bytes)?;
                    // Workaround-форма wry для Windows («http://<scheme>.localhost/...»)
                    // + ?v= по времени загрузки: WebView2 не показывает старую
                    // картинку из кэша после смены аватарки/стикера.
                    let v = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or(0);
                    self.receive(
                        k,
                        json!(format!("http://splashwave-media.localhost/{file}?v={v}")),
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
            "translate" | "translate_current_tab" => {
                // Кнопка UI: evaluate_script именно в активную вкладку
                // (pages[self.current]); язык строго нормализуем к ISO-коду.
                let lang = if text.is_empty() {
                    normalize_lang(&self.translate_lang.clone())
                } else {
                    normalize_lang(text)
                };
                let page = self
                    .pages
                    .get(&self.current)
                    .ok_or_else(|| anyhow::anyhow!("Нет открытой страницы"))?;
                page.view.evaluate_script(&collect_script(&lang))?;
            }
            "pick_download_dir" => {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.download_dir = dir.clone();
                    self.receive("download_dir", json!(dir.display().to_string()));
                }
            }
            "download" => {
                if let Some((name, tx)) =
                    download::start(text, id, self.proxy.clone(), &self.download_dir)?
                {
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
            "trim_memory" => {
                // Кнопка «Очистить память» (меню ☰): сразу выгружаем все
                // фоновые вкладки (остаётся только текущая; остальные
                // перезагрузятся при возврате на них) и сбрасываем
                // рабочие наборы процессов движка в Windows.
                let current = self.current.clone();
                self.pages.retain(|k, v| {
                    let still = k == &current;
                    if !still {
                        close_page(v);
                    }
                    still
                });
                Self::trim_working_set();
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
                        .with_background_color((25, 25, 30, 255))
                        .with_user_agent(ui::USER_AGENT)
                        .with_visible(false)
                        .build_as_child(&self.window)?;
                    temp.clear_all_browsing_data()?;
                }
            }
            "reload" | "find" | "dev" | "print" => {
                if cmd == "reload" {
                    self.reload_current()?;
                } else {
                    let view = self
                        .pages
                        .get(&self.current)
                        .map(|p| &p.view)
                        .unwrap_or(&self.ui);
                    match cmd {
                        "print" => view.print()?,
                        "dev" => view.open_devtools(),
                        _ => view.evaluate_script(&format!(
                            "window.find?.({},false,false,true)",
                            json!(text)
                        ))?,
                    }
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

    const G: &str = "https://www.google.com/search?q=";

    #[test]
    fn normalization() {
        assert_eq!(normalize_url("youtube.com", G), "https://youtube.com");
        assert_eq!(normalize_url("  vk.com/feed ", G), "https://vk.com/feed");
        assert_eq!(
            normalize_url("https://example.com/a", G),
            "https://example.com/a"
        );
        // Схема приводится к нижнему регистру, остальное не трогаем.
        assert_eq!(
            normalize_url("HTTPS://Example.COM/Path", G),
            "https://Example.COM/Path"
        );
        // Голый протокол без хоста — не грузим (иначе чёрный экран WebView2).
        assert_eq!(normalize_url("https://", G), "");
        assert_eq!(normalize_url("http://", G), "");
        assert_eq!(normalize_url("https://?q=1", G), "");
        assert_eq!(
            normalize_url("localhost:8080/dev", G),
            "http://localhost:8080/dev"
        );
        assert_eq!(
            normalize_url("[::1]:3000/dev", G),
            "http://[::1]:3000/dev"
        );
        assert_eq!(
            normalize_url("192.168.1.5:8080", G),
            "http://192.168.1.5:8080"
        );
        // Пробел внутри строки — всегда поиск, даже если похоже на адрес.
        assert!(normalize_url("https://example.com/a b", G).starts_with(G));
        assert_eq!(
            normalize_url("hello world", G),
            "https://www.google.com/search?q=hello%20world"
        );
        // Выбранный движок поиска используется для запросов.
        assert_eq!(
            normalize_url("hello world", "https://duckduckgo.com/?q="),
            "https://duckduckgo.com/?q=hello%20world"
        );
        assert_eq!(
            normalize_url("один", ""),
            "https://www.google.com/search?q=%D0%BE%D0%B4%D0%B8%D0%BD"
        );
        assert_eq!(normalize_url("", G), "");
        assert_eq!(normalize_url("   ", G), "");
    }
}
