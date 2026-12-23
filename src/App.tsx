import Vault from "./Vault";
import {
  useEffect,
  useState,
  useRef,
  type CSSProperties,
  type ReactNode,
} from "react";
import * as I from "lucide-react";
import {
  SiYoutube,
  SiTelegram,
  SiVk,
  SiSpotify,
  SiDiscord,
  SiGithub,
} from "react-icons/si";
import { FcGoogle } from "react-icons/fc";
import QRCode from "qrcode";

const w = window as any,
  native = !!w.splashwavePost,
  priv = !!w.privateMode || (!native && location.hash === "#private");
const send = (cmd: string, data: any = null) => w.splashwavePost?.(cmd, data);
const engines: Record<string, string> = {
  Google: "https://www.google.com/search?q=",
  Яндекс: "https://yandex.ru/search/?text=",
  DuckDuckGo: "https://duckduckgo.com/?q=",
  Bing: "https://www.bing.com/search?q=",
};
// Номер панели <-> имя раздела для единого ViewMode в Rust:
// -1 = WebTab, 20 = SideMenu, иначе InternalPage(имя). Режимы
// взаимоисключающие: меню и раздел одновременно существовать не могут.
const PAGE_NAMES: Record<number, string> = {
  3: "bookmarks",
  4: "history",
  5: "downloads",
  6: "passwords",
  7: "clear_data",
  8: "extensions",
  9: "zoom",
  10: "share",
  11: "find",
  12: "tasks",
  13: "customization",
  14: "settings",
  15: "about",
  17: "add_site",
  18: "profile",
  19: "search",
  21: "branding",
  22: "behavior",
  23: "privacy",
};
const PAGE_PANELS: Record<string, number> = Object.fromEntries(
  Object.entries(PAGE_NAMES).map(([n, s]) => [s, +n]),
);
const rgbPresets: [string, string[]][] = [
  ["Радуга", ["#ff5555", "#ffeeaa", "#55ffff"]],
  ["Океан", ["#22d3ee", "#3b82f6", "#818cf8"]],
  ["Закат", ["#f97316", "#ec4899", "#a855f7"]],
  ["Неон", ["#00ff88", "#00e5ff", "#ff00aa"]],
];
const sites = [
  ["YouTube", "youtube.com"],
  ["Telegram", "web.telegram.org"],
  ["VK", "vk.com"],
  ["GitHub", "github.com"],
  ["Discord", "discord.com/app"],
  ["Spotify", "open.spotify.com"],
];
const brands: Record<string, ReactNode> = {
  "youtube.com": <SiYoutube color="#ff0033" size={36} />,
  "web.telegram.org": <SiTelegram color="#28a8ea" />,
  "vk.com": <SiVk color="#0785ff" />,
  "github.com": <SiGithub />,
  "discord.com/app": <SiDiscord color="#8691ff" />,
  "open.spotify.com": <SiSpotify color="#1ed760" />,
};
const names = [
  "Новая вкладка",
  "Новое окно",
  "Новая вкладка инкогнито",
  "Закладки и списки",
  "История",
  "Скачивания",
  "Пароли и автозаполнение",
  "Удалить данные браузера",
  "Расширения",
  "Масштаб",
  "Печать, сохранить и поделиться",
  "Найти и изменить",
  "Другие инструменты",
  "Персонализация",
  "Настройки",
  "Справка",
  "Выход",
  "Добавить сайт",
  "Профиль",
  "Поисковая система",
  "Меню",
  "Брендинг и внешний вид",
  "Вкладки и поведение",
  "Конфиденциальность и сайты",
];
const icons = [
  I.Plus,
  I.AppWindow,
  I.Glasses,
  I.Bookmark,
  I.History,
  I.Download,
  I.KeyRound,
  I.Trash2,
  I.Puzzle,
  I.ZoomIn,
  I.Printer,
  I.Search,
  I.Wrench,
  I.Palette,
  I.Settings,
  I.CircleHelp,
  I.LogOut,
];
const fresh = (inc = false) => ({
  id: Math.random().toString(36).slice(2),
  url: "",
  title: "",
  fav: "",
  back: [] as string[],
  next: [] as string[],
  inc,
});
type Tab = ReturnType<typeof fresh>;
type Hist = { id: number; url: string; ts: number };
type DL = { name: string; size: number | null; status: string };
const baseName = (path: string) => path.split(/[\\/]/).pop() || path;
function fmtSize(n: number): string {
  if (n < 1024) return n + " Б";
  if (n < 1048576) return (n / 1024).toFixed(n < 10240 ? 1 : 0) + " КБ";
  return (n / 1048576).toFixed(1) + " МБ";
}
function fileKind(name: string) {
  const ext = name.toLowerCase().split(".").pop() || "";
  const has = (a: string[]) => a.includes(ext);
  if (has(["zip", "rar", "7z", "tar", "gz", "bz2", "xz"]))
    return { Icon: I.FileArchive, label: "Архив", color: "#e8a33d" };
  if (has(["exe", "msi", "dmg", "pkg", "deb", "rpm", "apk", "bat", "com"]))
    return { Icon: I.AppWindow, label: "Приложение", color: "#7dd3fc" };
  if (has(["png", "jpg", "jpeg", "webp", "gif", "bmp", "svg", "ico", "avif"]))
    return { Icon: I.FileImage, label: "Изображение", color: "#86efac" };
  if (has(["mp4", "mkv", "webm", "mov", "avi", "wmv"]))
    return { Icon: I.FileVideo, label: "Видео", color: "#f0abfc" };
  if (has(["mp3", "wav", "ogg", "flac", "m4a", "aac"]))
    return { Icon: I.FileAudio, label: "Аудио", color: "#fdba74" };
  if (ext === "pdf") return { Icon: I.FileText, label: "PDF", color: "#fca5a5" };
  if (has(["doc", "docx", "odt", "rtf", "txt", "md"]))
    return { Icon: I.FileText, label: "Документ", color: "#93c5fd" };
  if (has(["xls", "xlsx", "csv", "ods"]))
    return { Icon: I.FileSpreadsheet, label: "Таблица", color: "#6ee7b7" };
  if (has(["js", "ts", "rs", "py", "html", "css", "json", "xml", "sh"]))
    return { Icon: I.CodeXml, label: "Код", color: "#a5b4fc" };
  return { Icon: I.File, label: "Файл", color: "#c4b5fd" };
}
function normalizeHistory(raw: any): Hist[] {
  if (!Array.isArray(raw)) return [];
  const out: Hist[] = [];
  raw.forEach((e: any, i: number) => {
    if (Array.isArray(e) && typeof e[0] === "string")
      out.push({ id: -(i + 1), url: e[0], ts: Number(e[1]) || 0 });
    else if (e && typeof e.url === "string")
      out.push({ id: Number(e.id) || -(i + 1), url: e.url, ts: Number(e.ts) || 0 });
  });
  return out.slice(0, 1500);
}
const initial = {
  completed: {} as Record<string, DL>,
  brand: "SplashWaveMC",
  engine: "Google",
  sites,
  history: [] as Hist[],
  favorites: [] as string[],
  reading: [] as string[],
  logo: "",
  sound: "",
  png: "",
  x: 10,
  y: 20,
  video: "",
  bgimg: "",
  rgb: false,
  speed: 5,
  rgbColors: ["#ff5555", "#ffeeaa", "#55ffff"],
  light: false,
  bar: false,
  record: true,
  saveTabs: true,
  translate: false,
  translateLang: "ru",
  downloadDir: "",
  sitePerms: {
    camera: "ask",
    mic: "ask",
    geo: "ask",
    notifications: "ask",
    popups: "ask",
    js: "allow",
  },
  sitePermsSites: {} as Record<string, Record<string, string>>,
  cookies: "allow",
  timer: 2,
  script: "",
  css: "",
  vault: "",
  // Кастомизация: звуки, фон-эффекты, интерфейс, виджеты, курсор.
  // Всё хранится в профиле (SQLite), файлы — в медиа-папке профиля.
  typingSfxOn: false,
  typingSfx: "",
  typingVol: 70,
  clickSfx: "",
  newTabSfx: "",
  closeTabSfx: "",
  bgBlur: 0,
  bgDim: 0,
  fxOn: false,
  fxPreset: "snow",
  fxDensity: 50,
  accent: "#b9a0ff",
  radius: 11,
  glassA: 100,
  fontPreset: "system",
  fontUrl: "",
  clockOn: true,
  clock24: true,
  clockSec: false,
  clockDate: true,
  clockX: -1,
  clockY: -1,
  searchX: -1,
  searchY: -1,
  sitesX: -1,
  sitesY: -1,
  ramOn: false,
  cursorUrl: "",
  trailOn: false,
  userName: "",
  avatar: "",
  tabs: [fresh()],
  active: 0,
};
function logo(src: string) {
  return src ? (
    <img className="logo" src={src} alt="" />
  ) : (
    <img className="logo default" src="/logo.png" alt="" />
  );
}
function btn(title: string, icon: ReactNode, fn: () => void, cls = "") {
  return (
    <button className={cls} title={title} aria-label={title} onClick={fn}>
      {icon}
    </button>
  );
}
const host = (s: string) => s.split("/")[2] || names[0];
/**
 * Строгая нормализация введённого адреса:
 * - домен без протокола (youtube.com, vk.com) -> https://...,
 *   localhost и IP-литералы -> http://...;
 * - строка с пробелами или без точки -> поисковый запрос
 *   в выбранную систему (encodeURIComponent = percent-encoding).
 */
function normalizeUrl(raw: string, engineUrl: string): string {
  let s = raw.trim();
  if (!s) return "";
  if (s.startsWith("//")) s = s.slice(2);
  if (/^[a-z][a-z0-9+.-]*:\/\//i.test(s))
    return /^https?:\/\//i.test(s) ? s : engineUrl + encodeURIComponent(s);
  if (/\s/.test(s)) return engineUrl + encodeURIComponent(s);
  const host = (s.split(/[/?#]/)[0] || "").split(":")[0];
  const lower = host.toLowerCase();
  const isLocal =
    lower === "localhost" ||
    lower === "127.0.0.1" ||
    lower === "[::1]" ||
    /^192\.168\./.test(lower) ||
    /^10\./.test(lower) ||
    /^172\.(1[6-9]|2\d|3[01])\./.test(lower);
  const isIP = /^\d{1,3}(\.\d{1,3}){3}$/.test(host);
  if (!isLocal && !isIP && !lower.includes("."))
    return engineUrl + encodeURIComponent(s);
  if (!isIP && lower !== "[::1]" && !/^[a-z0-9.\-]+$/i.test(host))
    return engineUrl + encodeURIComponent(s);
  if (host.includes("..")) return engineUrl + encodeURIComponent(s);
  return (isLocal || isIP ? "http://" : "https://") + s;
}
function youtube(s: string) {
  const id = s.match(
    /(?:youtu\.be\/|youtube\.com\/(?:.*v=|embed\/|shorts\/))([\w-]{11})/,
  )?.[1];
  return id
    ? `https://www.youtube-nocookie.com/embed/${id}?autoplay=1&mute=1&loop=1&playlist=${id}&controls=0`
    : "";
}
const pending = new Map<number, (s: string | null) => void>();
async function vault(key: string, data: string, lock: boolean) {
  if (native)
    return new Promise<string>((resolve, reject) => {
      const id = Math.random();
      pending.set(id, (s) => (s === null ? reject() : resolve(s)));
      send("vault", [key, data, lock, id]);
    });
  const bytes = new TextEncoder(),
    raw = lock
      ? crypto.getRandomValues(new Uint8Array(28))
      : Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
  const base = await crypto.subtle.importKey(
    "raw",
    bytes.encode(key),
    "PBKDF2",
    false,
    ["deriveKey"],
  );
  const k = await crypto.subtle.deriveKey(
    {
      name: "PBKDF2",
      salt: raw.slice(0, 16),
      iterations: 600000,
      hash: "SHA-256",
    },
    base,
    { name: "AES-GCM", length: 256 },
    false,
    ["encrypt", "decrypt"],
  );
  const opts = { name: "AES-GCM", iv: raw.slice(16, 28) };
  return lock
    ? btoa(
        String.fromCharCode(
          ...raw,
          ...new Uint8Array(
            await crypto.subtle.encrypt(opts, k, bytes.encode(data)),
          ),
        ),
      )
    : new TextDecoder().decode(
        await crypto.subtle.decrypt(opts, k, raw.slice(28)),
      );
}
// Формат шрифта для @font-face по расширению URL (data URL — без format).
const fontFmt = (u: string) =>
  u.includes(".woff2")
    ? " format('woff2')"
    : u.includes(".woff")
      ? " format('woff')"
      : u.includes(".otf")
        ? " format('opentype')"
        : u.includes(".ttf")
          ? " format('truetype')"
          : "";
// Атмосферные частицы стартовой страницы (лёгкий canvas 2D): цикл rAF
// живёт только пока компонент смонтирован; уход на любой сайт
// размонтирует стартовую — анимация и таймеры полностью остановлены.
// Реальная иконка сайта на плитке Speed Dial: favicon с Google
// S2 по hostname из URL плитки. Своя картинка плитки обрабатывается
// раньше (приоритет у неё). Если иконки нет / нет сети — onerror
// плавно заменяет картинку на прежнюю первую букву (или бренд).
function TileFav({ name, link }: { name: string; link: string }) {
  const [stage, setStage] = useState(0);
  const host = (
    (() => {
      try {
        return new URL(
          /^https?:\/\//i.test(link) ? link : "https://" + link,
        ).hostname;
      } catch {
        return "";
      }
    })()
  );
  // Цепочка источников иконки (от большого к малому): Google S2
  // sz=256 -> прямой apple-touch-icon (обычно 180px) -> DuckDuckGo ip3
  // -> напрямую favicon.ico. Ошибка загрузки (onerror) ИЛИ загрузилась
  // слишком мелкая картинка (naturalWidth < 128, onLoad ниже)
  // продвигает к следующему источнику; если не сработал ни один —
  // прежняя первая буква / бренд.
  const srcs = host
    ? [
        `https://www.google.com/s2/favicons?domain=${host}&sz=256`,
        `https://${host}/apple-touch-icon.png`,
        `https://${host}/apple-touch-icon-precomposed.png`,
        `https://icons.duckduckgo.com/ip3/${host}.ico`,
        `https://${host}/favicon.ico`,
      ]
    : [];
  if (!host || stage >= srcs.length)
    return (
      <b
        className={
          ["youtube.com", "web.telegram.org", "vk.com"].includes(link)
            ? "whiteback"
            : ""
        }
      >
        {brands[link] || name[0] || "?"}
      </b>
    );
  return (
    <b className="tile-fav">
      <img
        key={stage}
        src={srcs[stage]}
        alt=""
        draggable={false}
        onError={() => setStage(stage + 1)}
        onLoad={(e) => {
          if (e.currentTarget.naturalWidth < 128 && stage + 1 < srcs.length)
            setStage(stage + 1);
        }}
      />
    </b>
  );
}
// Favicon открытой вкладки: сначала URL иконки, который передала
// сама страница (page_meta из init-скрипта Rust), затем сервисы по
// hostname (DuckDuckGo -> Google), в конце — стандартный глобус.
function TabFav({ fav, url }: { fav?: string; url: string }) {
  const [stage, setStage] = useState(0);
  useEffect(() => setStage(0), [fav, url]);
  const h = url.split("/")[2] || "";
  const srcs = [
    ...(fav ? [fav] : []),
    ...(h
      ? [
          `https://icons.duckduckgo.com/ip3/${h}.ico`,
          `https://www.google.com/s2/favicons?domain=${h}&sz=64`,
        ]
      : []),
  ];
  if (!srcs.length || stage >= srcs.length) return <I.Globe />;
  return (
    <img
      key={stage}
      className="tab-favicon"
      src={srcs[stage]}
      alt=""
      draggable={false}
      onError={() => setStage(stage + 1)}
    />
  );
}
function FxCanvas({ preset, density }: { preset: string; density: number }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const cv = ref.current;
    if (!cv || preset === "off") return;
    const ctx = cv.getContext("2d");
    if (!ctx) return;
    let raf = 0,
      W = 0,
      H = 0,
      t = 0;
    const resize = () => {
      const r = cv.parentElement?.getBoundingClientRect();
      W = cv.width = Math.max(1, Math.round(r?.width || 0));
      H = cv.height = Math.max(1, Math.round(r?.height || 0));
      ctx.imageSmoothingEnabled = false;
    };
    resize();
    const base: Record<string, number> = {
        snow: 150,
        rain: 170,
        sparks: 90,
        dust: 130,
        matrix: 60,
      },
      N = Math.round((base[preset] || 0) * (0.2 + (density / 100) * 1.8)),
      spd = 0.4 + (density / 100) * 1.7,
      rnd = (lo: number, hi: number) => lo + Math.random() * (hi - lo),
      ps = Array.from({ length: N }, () => ({
        x: Math.random() * W,
        y: Math.random() * H,
        s: rnd(0.8, 2.8),
        v: rnd(0.5, 1.6),
        d: rnd(0, Math.PI * 2),
      })),
      glyphs = "01<>[]{}#$%&*+=;:AXZ";
    const draw = () => {
      raf = requestAnimationFrame(draw);
      ctx.imageSmoothingEnabled = false;
      if (W && H) ctx.clearRect(0, 0, W, H);
      if (document.hidden || !W || !H) return;
      t++;
      if (preset === "snow") {
        ctx.fillStyle = "rgba(255,255,255,0.85)";
        for (const p of ps) {
          p.y += p.v * spd;
          p.x += Math.sin(t / 45 + p.d) * 0.5;
          if (p.y > H + 4) {
            p.y = -4;
            p.x = Math.random() * W;
          }
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.s, 0, 6.3);
          ctx.fill();
        }
      } else if (preset === "rain") {
        ctx.strokeStyle = "rgba(160,200,255,0.5)";
        ctx.lineWidth = 1;
        ctx.beginPath();
        for (const p of ps) {
          p.y += p.v * 9 * spd;
          p.x += p.v * 1.2 * spd;
          if (p.y > H + 20) {
            p.y = -20;
            p.x = Math.random() * W;
          }
          ctx.moveTo(p.x, p.y);
          ctx.lineTo(p.x - p.s * 1.5, p.y - p.s * 6);
        }
        ctx.stroke();
      } else if (preset === "sparks") {
        ctx.globalCompositeOperation = "lighter";
        for (const p of ps) {
          p.y -= p.v * spd;
          p.x += Math.sin(t / 30 + p.d) * 0.6;
          if (p.y < -4) {
            p.y = H + 4;
            p.x = Math.random() * W;
          }
          const al = 0.35 + 0.65 * Math.abs(Math.sin(t / 9 + p.d));
          ctx.fillStyle = `rgba(255,${180 + Math.round(al * 60)},90,${al.toFixed(2)})`;
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.s * 0.8, 0, 6.3);
          ctx.fill();
        }
        ctx.globalCompositeOperation = "source-over";
      } else if (preset === "dust") {
        for (const p of ps) {
          p.y -= p.v * 0.25 * spd;
          p.x += Math.cos(t / 60 + p.d) * 0.3;
          if (p.y < -4) {
            p.y = H + 4;
            p.x = Math.random() * W;
          }
          const al = 0.15 + 0.6 * Math.abs(Math.sin(t / 35 + p.d));
          ctx.fillStyle = `rgba(255,240,200,${al.toFixed(2)})`;
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.s * 0.7, 0, 6.3);
          ctx.fill();
        }
      } else if (preset === "matrix") {
        ctx.font = "14px monospace";
        for (const p of ps) {
          p.y += p.v * 3.4 * spd;
          if (p.y > H + 16) {
            p.y = -16;
            p.x = Math.floor(Math.random() * Math.max(1, W / 14)) * 14;
          }
          for (let k = 0; k < 5; k++) {
            const yy = p.y - k * 14;
            if (yy < -16 || yy > H) continue;
            ctx.fillStyle =
              k === 0
                ? "rgba(140,255,170,0.95)"
                : `rgba(40,200,90,${(0.5 - k * 0.1).toFixed(2)})`;
            ctx.fillText(
              glyphs[Math.floor(Math.random() * glyphs.length)],
              p.x,
              yy,
            );
          }
        }
      }
    };
    draw();
    window.addEventListener("resize", resize);
    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener("resize", resize);
    };
  }, [preset, density]);
  return <canvas ref={ref} className="fx-canvas" aria-hidden />;
}
// Неоновый шлейф курсора на стартовой странице: короткие затухающие
// точки за мышью (акцентный цвет или RGB-градиент, если RGB включён).
// Цикл останавливается при размонтировании (уход на сайт).
function TrailCanvas({ accent, rgb }: { accent: string; rgb: boolean }) {
  const ref = useRef<HTMLCanvasElement>(null),
    rgbRef = useRef(rgb),
    accRef = useRef(accent);
  rgbRef.current = rgb;
  accRef.current = accent;
  useEffect(() => {
    const cv = ref.current;
    if (!cv) return;
    const ctx = cv.getContext("2d");
    if (!ctx) return;
    let raf = 0,
      W = 0,
      H = 0,
      t = 0;
    type Dot = { x: number; y: number; life: number };
    const dots: Dot[] = [];
    const resize = () => {
      const r = cv.parentElement?.getBoundingClientRect();
      W = cv.width = Math.max(1, Math.round(r?.width || 0));
      H = cv.height = Math.max(1, Math.round(r?.height || 0));
      ctx.imageSmoothingEnabled = false;
    };
    resize();
    const move = (e: PointerEvent) => {
      const r = cv.getBoundingClientRect();
      dots.push({ x: e.clientX - r.left, y: e.clientY - r.top, life: 1 });
      if (dots.length > 90) dots.shift();
    };
    const draw = () => {
      raf = requestAnimationFrame(draw);
      ctx.imageSmoothingEnabled = false;
      if (W && H) ctx.clearRect(0, 0, W, H);
      if (document.hidden) return;
      t++;
      for (let i = dots.length - 1; i >= 0; i--) {
        const d = dots[i];
        d.life -= 0.03;
        if (d.life <= 0) {
          dots.splice(i, 1);
          continue;
        }
        if (rgbRef.current) {
          ctx.fillStyle = `hsla(${(t / 6 + i * 4) % 360},100%,70%,${d.life.toFixed(2)})`;
          ctx.globalAlpha = 1;
        } else {
          ctx.fillStyle = accRef.current;
          ctx.globalAlpha = d.life;
        }
        ctx.beginPath();
        ctx.arc(d.x, d.y, 2 + d.life * 5, 0, 6.3);
        ctx.fill();
      }
      ctx.globalAlpha = 1;
    };
    draw();
    window.addEventListener("pointermove", move, { passive: true });
    window.addEventListener("resize", resize);
    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener("pointermove", move);
      window.removeEventListener("resize", resize);
    };
  }, []);
  return <canvas ref={ref} className="fx-canvas trail" aria-hidden />;
}
export default function App() {
  const [p, set] = useState<typeof initial>(() => {
    const merged: any = {
      ...initial,
      ...(!priv &&
        (native ? w.initial : JSON.parse(localStorage.splashwave || "{}"))),
    };
    delete merged.ai; // поле «Адрес ИИ-помощника» удалено
    merged.history = normalizeHistory(merged.history);
    const comp: Record<string, DL> = {};
    if (merged.completed && typeof merged.completed === "object")
      for (const [path, v] of Object.entries<any>(merged.completed)) {
        if (v && typeof v === "object")
          comp[path] = {
            name:
              typeof v.name === "string" && v.name ? v.name : baseName(path),
            size: typeof v.size === "number" ? v.size : null,
            status: typeof v.status === "string" ? v.status : "Готово",
          };
        else comp[path] = { name: baseName(path), size: null, status: "Готово" };
      }
    merged.completed = comp;
    if (!Array.isArray(merged.rgbColors) || merged.rgbColors.length < 3)
      merged.rgbColors = [...initial.rgbColors];
    merged.tabs = (
      Array.isArray(merged.tabs) && merged.tabs.length ? merged.tabs : [fresh()]
    ).map((t: any) => ({ ...fresh(), ...t, inc: !!t?.inc }));
    if (!(merged.active >= 0 && merged.active < merged.tabs.length))
      merged.active = 0;
    return merged as typeof initial;
  }),
    update = (patch: Partial<typeof initial>) =>
      set((old) => ({ ...old, ...patch }));
  const [panel, show] = useState(-1),
    [now, time] = useState(new Date()),
    [addr, address] = useState(""),
    [query, search] = useState(""),
    [text, input] = useState(""),
    [val, value] = useState(""),
    [toast, notify] = useState(""),
    [qr, code] = useState(""),
    [zoom, scale] = useState(100),
    [closed, store] = useState<Tab[]>([]),
    [mini, minimize] = useState(false),
    [downloads, files] = useState<Record<string, DL>>(p.completed),
    [period, range] = useState(0),
    [clear, select] = useState([true, false, false]),
    [awake, status] = useState<string[]>([]),
    [confirmHist, setConfirmHist] = useState(false),
    [profName, setProfName] = useState(""),
    [avatarDraft, setAvatarDraft] = useState(""),
    [stripeOn, setStripeOn] = useState(false),
    [stripePct, setStripePct] = useState(0),
    // HTML5-fullscreen видео (разворот в плеере): Rust прячет шапку
    // браузера (вкладки + адресная строка), видео — на весь экран.
    [vfs, setVfs] = useState(false),
    [mfs, setMfs] = useState(false),
    // Предложение сохранить пароль (карточка под адресной строкой).
    [pwPrompt, setPwPrompt] = useState<{
      origin: string;
      username: string;
      password: string;
    } | null>(null),
    [pwMaster, setPwMaster] = useState(""),
    [pwShow, setPwShow] = useState(false),
    [pwBusy, setPwBusy] = useState(false),
    [pwErr, setPwErr] = useState(""),
    [ramMb, setRamMb] = useState(0),
    [layoutOn, setLayoutOn] = useState(false),
    [lay, setLay] = useState<null | {
      clock: [number, number];
      search: [number, number];
      sites: [number, number];
      sticker: [number, number];
    }>(null),
    [snap, setSnap] = useState({ v: false, h: false }),
    [stPos, setStPos] = useState<null | [number, number]>(null);
  // Мастер-ключ vault после разблокировки в панели «Пароли» (Vault onKey):
  // карточка сохраняет без повторного ввода. declinedPw — отказы в этой
  // сессии (origin|username), чтобы не спамить повторами.
  const vaultKeyRef = useRef(""),
    declinedPw = useRef<Set<string>>(new Set()),
    extOpened = useRef<Set<string>>(new Set()),
    tileIconIdx = useRef(-1),
    homeRef = useRef<HTMLElement>(null),
    clockElRef = useRef<HTMLDivElement>(null),
    searchElRef = useRef<HTMLDivElement>(null),
    sitesElRef = useRef<HTMLDivElement>(null),
    stickerElRef = useRef<HTMLDivElement>(null),
    layGrab = useRef<[number, number]>([0, 0]),
    pRef = useRef(p),
    saveRest = useRef<any>(null);
  pRef.current = p;
  const audio = useRef<HTMLAudioElement | null>(null),
    timer = useRef(0),
    bar = useRef<HTMLInputElement>(null),
    stripeTimer = useRef(0),
    removedDownloads = useRef<Set<string>>(new Set()),
    dragFrom = useRef<number | null>(null),
    [dragging, setDragging] = useState<number | null>(null),
    [dragOver, setDragOver] = useState<{ index: number; before: boolean } | null>(
      null,
    ),
    current = p.tabs[p.active],
    url = current.url,
    open = (i: number) => {
      // Меню ☰ гасим первой же строкой: любой раздел взаимоисключаем
      // с панелью 20 — она не может остаться поверх открытого окна.
      if (i !== 20) show(i);
      if (i === 18) {
        setProfName(p.userName || "");
        setAvatarDraft(p.avatar || "");
      }
      if (i === 4) setConfirmHist(false);
      // Единый ViewMode в Rust (взаимоисключающе): -1 -> web, 20 -> side,
      // любой раздел -> internal:<имя>. Открытие раздела полностью
      // уничтожает SideMenu в Rust; подпанели настроек остаются
      // InternalPage — меню не открывается и раздел не закрывается.
      if (i === -1) send("set_view_mode", "web");
      else if (i === 20) send("set_view_mode", "side");
      else send("set_view_mode", ["internal", PAGE_NAMES[i] || "settings"]);
      input("");
      value("");
      show(i);
    };
  // Карточка «Сохранить пароль?»: сохранение идёт существующим механизмом
  // vault — db::crypt шифрует весь список записей одним блобом (p.vault),
  // существующая запись с тем же origin+username обновляется.
  const declinePwPrompt = () => {
    if (pwPrompt)
      declinedPw.current.add(pwPrompt.origin + "|" + pwPrompt.username);
    setPwPrompt(null);
    setPwErr("");
  };
  async function savePwPrompt() {
    if (!pwPrompt || pwBusy) return;
    setPwBusy(true);
    setPwErr("");
    try {
      let key = vaultKeyRef.current;
      if (!key) {
        key = pwMaster;
        if (key.length < 10) {
          setPwErr("Мастер-пароль: не менее 10 символов.");
          return;
        }
      }
      const cipherNow = pRef.current.vault,
        records: any[] = cipherNow
          ? JSON.parse(await vault(key, cipherNow, false))
          : [],
        { origin, username, password } = pwPrompt,
        i = records.findIndex(
          (r: any) => r.origin === origin && r.username === username,
        );
      if (i >= 0) records[i] = { ...records[i], password };
      else
        records.push({
          origin,
          username,
          password,
          name: "",
          email: "",
          street: "",
          city: "",
          postal: "",
          card: "",
          expires: "",
        });
      const s = await vault(key, JSON.stringify(records), true);
      vaultKeyRef.current = key;
      update({ vault: s });
      setPwPrompt(null);
      info("Пароль сохранён");
    } catch {
      setPwErr("Неверный мастер-пароль или ошибка шифрования.");
    } finally {
      setPwBusy(false);
    }
  }
  // «← Назад»: стек маршрутов живёт в Rust (nav_stack) — он снимает верхний
  // экран и нотой view_mode ставит нужную панель (WebTab/SideMenu/раздел).
  // Без натива (превью в браузере) — приближённая имитация того же стека.
  function goBack() {
    if (native) send("back");
    else if (panel === 14) open(20);
    else if ([13, 18, 21, 22, 23].includes(panel)) open(14);
    else open(-1);
  }
  // Индикатор загрузки — строго как в Chrome: сайт виден с первой
  // миллисекунды (никаких оверлеев/спиннеров поверх страницы), работает
  // только тонкая (2px) полоса под адресной строкой: на Started — к 75%
  // за 300 мс, на Finished — добегает до 100% и гаснет за 150 мс.
  function startStripe() {
    clearTimeout(stripeTimer.current);
    setStripePct(0);
    setStripeOn(true);
    requestAnimationFrame(() => setStripePct(75));
    // Страховка только от потерянного Finished (обычно гасят Finished
    // или нота nav_error от 15-секундного таймаута Rust).
    stripeTimer.current = window.setTimeout(() => setStripeOn(false), 15000);
  }
  function finishStripe() {
    clearTimeout(stripeTimer.current);
    setStripePct(100);
    stripeTimer.current = window.setTimeout(() => setStripeOn(false), 160);
  }
  // Смена вкладки — полоса гаснет мгновенно (принадлежала прошлой вкладке).
  useEffect(() => {
    clearTimeout(stripeTimer.current);
    setStripeOn(false);
  }, [p.active]);
  // Уход со стартовой страницы на сайт: фоновое видео/iframe полностью
  // вычищаем из DOM (src="" + remove()), а не ставим на паузу — иначе
  // плеер продолжает держать сотни мегабайт буферов в ОЗУ.
  useEffect(() => {
    if (!url) return;
    document.querySelectorAll("video.bg, iframe.bg").forEach((el) => {
      el.removeAttribute("src");
      el.remove();
    });
  }, [url]);
  const info = (s: string) => {
    notify(s);
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => notify(""), 3200);
  };
  const desk = (action: string, data?: any) =>
    native
      ? send(action, data)
      : info("Доступно в настольном приложении SplashWaveMC");
  const toggle = (k: "favorites" | "reading", s: string) =>
    update({
      [k]: p[k].includes(s) ? p[k].filter((x) => x !== s) : [s, ...p[k]],
    });
  function tab(t = fresh()) {
    if (native && p.newTabSfx) send("sfx", "newtab");
    update({ tabs: [...p.tabs, t], active: p.tabs.length });
    open(-1);
  }
  // Перестановка вкладки drag-and-drop: to — индекс в конечном списке.
  // Активная вкладка сохраняется по ID и не переключается случайно;
  // порядок тут же уходит в Rust (reorder_tabs) и в сессию (save-эффект).
  function dropTab(from: number, to: number) {
    if (
      from === to ||
      from < 0 ||
      to < 0 ||
      to > p.tabs.length - 1 ||
      from > p.tabs.length - 1
    )
      return;
    const tabs = [...p.tabs];
    const [moved] = tabs.splice(from, 1);
    tabs.splice(to, 0, moved);
    const activeId = p.tabs[p.active]?.id;
    update({
      tabs,
      active: Math.max(0, tabs.findIndex((t) => t.id === activeId)),
    });
    if (native)
      send("reorder_tabs", {
        from_index: from,
        to_index: to,
        ids: tabs.map((t) => t.id),
      });
  }
  function dragTarget(e: React.DragEvent<HTMLElement>, i: number) {
    const r = e.currentTarget.getBoundingClientRect();
    return { index: i, before: e.clientX < r.left + r.width / 2 };
  }
  function finishDrop(e: React.DragEvent<HTMLElement>, i: number) {
    const from = dragFrom.current;
    if (from === null) return;
    e.preventDefault();
    if (i === from) return;
    const { before } = dragTarget(e, i);
    const to = before ? (i > from ? i - 1 : i) : i > from ? i : i + 1;
    dropTab(from, to);
  }
  function endDrag() {
    dragFrom.current = null;
    setDragging(null);
    setDragOver(null);
  }
  function close(i: number) {
    if (native && p.closeTabSfx) send("sfx", "closetab");
    store([p.tabs[i], ...closed]);
    update({
      tabs: p.tabs.length === 1 ? [fresh()] : p.tabs.filter((_, j) => j !== i),
      active: Math.max(
        0,
        p.active - (i < p.active || p.active === p.tabs.length - 1 ? 1 : 0),
      ),
    });
  }
  function restore() {
    if (closed.length) {
      tab(closed[0]);
      store(closed.slice(1));
    } else info("Нет закрытых вкладок");
  }
  function removeDownload(path: string) {
    removedDownloads.current.add(path);
    if (native) send("cancel_download", path);
    files((old) => {
      const n = { ...old };
      delete n[path];
      return n;
    });
    set((old) => {
      const c = { ...old.completed };
      delete c[path];
      return { ...old, completed: c };
    });
  }
  function go(s: string, dir = 0) {
    if (!s.trim() && !dir) return;
    const engineUrl = engines[p.engine] || engines.Google;
    let dest = dir !== 0 ? s.trim() : normalizeUrl(s, engineUrl);
    if (dest) {
      try {
        dest = new URL(dest).href;
      } catch {
        return info("Проверьте адрес или запрос");
      }
    }
    const recordVisit = (d: string) => {
      // Инкогнито-вкладки и приватные окна в журнал не пишем.
      if (priv || current.inc || !p.record) return;
      if (native) send("history_add", d);
      else
        update({
          history: [
            { id: -Date.now(), url: d, ts: Date.now() },
            ...p.history,
          ].slice(0, 1500),
        });
    };
    open(-1);
    search("");
    if (dest && dir === 0 && dest === url) {
      // Адрес совпадает с уже открытым: перезагружаем, а не «теряем» переход
      // (раньше состояние не менялось и эффект навигации не срабатывал).
      recordVisit(dest);
      startStripe();
      if (native) send("reload");
      else {
        window.open(dest, "_blank", "noopener,noreferrer");
        address("");
      }
      return;
    }
    if (dir === 0) recordVisit(dest);
    if (!native && dest && dir === 0) {
      window.open(dest, "_blank", "noopener,noreferrer");
      address("");
      return;
    }
    const t = {
      ...current,
      url: dest,
      back: dir === -1 ? current.back.slice(1) : [url, ...current.back],
      next:
        dir === -1
          ? [url, ...current.next]
          : dir === 1
            ? current.next.slice(1)
            : [],
    };
    if (dest.startsWith("http")) startStripe();
    update({ tabs: p.tabs.map((x) => (x === current ? t : x)) });
  }
  function full() {
    if (native) send("full");
    else if (document.fullscreenElement) document.exitFullscreen();
    else
      document.documentElement
        .requestFullscreen()
        .catch(() => info("Полный экран запрещён в этом окне"));
  }
  // Выбор пункта меню всегда уводит panel с 20: Rust переводит режим
  // в InternalPage(раздел) — SideMenu уничтожается тем же состоянием.
  function action(i: number) {
    if (!i) tab();
    else if (i === 1) {
      if (native) send("window", w.profile);
      else window.open(location.href.split("#")[0], "_blank", "noopener");
      open(-1);
    } else if (i === 2) {
      // Новая вкладка инкогнито внутри уже открытого окна — без нового
      // процесса/приложения; изолированный контекст на стороне Rust.
      tab(fresh(true));
    } else if (i === 16) {
      if (native) send("exit");
      else minimize(true);
      open(-1);
    } else open(i);
  }
  // Typing SFX: звук на каждую печатную клавишу в адресной и поисковой
  // строках (rodio в Rust; пустой слот или выкл — молчание).
  function typeSfx() {
    if (native && p.typingSfxOn && p.typingSfx) send("sfx", "typing");
  }
  function pick(
    k:
      | "logo"
      | "png"
      | "sound"
      | "bgimg"
      | "avatar"
      | "typingSfx"
      | "clickSfx"
      | "newTabSfx"
      | "closeTabSfx"
      | "fontUrl"
      | "cursorUrl"
      | "tileicon",
  ) {
    if (native) return send("pick", k);
    const el = document.createElement("input");
    el.type = "file";
    el.accept =
      k === "sound" || k.endsWith("Sfx")
        ? ".wav,.mp3,.ogg"
        : k === "fontUrl"
          ? ".ttf,.otf,.woff2,.woff"
          : k === "cursorUrl"
            ? ".png,.cur,.ico"
            : k === "logo"
              ? ".ico,.png"
              : ".png,.jpg,.jpeg,.webp";
    el.onchange = () => {
      const f = el.files?.[0];
      if (!f) return;
      if (f.size > 4000000) return info("Выберите файл до 4 МБ");
      const r = new FileReader();
      r.onload = () =>
        k === "avatar"
          ? setAvatarDraft(String(r.result))
          : update({ [k]: r.result });
      r.readAsDataURL(f);
    };
    el.click();
  }
  useEffect(() => {
    const id = setInterval(() => time(new Date()), 1000);
    return () => clearInterval(id);
  }, []);
  // Звук клика по кнопкам интерфейса (кастомизация): один слушатель на
  // весь UI, пустой слот — ноль оверхеда (проверка ref на каждый клик).
  useEffect(() => {
    const h = (e: MouseEvent) => {
      if (
        native &&
        pRef.current.clickSfx &&
        (e.target as HTMLElement).closest("button")
      )
        send("sfx", "click");
    };
    document.addEventListener("click", h, true);
    return () => document.removeEventListener("click", h, true);
  }, []);
  // RAM-виджет: опрос только пока виджет включён И мы на стартовой
  // странице; cleanup полностью останавливает таймер на сайтах.
  useEffect(() => {
    if (!p.ramOn || url) return;
    send("ram_info");
    const id = setInterval(() => send("ram_info"), 2000);
    return () => clearInterval(id);
  }, [p.ramOn, url]);
  useEffect(() => {
    document.title =
      p.brand + " — " + (current?.title || host(url));
    if (native) {
      const rest: any = { ...p };
      delete rest.history;
      saveRest.current = rest;
      // Debounce 300 мс: частые обновления метаданных страниц
      // (Telegram меняет title счётчиком сообщений) раньше гоняли
      // полный JSON состояния на каждый чих без паузы.
      const id = window.setTimeout(() => send("save", rest), 300);
      return () => window.clearTimeout(id);
    }
    else if (!priv) {
      try {
        localStorage.splashwave = JSON.stringify(p);
      } catch {
        info("Недостаточно места для сохранения");
      }
    }
  }, [p]);
  // Финальный flush отложенного save при размонтировании.
  useEffect(
    () => () => {
      if (native && saveRest.current) send("save", saveRest.current);
    },
    [],
  );
  useEffect(() => {
    address(url);
    search("");
    scale(100);
  }, [current.id, url]);
  useEffect(() => {
    send("view", {
      id: current.id,
      inc: !!current.inc,
      url,
      ids: p.tabs.map((x) => x.id),
      panel,
      top: p.bar ? 126 : 92,
      timer: Math.ceil(p.timer),
      script: p.script,
      css: p.css,
      zoom,
      engine: engines[p.engine] || engines.Google,
    });
  }, [
    current.id,
    url,
    p.tabs.length,
    p.bar,
    p.timer,
    p.script,
    p.css,
    panel,
    zoom,
    p.engine,
  ]);
  useEffect(() => {
    if (panel === 12) send("tasks");
    if (panel === 10) QRCode.toDataURL(url || location.href).then(code);
  }, [panel, url]);
  useEffect(() => {
    if (!native && p.sound) audio.current = new Audio(p.sound);
    else audio.current = null;
  }, [p.sound]);
  useEffect(() => {
    w.eventSplashWaveMC = (k: string, d: any) => {
      if (k === "awake") status(d);
      else if (k === "video_fullscreen") setVfs(d === true);
      else if (k === "manual_fullscreen") setMfs(d === true);
      else if (k === "page_meta") {
        const { id, title, fav } = d || {};
        if (id)
          update({
            tabs: pRef.current.tabs.map((t) =>
              t.id === id
                ? { ...t, title: title || t.title, fav: fav || t.fav }
                : t,
            ),
          });
      }
      else if (k === "prompt_save_password") {
        // Rust прислал перехваченные логин/пароль со страницы. Если vault
        // разблокирован и точно такой же пароль уже сохранён — молчим.
        const { origin, username, password } = d || {};
        if (origin && password) {
          const dk = origin + "|" + (username || "");
          if (!declinedPw.current.has(dk)) {
            void (async () => {
              const key = vaultKeyRef.current;
              if (key && pRef.current.vault) {
                try {
                  const recs = JSON.parse(
                    await vault(key, pRef.current.vault, false),
                  );
                  if (
                    Array.isArray(recs) &&
                    recs.some(
                      (r: any) =>
                        r.origin === origin &&
                        r.username === (username || "") &&
                        r.password === password,
                    )
                  )
                    return;
                } catch {
                  vaultKeyRef.current = "";
                }
              }
              setPwErr("");
              setPwShow(false);
              setPwMaster("");
              setPwPrompt({ origin, username: username || "", password });
            })();
          }
        }
      }
      else if (k === "vault") {
        pending.get(d[0])?.(d[1]);
        pending.delete(d[0]);
      } else if (k === "popup") tab({ ...fresh(), url: d });
      else if (k === "open_external") {
        // Внешняя ссылка из аргументов запуска (браузер по умолчанию):
        // новой вкладкой в обычном UI + ack Rust (external_done), чтобы
        // pending-URL не повторялся. Дедуп — на случай повторной
        // отправки до ack.
        const u = typeof d === "string" ? d : "";
        if (u && (u.startsWith("http://") || u.startsWith("https://"))) {
          if (!extOpened.current.has(u)) {
            extOpened.current.add(u);
            const tabs = pRef.current.tabs;
            update({
              tabs: [...tabs, { ...fresh(), url: u }],
              active: tabs.length,
            });
            open(-1);
          }
          if (native) send("external_done", u);
        }
      }
      else if (k === "search_new_tab") {
        // Контекстное меню страницы: новая вкладка с поиском — сразу
        // после текущей (соседняя), а не в конец списка.
        const t = { ...fresh(), url: typeof d === "string" ? d : "" };
        const tabs = [...p.tabs];
        tabs.splice(p.active + 1, 0, t);
        update({ tabs, active: p.active + 1 });
        open(-1);
      }
      else if (k === "download") {
        const key: string = Array.isArray(d) ? d[0] : d.path;
        if (!key || removedDownloads.current.has(key)) return;
        const rec: DL = Array.isArray(d)
          ? { name: baseName(d[0]), size: null, status: d[1] }
          : {
              name: d.name || baseName(d.path),
              size: typeof d.size === "number" ? d.size : null,
              status: d.status || "",
            };
        files((old) => ({ ...old, [key]: rec }));
        if (rec.status === "Готово")
          set((old) => ({
            ...old,
            completed: { ...old.completed, [key]: rec },
          }));
      } else if (k === "background_reset") {
        // Rust очистил фон в SQLite — синхронизируем состояние:
        // Speed Dial сразу теряет видео/фото и показывает дефолт.
        update({ bgimg: d?.bgimg || "", video: d?.video || "" });
      } else if (k === "png_removed") {
        // Rust очистил PNG-объект в SQLite — синхронизируем состояние:
        // перетаскиваемый стикер на стартовой странице исчезает сразу,
        // координаты сброшены к дефолтным.
        update({ png: d?.png || "", x: d?.x ?? 10, y: d?.y ?? 20 });
      } else if (k === "download_dir") {
        update({ downloadDir: d });
      } else if (k === "nav_start") {
        // Rust: Started — сервер начал отдавать страницу: полоса к 75%.
        if (Array.isArray(d) && d[0] === current.id) startStripe();
      } else if (k === "nav_error") {
        // Rust: таймаут загрузки, показана локальная заглушка — полосу в 100%.
        if (Array.isArray(d) && d[0] === current.id) finishStripe();
      } else if (k === "location") {
        // Локальные страницы (заглушка таймаута Rust, about:blank) адрес
        // вкладки не меняют: не уходим по ним в поиск по кругу.
        if (
          typeof d[1] !== "string" ||
          !d[1] ||
          d[1] === "about:blank" ||
          d[1].startsWith("splashwave://")
        )
          return;
        if (d[0] === current.id && url && url !== d[1]) go(d[1]);
        else {
          // Finished для текущей вкладки — полоса добегает до 100%
          // (редирект выше сам перезапускает её через go()).
          if (d[0] === current.id) finishStripe();
          if (d[0] !== current.id)
            update({
              tabs: p.tabs.map((t) => (t.id === d[0] ? { ...t, url: d[1] } : t)),
            });
        }
      } else if (k === "view_mode") {
        // Rust — источник истины по режиму экрана: применяем его панель,
        // только если она другая. Тот же раздел по имени = та же
        // InternalPage (подпанели настроек локальны для JS, не трогаем).
        const samePage =
          Array.isArray(d) &&
          d[0] === "internal" &&
          PAGE_NAMES[panel] === d[1];
        if (!samePage) {
          const target =
            d === "side"
              ? 20
              : Array.isArray(d) && d[0] === "internal"
                ? (PAGE_PANELS[d[1]] ?? -1)
                : -1;
          if (target !== panel) show(target);
        }
      } else if (k === "tabs_reordered") {
        // Rust подтвердил порядок после reorder_tabs; применяем, только
        // если локальный порядок не совпал (обычно фронт уже применил сам).
        const order: string[] = Array.isArray(d) ? d : [];
        const byId = new Map(p.tabs.map((t) => [t.id, t]));
        if (
          order.length === p.tabs.length &&
          order.every((id) => byId.has(id)) &&
          order.some((id, j) => id !== p.tabs[j].id)
        ) {
          const tabs = order.map(
            (id) => byId.get(id) as (typeof p.tabs)[number],
          );
          const activeId = p.tabs[p.active]?.id;
          update({
            tabs,
            active: Math.max(0, tabs.findIndex((t) => t.id === activeId)),
          });
        }
      } else if (k === "info") info(d);
      else if (k === "key") key(d);
      else if (k === "history_add")
        update({
          history: [d, ...p.history.filter((x) => x.id !== d.id)].slice(0, 1500),
        });
      else if (k === "avatar") setAvatarDraft(d);
      else if (k === "tileicon") {
        const i = tileIconIdx.current;
        if (i >= 0)
          update({
            sites: pRef.current.sites.map((s, j) => (j === i ? [s[0], s[1], d] : s)),
          });
      } else if (k === "ram_info") setRamMb(+d || 0);
      else if (
        [
          "logo",
          "png",
          "sound",
          "bgimg",
          "typingSfx",
          "clickSfx",
          "newTabSfx",
          "closeTabSfx",
          "fontUrl",
          "cursorUrl",
        ].includes(k)
      )
        update({ [k]: d });
    };
    function key(e: any) {
      const k = e.key.toLowerCase();
      if (k === "escape") open(-1);
      else if (k === "f11") {
        e.preventDefault?.();
        full();
      } else if (e.ctrlKey || e.metaKey) {
        if (!["t", "l", "w", "f", "h", "j", "p"].includes(k)) return;
        e.preventDefault?.();
        if (k === "t") e.shiftKey ? restore() : tab();
        if (k === "w") close(p.active);
        if (k === "l") bar.current?.select();
        if (k === "f") open(11);
        if (k === "h") open(4);
        if (k === "j") open(5);
        if (k === "p") open(10);
      }
    }
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  });
  const field = (label: string, k: "brand" | "video") => (
    <label>
      {label}
      <input value={p[k]} onChange={(e) => update({ [k]: e.target.value })} />
    </label>
  );
  const check = (
    label: string,
    k:
      | "rgb"
      | "bar"
      | "record"
      | "light"
      | "saveTabs"
      | "translate"
      | "typingSfxOn"
      | "fxOn"
      | "clockOn"
      | "clock24"
      | "clockSec"
      | "clockDate"
      | "ramOn"
      | "trailOn",
  ) => (
    <label className="row">
      {label}
      <input
        type="checkbox"
        checked={p[k]}
        onChange={() => update({ [k]: !p[k] })}
      />
    </label>
  );
  const engine = (
    <label>
      Поиск по умолчанию
      <select
        value={p.engine}
        onChange={(e) => update({ engine: e.target.value })}
      >
        {Object.keys(engines).map((x) => (
          <option key={x}>{x}</option>
        ))}
      </select>
    </label>
  );
  const permRow = (k: keyof typeof initial.sitePerms, label: string, scope: "global" | "site") => {
    const h = host(url);
    const val =
      scope === "site"
        ? p.sitePermsSites[h]?.[k] ?? p.sitePerms[k] ?? "ask"
        : p.sitePerms[k] ?? "ask";
    return (
      <label className="row">
        <span>{label}</span>
        <select
          value={val}
          onChange={(e) => {
            const v = e.target.value;
            if (scope === "site")
              update({
                sitePermsSites: {
                  ...p.sitePermsSites,
                  [h]: { ...(p.sitePermsSites[h] || {}), [k]: v },
                },
              });
            else update({ sitePerms: { ...p.sitePerms, [k]: v } });
          }}
        >
          <option value="ask">Спрашивать</option>
          <option value="allow">Разрешить</option>
          <option value="block">Блокировать</option>
        </select>
      </label>
    );
  };
  const list = (k: "favorites" | "reading") =>
    p[k].length ? (
      p[k].map((s) => (
        <div className="row" key={s}>
          <button onClick={() => go(s)}>{s}</button>
          {btn("Удалить", <I.X />, () => toggle(k, s))}
        </div>
      ))
    ) : (
      <small>Список пуст</small>
    );
  function voice() {
    const R = w.SpeechRecognition || w.webkitSpeechRecognition;
    if (!R) return info("Голосовой поиск не поддерживается движком");
    const r = new R();
    r.lang = "ru-RU";
    r.onresult = (e: any) => {
      search(e.results[0][0].transcript);
      notify("");
    };
    r.onerror = () => info("Не удалось получить звук. Проверьте микрофон");
    r.start();
    info("Говорите…");
  }
  if (mini)
    return (
      <div className="minimized">
        <button onClick={() => minimize(false)}>
          {logo(p.logo)} Развернуть {p.brand}
        </button>
      </div>
    );
  // ===== Режим редактирования расположения (Layout Editor) =====
  // В обычном режиме перетаскивание полностью отключено: обработчики
  // вешаются только при layoutOn. Позиции хранятся черновиком lay
  // отдельно от профиля — «Отмена» не пишет в SQLite, «Сохранить» пишет
  // весь набор через update() (профиль целиком сохраняется в БД).
  const layHandlers = (key: "clock" | "search" | "sites" | "sticker") => ({
      onPointerDown: (e: any) => {
        if (!layoutOn) return;
        e.preventDefault();
        // Смещение захвата внутри элемента: элемент не прыгает к
        // курсору, а едет ровно за точкой, за которую его взяли.
        const r = e.currentTarget.getBoundingClientRect();
        layGrab.current = [e.clientX - r.left, e.clientY - r.top];
        e.currentTarget.setPointerCapture(e.pointerId);
      },
      onPointerMove: (e: any) => {
        if (!layoutOn || !e.currentTarget.hasPointerCapture(e.pointerId))
          return;
        const hr = homeRef.current?.getBoundingClientRect();
        if (!hr || !hr.width) return;
        const r = e.currentTarget.getBoundingClientRect();
        // Позиция черновика — левый верхний угол элемента в пикселях
        // от стартовой области (без translate-центрирования: в режиме
        // редактирования CSS его отключает, см. .layout-edit .lay-el).
        // Кламп по размеру элемента: за края не уходит, скроллбара нет.
        let lx = e.clientX - hr.left - layGrab.current[0],
          ly = e.clientY - hr.top - layGrab.current[1];
        // Магнитные направляющие: центр элемента в пределах 8px от
        // центральной оси окна — прилипает точно к центру.
        const sv = Math.abs(lx + r.width / 2 - hr.width / 2) <= 8,
          sh = Math.abs(ly + r.height / 2 - hr.height / 2) <= 8;
        if (sv) lx = hr.width / 2 - r.width / 2;
        if (sh) ly = hr.height / 2 - r.height / 2;
        lx = Math.min(Math.max(lx, 0), Math.max(0, hr.width - r.width));
        ly = Math.min(Math.max(ly, 0), Math.max(0, hr.height - r.height));
        setSnap({ v: sv, h: sh });
        setLay((old) =>
          old ? { ...old, [key]: [lx, ly] as [number, number] } : old,
        );
      },
      onPointerUp: (e: any) => {
        if (e.currentTarget.hasPointerCapture(e.pointerId))
          e.currentTarget.releasePointerCapture(e.pointerId);
        setSnap({ v: false, h: false });
      },
      onPointerCancel: (e: any) => {
        if (e.currentTarget.hasPointerCapture(e.pointerId))
          e.currentTarget.releasePointerCapture(e.pointerId);
        setSnap({ v: false, h: false });
      },
      // Пока идёт перетаскивание, клики по кнопкам/ссылкам внутри
      // элемента не должны срабатывать (плитки не уводят со страницы).
      onClickCapture: (e: any) => {
        if (layoutOn) {
          e.preventDefault();
          e.stopPropagation();
        }
      },
    }),
    // Фактическая позиция элемента в пикселях от стартовой области:
    // то, что видит пользователь ДО перевода в absolute (rect.left/top
    // минус rect родителя). Никаких % на этом этапе — именно они и
    // уводили элементы влево, пока панель ещё сворачивалась.
    layPos = (
      el: HTMLElement | null,
      fb: [number, number],
    ): [number, number] => {
      const hr = homeRef.current?.getBoundingClientRect();
      if (!hr || !hr.width) return fb;
      if (!el) return [(fb[0] / 100) * hr.width, (fb[1] / 100) * hr.height];
      const r = el.getBoundingClientRect();
      return [r.left - hr.left, r.top - hr.top];
    },
    openLayout = () => {
      // Панель настроек сворачивается с анимацией padding-right у main
      // (0.18s в CSS): если замерить сразу, центры берутся от ещё
      // суженной области — элементы после перевода в absolute остаются
      // левее финального центра. Ждём конца анимации и только потом
      // фиксируем фактические px-координаты каждого элемента.
      open(-1);
      window.setTimeout(() => {
        setLay({
          clock: layPos(clockElRef.current, [50, 16]),
          search: layPos(searchElRef.current, [50, 38]),
          sites: layPos(sitesElRef.current, [50, 58]),
          sticker: layPos(stickerElRef.current, [p.x, p.y]),
        });
        setSnap({ v: false, h: false });
        setLayoutOn(true);
      }, 200);
    },
    layFactory = (): {
      clock: [number, number];
      search: [number, number];
      sites: [number, number];
      sticker: [number, number];
    } => {
      const hr = homeRef.current?.getBoundingClientRect();
      const pos = (
        el: HTMLElement | null,
        fx: number,
        fy: number,
      ): [number, number] => {
        if (!hr) return [0, 0];
        const w = el?.offsetWidth || 0,
          h = el?.offsetHeight || 0;
        return [
          hr.width * (fx / 100) - w / 2,
          hr.height * (fy / 100) - h / 2,
        ];
      };
      return {
        clock: pos(clockElRef.current, 50, 16),
        search: pos(searchElRef.current, 50, 38),
        sites: pos(sitesElRef.current, 50, 58),
        sticker: pos(stickerElRef.current, 10, 20),
      };
    },
    saveLayout = () => {
      if (lay) {
        // Черновик в px (верхний левый угол) -> в профиль как раньше:
        // центр элемента в процентах от стартовой области.
        const hr = homeRef.current?.getBoundingClientRect();
        const pct = (
          el: HTMLElement | null,
          v: [number, number],
        ): [number, number] => {
          if (!hr || !hr.width || !hr.height) return v;
          const r = el?.getBoundingClientRect(),
            w = r?.width || 0,
            h = r?.height || 0;
          return [
            ((v[0] + w / 2) / hr.width) * 100,
            ((v[1] + h / 2) / hr.height) * 100,
          ];
        };
        const c = pct(clockElRef.current, lay.clock),
          s = pct(searchElRef.current, lay.search),
          t = pct(sitesElRef.current, lay.sites),
          st = pct(stickerElRef.current, lay.sticker);
        update({
          clockX: c[0],
          clockY: c[1],
          searchX: s[0],
          searchY: s[1],
          sitesX: t[0],
          sitesY: t[1],
          x: st[0],
          y: st[1],
        });
      }
      setLay(null);
      setLayoutOn(false);
      setSnap({ v: false, h: false });
    },
    cancelLayout = () => {
      setLay(null);
      setLayoutOn(false);
      setSnap({ v: false, h: false });
    },
    // PNG-стикер — исключение из блокировки: в обычном режиме его
    // можно свободно перетаскивать в любой момент. Позиция во время
    // драга живёт в stPos и пишется в профиль (SQLite) один раз —
    // при отпускании кнопки мыши, с клампом по краям стартовой.
    stickerPct = (e: any): [number, number] | null => {
      const hr = homeRef.current?.getBoundingClientRect(),
        el = stickerElRef.current;
      if (!hr || !el || !hr.width) return null;
      const r = el.getBoundingClientRect(),
        halfX = (r.width / 2 / hr.width) * 100,
        halfY = (r.height / 2 / hr.height) * 100;
      return [
        Math.min(
          Math.max(((e.clientX - hr.left) / hr.width) * 100, halfX),
          Math.max(halfX, 100 - halfX),
        ),
        Math.min(
          Math.max(((e.clientY - hr.top) / hr.height) * 100, halfY),
          Math.max(halfY, 100 - halfY),
        ),
      ];
    },
    stickerHandlers = {
      onPointerDown: (e: any) => {
        e.currentTarget.setPointerCapture(e.pointerId);
      },
      onPointerMove: (e: any) => {
        if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
        const v = stickerPct(e);
        if (v) setStPos(v);
      },
      onPointerUp: (e: any) => {
        if (e.currentTarget.hasPointerCapture(e.pointerId))
          e.currentTarget.releasePointerCapture(e.pointerId);
        const v = stickerPct(e);
        if (v) update({ x: v[0], y: v[1] });
        setStPos(null);
      },
      onPointerCancel: (e: any) => {
        if (e.currentTarget.hasPointerCapture(e.pointerId))
          e.currentTarget.releasePointerCapture(e.pointerId);
        setStPos(null);
      },
    },
    // Свободная позиция: в редакторе — всегда (черновик), иначе —
    // если в профиле сохранены координаты (>= 0). systems -1 = поток.
    clockFree = layoutOn ? !!lay : p.clockX >= 0,
    searchFree = layoutOn ? !!lay : p.searchX >= 0,
    sitesFree = layoutOn ? !!lay : p.sitesX >= 0,
    renderClock = (free: boolean) => (
      <div
        ref={clockElRef}
        data-lay-label="Часы и дата"
        className={"clock-widget lay-el" + (free ? " free" : "")}
        style={
          free
            ? {
                left:
                  layoutOn && lay ? lay.clock[0] + "px" : p.clockX + "%",
                top: layoutOn && lay ? lay.clock[1] + "px" : p.clockY + "%",
              }
            : undefined
        }
        {...(layoutOn ? layHandlers("clock") : {})}
      >
        <div className="clock">
          {now.toLocaleTimeString("ru", {
            hour: "2-digit",
            minute: "2-digit",
            hour12: !p.clock24,
            ...(p.clockSec ? { second: "2-digit" as const } : {}),
          })}
        </div>
        {p.clockDate && (
          <div className="date">
            {now.toLocaleDateString("ru", {
              weekday: "long",
              month: "long",
              day: "numeric",
            })}
          </div>
        )}
      </div>
    ),
    renderSearch = (free: boolean) => (
              <div
                ref={searchElRef}
                data-lay-label="Поисковая строка"
                className={"search lay-el " + (p.rgb ? "rgb" : "") + (free ? " lay-free" : "")}
                style={
                  {
                    animationDuration: p.speed + "s",
                    "--ra": p.rgbColors[0],
                    "--rb": p.rgbColors[1],
                    "--rc": p.rgbColors[2],
                    ...(free && layoutOn && lay
                      ? { left: lay.search[0] + "px", top: lay.search[1] + "px" }
                      : free
                        ? { left: p.searchX + "%", top: p.searchY + "%" }
                        : {}),
                  } as CSSProperties
                }
                {...(layoutOn ? layHandlers("search") : {})}
              >
                {btn(
                  "Выбрать поиск",
                  <>
                    {p.engine === "Google" ? (
                      <FcGoogle size={27} />
                    ) : (
                      p.engine[0]
                    )}
                    <I.ChevronDown size={14} />
                  </>,
                  () => open(19),
                )}
                <input
                  placeholder="Поиск в интернете"
                  value={query}
                  onKeyDown={(e) => {
                    if (e.key.length === 1) typeSfx();
                    if (e.key === "Enter") go(query);
                  }}
                  onChange={(e) => search(e.target.value)}
                />
                {btn("Голосовой поиск", <I.Mic />, voice)}
                <i />
                {btn("Найти", <I.Search />, () =>
                  query
                    ? go(query)
                    : (
                        document.querySelector(
                          ".search input",
                        ) as HTMLInputElement
                      ).focus(),
                )}
              </div>
    ),
    renderSites = (free: boolean) => (
              <div
                ref={sitesElRef}
                data-lay-label="Плитки быстрого доступа"
                className={"sites lay-el" + (free ? " lay-free" : "")}
                style={
                  free
                    ? {
                        left:
                          layoutOn && lay
                            ? lay.sites[0] + "px"
                            : p.sitesX + "%",
                        top:
                          layoutOn && lay
                            ? lay.sites[1] + "px"
                            : p.sitesY + "%",
                      }
                    : undefined
                }
                {...(layoutOn ? layHandlers("sites") : {})}
              >
                {p.sites.map(([name, link, icon], i) => (
                  <button
                    key={i}
                    onContextMenu={(e) => {
                      if (layoutOn) return;
                      e.preventDefault();
                      open(17);
                      input(name);
                      value(link);
                    }}
                    onClick={() => !layoutOn && go(link)}
                  >
                    {icon ? (
                      <img className="tile-img" src={icon} alt="" draggable={false} />
                    ) : (
                      <TileFav name={name} link={link} />
                    )}
                    {name}
                  </button>
                ))}
                <button onClick={() => !layoutOn && open(17)}>
                  <b>
                    <I.Plus size={29} />
                  </b>
                  Добавить
                </button>
              </div>
    );
  return (
    <div
      className={
        "app " +
        (p.light ? "light" : "") +
        (panel >= 0 && panel !== 20 ? " internal-open" : "") +
        (p.cursorUrl ? " has-cursor" : "")
      }
      style={
        {
          "--accent": p.accent,
          "--radius": p.radius + "px",
          "--glass-a": p.glassA / 100,
          // blur(0px) всё равно создаёт композитный слой в Chromium —
          // при непрозрачных панелях backdrop-filter полностью отключаем.
          "--glass-filter":
            p.glassA >= 100
              ? "none"
              : "blur(" + Math.round(((100 - p.glassA) / 100) * 18) + "px)",
          "--uicursor": p.cursorUrl
            ? `url("${p.cursorUrl}") 16 16, auto`
            : undefined,
          fontFamily:
            p.fontPreset === "mono"
              ? "Consolas, 'Courier New', monospace"
              : p.fontPreset === "game"
                ? "'Arial Black', Impact, 'Segoe UI', sans-serif"
                : p.fontPreset === "custom" && p.fontUrl
                  ? "'SplashCustom', 'Segoe UI', sans-serif"
                  : undefined,
        } as any
      }
      onMouseOver={(e) => {
        if (!p.sound) return;
        const b = (e.target as HTMLElement).closest("button");
        if (
          b &&
          (!(e.relatedTarget instanceof Node) || !b.contains(e.relatedTarget))
        ) {
          if (native) send("play");
          else if (audio.current) {
            audio.current.currentTime = 0;
            audio.current.play().catch(() => {});
          }
        }
      }}
    >
      {p.fontPreset === "custom" && p.fontUrl && (
        <style>
          {`@font-face{font-family:'SplashCustom';src:url('${p.fontUrl}')${fontFmt(p.fontUrl)};}`}
        </style>
      )}
      <header style={vfs || mfs ? { display: "none" } : undefined}>
        <div
          className={"tabs" + (dragging !== null ? " drag-active" : "")}
          onDragLeave={(e) => {
            // Сбрасываем индикатор только при выходе за панель целиком;
            // между вкладками dragover сам перезапишет цель (без мигания).
            if (!e.currentTarget.contains(e.relatedTarget as Node))
              setDragOver(null);
          }}
          onDragOver={(e) => {
            if (dragFrom.current === null) return;
            e.preventDefault();
            e.dataTransfer.dropEffect = "move";
          }}
          onDrop={() => {
            // Сброс мимо вкладок (пустая область панели) — в самый конец.
            if (dragFrom.current !== null)
              dropTab(dragFrom.current, p.tabs.length - 1);
          }}
          onMouseDown={(e) => {
            // Полноэкранный режим (F11/видео): пустая шапка окно не тянет.
            if (e.target === e.currentTarget && !vfs && !mfs) send("drag");
          }}
          onDoubleClick={(e) => {
            if (e.target === e.currentTarget) send("max");
          }}
        >
          <button className="brand" onClick={() => open(15)}>
            {logo(p.logo)}
            {p.brand}
          </button>
          {p.tabs.map((t, i) => {
            return (
            <div
              key={t.id}
              draggable
              onDragStart={(e) => {
                // Клик по крестику × не должен запускать перетаскивание.
                if (
                  (e.target as HTMLElement).closest(".tab>button:last-child")
                ) {
                  e.preventDefault();
                  return;
                }
                dragFrom.current = i;
                setDragging(i);
                e.dataTransfer.effectAllowed = "move";
                e.dataTransfer.setData("text/plain", t.id);
              }}
              onDragOver={(e) => {
                if (dragFrom.current === null) return;
                e.preventDefault();
                e.stopPropagation();
                e.dataTransfer.dropEffect = "move";
                // Только индикатор: DOM в dragover не переставляем и соседей
                // не двигаем — иначе цикл «уехала из-под курсора/вернулась».
                // Над самой перетаскиваемой вкладкой индикатор не показываем.
                if (i === dragFrom.current) {
                  setDragOver(null);
                  return;
                }
                const hit = dragTarget(e, i);
                setDragOver((o) => {
                  if (o && o.index === hit.index) {
                    if (o.before === hit.before) return o;
                    // Гистерезис 6px у центра вкладки: сторона вставки
                    // не прыгает, когда курсор дрожит на границе половин.
                    const r = e.currentTarget.getBoundingClientRect();
                    if (Math.abs(e.clientX - (r.left + r.width / 2)) < 6)
                      return o;
                  }
                  return hit;
                });
              }}
              onDrop={(e) => {
                e.stopPropagation();
                finishDrop(e, i);
              }}
              onDragEnd={endDrag}
              className={
                "tab " +
                (i === p.active ? "active " : "") +
                (priv || t.inc ? "inc " : "") +
                (dragging === i ? "dragging " : "") +
                (dragOver?.index === i
                  ? dragOver.before
                    ? "drop-before"
                    : "drop-after"
                  : "")
              }
            >
              <button onClick={() => update({ active: i })}>
                {priv || t.inc ? (
                  <I.Glasses />
                ) : t.url ? (
                  <TabFav fav={t.fav} url={t.url} />
                ) : (
                  <I.LayoutGrid />
                )}
                <span>
                  {priv || t.inc ? "Инкогнито · " : ""}
                  {t.title || host(t.url)}
                </span>
              </button>
              {btn("Закрыть вкладку", <I.X />, () => close(i))}
            </div>
            );
          })}
          {btn("Новая вкладка", <I.Plus />, () => tab())}
          <div className="windows">
            {btn("Свернуть", <I.Minus />, () =>
              native ? send("min") : minimize(true),
            )}
            {btn("Развернуть", <I.Square />, () =>
              native ? send("max") : full(),
            )}
            {btn("Закрыть", <I.X />, () =>
              native ? send("close") : minimize(true),
            )}
          </div>
        </div>
        <div className="toolbar">
          <button
            disabled={!current.back.length}
            onClick={() => go(current.back[0], -1)}
            title="Назад"
          >
            <I.ArrowLeft />
          </button>
          <button
            disabled={!current.next.length}
            onClick={() => go(current.next[0], 1)}
            title="Вперёд"
          >
            <I.ArrowRight />
          </button>
          {btn("Обновить", <I.RotateCw />, () => {
            if (url) {
              startStripe();
              send("reload");
            } else location.reload();
          })}
          {btn("Домой", <I.House />, () => (url ? go("", 2) : search("")))}
          <div className="address">
            {btn("Параметры сайта", <I.SlidersHorizontal />, () => open(21))}
            <input
              ref={bar}
              value={addr}
              onFocus={(e) => e.target.select()}
              onChange={(e) => address(e.target.value)}
              onKeyDown={(e) => {
                if (e.key.length === 1) typeSfx();
                if (e.key === "Enter") go(addr);
              }}
              placeholder="Введите адрес или поисковый запрос"
            />
            {btn(
              "Закладки",
              <I.Star
                fill={p.favorites.includes(url) ? "currentColor" : "none"}
              />,
              () => (url ? toggle("favorites", url) : open(3)),
            )}
          </div>
          {btn("Перевести страницу", <I.Languages />, () =>
            native
              ? send("translate_current_tab", p.translateLang)
              : info("Перевод доступен в настольном приложении"),
          )}
          {btn("Скачивания", <I.Download />, () => open(5))}
          {btn("Расширения", <I.Puzzle />, () => open(8))}
          <i />
          <button
            className="avatar avatar-wrap"
            title="Профиль"
            aria-label="Профиль"
            onClick={() => open(18)}
          >
            {p.avatar ? (
              <img className="avatar-img" src={p.avatar} alt="" />
            ) : priv ? (
              <I.Glasses />
            ) : (
              <I.UserRound />
            )}
            <span className="avatar-name">
              {priv ? "Инкогнито" : p.userName?.trim() || w.profile || "Профиль"}
            </span>
          </button>
          {btn("Меню", <I.Menu />, () =>
            native
              ? send("toggle_menu")
              : panel === 20
                ? open(-1)
                : open(20),
          )}
        </div>
        {p.bar && (
          <div className="bookbar">
            {p.favorites.length
              ? p.favorites.map((s) => (
                  <button key={s} onClick={() => go(s)}>
                    {host(s)}
                  </button>
                ))
              : "Нет закладок"}
          </div>
        )}
      </header>
      {pwPrompt && (
        <div className="pw-prompt" style={{ top: p.bar ? 134 : 100 }}>
          <button
            className="pw-x"
            aria-label="Не сохранять"
            onClick={declinePwPrompt}
          >
            <I.X />
          </button>
          <strong>Сохранить пароль?</strong>
          <small>{pwPrompt.origin}</small>
          <label>
            Логин
            <input
              autoComplete="off"
              value={pwPrompt.username}
              onChange={(e) =>
                setPwPrompt({ ...pwPrompt, username: e.target.value })
              }
            />
          </label>
          <label>
            Пароль
            <span className="pw-pass">
              <input
                autoComplete="off"
                type={pwShow ? "text" : "password"}
                value={pwPrompt.password}
                onChange={(e) =>
                  setPwPrompt({ ...pwPrompt, password: e.target.value })
                }
              />
              <button
                onClick={() => setPwShow(!pwShow)}
                aria-label={pwShow ? "Скрыть пароль" : "Показать пароль"}
              >
                {pwShow ? <I.EyeOff /> : <I.Eye />}
              </button>
            </span>
          </label>
          {!vaultKeyRef.current && (
            <label>
              Мастер-пароль хранилища
              <input
                type="password"
                autoComplete="off"
                placeholder="Не менее 10 символов"
                value={pwMaster}
                onChange={(e) => setPwMaster(e.target.value)}
              />
            </label>
          )}
          {pwErr && <small role="alert">{pwErr}</small>}
          <div className="row">
            <button disabled={pwBusy} onClick={savePwPrompt}>
              Сохранить
            </button>
            <button disabled={pwBusy} onClick={declinePwPrompt}>
              Нет
            </button>
          </div>
        </div>
      )}
      <main
        ref={homeRef}
        className={layoutOn ? "layout-edit" : undefined}
      >
        {!url && (
          <>
            {p.bgimg ? (
              <div
                className="bg"
                style={{
                  backgroundImage: `url("${p.bgimg}")`,
                  backgroundSize: "cover",
                  backgroundPosition: "center",
                  backgroundRepeat: "no-repeat",
                }}
              />
            ) : (
              p.video &&
              (youtube(p.video) ? (
                <iframe
                  key={p.video}
                  className="bg"
                  src={youtube(p.video)}
                  sandbox="allow-scripts allow-same-origin"
                  allow="autoplay"
                />
              ) : (
                /^https?:/.test(p.video) && (
                  <video
                    className="bg"
                    src={p.video}
                    autoPlay
                    muted
                    loop
                    playsInline
                    onError={() => info("Видео недоступно")}
                  />
                )
              ))
            )}
            {p.bgBlur > 0 && (
              <div
                className="bgfx"
                style={{ backdropFilter: `blur(${p.bgBlur}px)` }}
              />
            )}
            {p.bgDim > 0 && (
              <div
                className="bgfx"
                style={{ background: `rgba(0,0,0,${p.bgDim / 100})` }}
              />
            )}
            {p.fxOn && <FxCanvas preset={p.fxPreset} density={p.fxDensity} />}
            {p.trailOn && <TrailCanvas accent={p.accent} rgb={p.rgb} />}
            {p.png && (
              <div
                ref={stickerElRef}
                data-lay-label="PNG-стикер"
                className="sticker-wrap lay-el"
                style={
                  layoutOn && lay
                    ? {
                        left: lay.sticker[0] + "px",
                        top: lay.sticker[1] + "px",
                      }
                    : {
                        left: (stPos ? stPos[0] : p.x) + "%",
                        top: (stPos ? stPos[1] : p.y) + "%",
                      }
                }
                {...(layoutOn ? layHandlers("sticker") : stickerHandlers)}
              >
                <img
                  draggable={false}
                  className="sticker"
                  src={p.png}
                  alt=""
                />
              </div>
            )}
            <section style={{ transform: `scale(${zoom / 100})` }}>
              {p.clockOn && !clockFree && renderClock(false)}
              {!searchFree && renderSearch(false)}
              {!sitesFree && renderSites(false)}
            </section>
            {p.clockOn && clockFree && renderClock(true)}
            {searchFree && renderSearch(true)}
            {sitesFree && renderSites(true)}
            {p.ramOn && (
              <div className="ram-widget">
                <span>RAM: {ramMb ? `${ramMb} МБ` : "…"}</span>
                <button
                  title="Очистить память"
                  aria-label="Очистить память"
                  onClick={() => native && send("trim_memory")}
                >
                  <I.Eraser />
                </button>
              </div>
            )}
            <footer>
              <button onClick={() => open(13)}>
                <I.SlidersHorizontal />
                Настроить
              </button>
            </footer>
            {layoutOn && (
              <>
                <div className={"snap-guide v" + (snap.v ? " on" : "")} />
                <div className={"snap-guide h" + (snap.h ? " on" : "")} />
                <div className="layout-panel">
                  <span className="layout-title">
                    Режим настройки расположения
                  </span>
                  <button onClick={saveLayout}>
                    <I.Check /> Сохранить
                  </button>
                  <button
                    onClick={() =>
                      setLay(layFactory())
                    }
                  >
                    <I.RotateCcw /> Вернуть в изначальное положение
                  </button>
                  <button onClick={cancelLayout}>
                    <I.X /> Отмена
                  </button>
                </div>
              </>
            )}
          </>
        )}
      </main>
      {stripeOn && (
        <div className="loader-bar" style={{ top: p.bar ? 126 : 92 }}>
          <i
            style={{
              width: `${stripePct}%`,
              transitionDuration: stripePct >= 100 ? "150ms" : "300ms",
            }}
          />
        </div>
      )}
      {panel >= 0 && (
        <div
          className={"overlay " + (panel === 20 ? "menu" : "internal")}
          style={
            panel === 20
              ? {
                  paddingTop: (p.bar ? 126 : 92) + "px",
                  paddingRight: 0,
                  paddingBottom: 0,
                  paddingLeft: 0,
                }
              : { top: (p.bar ? 126 : 92) + "px" }
          }
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) open(-1);
          }}
        >
          <article className={panel === 20 ? "side-menu" : undefined}>
            {panel === 20 ? (
              <>
                {icons.map((Icon, i) =>
                  // «Персонализация» (13) убрана из главного меню: раздел
                  // доступен только из Настроек. Индексы не сдвигаем —
                  // icons/names выровнены по номерам панелей.
                  i === 13 ? null : (
                    <button key={i} onClick={() => action(i)}>
                      <Icon />
                      {names[i]}
                    </button>
                  ),
                )}
                <button
                  onClick={() =>
                    native
                      ? send("trim_memory")
                      : info("Очистка памяти доступна в настольном приложении")
                  }
                >
                  <I.Trash2 /> Очистить память
                </button>
              </>
            ) : (
              <>
                <div className="row">
                  {panel === 13 ||
                  panel === 18 ||
                  panel === 21 ||
                  panel === 22 ||
                  panel === 23 ? (
                    <button onClick={() => open(14)} title="К категориям настроек">
                      <I.ArrowLeft /> К категориям
                    </button>
                  ) : (
                    <button onClick={goBack} title="Назад к предыдущему экрану">
                      <I.ArrowLeft /> Назад
                    </button>
                  )}
                  <h2>{names[panel]}</h2>
                  {btn("Закрыть", <I.X />, () => open(-1))}
                </div>
                {panel === 3 && (
                  <>
                    {check("Панель закладок", "bar")}
                    <strong>Избранное</strong>
                    {url && (
                      <button onClick={() => toggle("favorites", url)}>
                        ★ {p.favorites.includes(url) ? "Убрать" : "Добавить"}{" "}
                        текущую страницу
                      </button>
                    )}
                    {list("favorites")}
                    <strong>Прочитать позже</strong>
                    {url && (
                      <button onClick={() => toggle("reading", url)}>
                        Изменить статус страницы
                      </button>
                    )}
                    {list("reading")}
                  </>
                )}
                {panel === 4 && (
                  <>
                    <input
                      placeholder="Поиск по адресу или дате"
                      value={text}
                      onChange={(e) => input(e.target.value)}
                    />
                    <button onClick={restore}>
                      Восстановить вкладку · Ctrl+Shift+T
                    </button>
                    {confirmHist ? (
                      <div className="row">
                        <small>Удалить всю историю без восстановления?</small>
                        <button onClick={() => setConfirmHist(false)}>
                          Отмена
                        </button>
                        <button
                          className="danger"
                          onClick={() => {
                            if (native) send("history_clear");
                            update({ history: [] });
                            setConfirmHist(false);
                            info("История очищена");
                          }}
                        >
                          Удалить всю историю
                        </button>
                      </div>
                    ) : (
                      <button
                        disabled={!p.history.length}
                        onClick={() => setConfirmHist(true)}
                      >
                        <I.Trash2 /> Очистить всю историю
                      </button>
                    )}
                    {!p.history.length && <small>История пуста</small>}
                    {p.history.map((h) => {
                      const label =
                        new Date(h.ts).toLocaleString("ru") + " · " + h.url;
                      return (
                        label.toLowerCase().includes(text.toLowerCase()) && (
                          <div className="row" key={h.id}>
                            <button onClick={() => go(h.url)}>{label}</button>
                            {btn(
                              "Удалить запись",
                              <I.Trash2 />,
                              () => {
                                if (native) send("history_del", h.id);
                                update({
                                  history: p.history.filter((x) => x.id !== h.id),
                                });
                                info("Запись удалена из истории");
                              },
                            )}
                          </div>
                        )
                      );
                    })}
                  </>
                )}
                {panel === 5 && (
                  <>
                    <small>
                      Папка сохранения:{" "}
                      {p.downloadDir || "Системная папка «Загрузки»"}
                    </small>
                    <button
                      onClick={() =>
                        native
                          ? send("pick_download_dir")
                          : info("Выбор папки доступен в настольном приложении")
                      }
                    >
                      <I.FolderOpen /> Изменить папку
                    </button>
                    <input
                      placeholder="Прямая ссылка на файл"
                      onChange={(e) => input(e.target.value)}
                    />
                    <button
                      onClick={() =>
                        /^https?:\/\//.test(text)
                          ? native
                            ? send("download", text)
                            : go(text)
                          : info("Введите URL файла")
                      }
                    >
                      Скачать
                    </button>
                    {Object.entries(downloads).map(([path, dl]) => {
                      const kind = fileKind(dl.name);
                      const done = dl.status === "Готово";
                      return (
                        <div className="dlcard" key={path}>
                          <span
                            className="dl-ico"
                            style={{
                              color: kind.color,
                              background: kind.color + "22",
                            }}
                            title={kind.label}
                          >
                            <kind.Icon />
                          </span>
                          <div className="dl-main">
                            <strong title={path}>{dl.name}</strong>
                            <small>
                              {kind.label}
                              {dl.size !== null ? " · " + fmtSize(dl.size) : ""} ·{" "}
                              {dl.status}
                            </small>
                          </div>
                          <div className="dl-btns">
                            {done ? (
                              <>
                                <button
                                  title="Открыть файл"
                                  onClick={() => send("open_file", path)}
                                >
                                  <I.FolderOpen /> Открыть
                                </button>
                                <button
                                  title="Показать в папке"
                                  onClick={() => send("reveal_file", path)}
                                >
                                  <I.Folder /> В папке
                                </button>
                              </>
                            ) : (
                              <button
                                title="Пауза / продолжить"
                                onClick={() => send("pause", path)}
                              >
                                {dl.status === "Пауза" ? (
                                  <I.Play />
                                ) : (
                                  <I.Pause />
                                )}
                              </button>
                            )}
                            <button
                              title="Удалить запись"
                              onClick={() => removeDownload(path)}
                            >
                              <I.Trash2 />
                            </button>
                          </div>
                        </div>
                      );
                    })}
                    <small>
                      {Object.keys(downloads).length
                        ? "Нажмите паузу на активной загрузке, чтобы поставить на паузу или продолжить"
                        : "Загрузок пока нет"}
                    </small>
                  </>
                )}
                {panel === 6 && (
                  <Vault
                    cipher={p.vault}
                    url={url}
                    crypt={vault}
                    persist={(vault) => update({ vault })}
                    onKey={(k) => {
                      vaultKeyRef.current = k;
                    }}
                    fill={(entry) => {
                      if (!url || new URL(url).origin !== entry.origin)
                        return info(
                          "Откройте " + entry.origin + " в настольной версии",
                        );
                      send("fill", entry);
                      open(-1);
                    }}
                  />
                )}
                {panel === 7 && (
                  <>
                    <select
                      value={period}
                      onChange={(e) => range(+e.target.value)}
                    >
                      <option value="0">За всё время</option>
                      <option value="1">Последний час</option>
                      <option value="24">Последние сутки</option>
                    </select>
                    {[
                      "История",
                      "Закладки и списки",
                      "Все данные сайтов WebView (за всё время)",
                    ].map((x, i) => (
                      <label className="row" key={x}>
                        {x}
                        <input
                          type="checkbox"
                          checked={clear[i]}
                          onChange={() =>
                            select(clear.map((a, j) => (i === j ? !a : a)))
                          }
                        />
                      </label>
                    ))}
                    <button
                      onClick={() => {
                        if (clear[0]) {
                          if (!period) {
                            if (native) send("history_clear");
                            update({ history: [] });
                          } else {
                            const cutoff = Date.now() - period * 3600000;
                            if (native) send("history_clear_from", cutoff);
                            update({
                              history: p.history.filter((x) => x.ts < cutoff),
                            });
                          }
                          store([]);
                        }
                        if (clear[1]) update({ favorites: [], reading: [] });
                        if (clear[2]) desk("clear");
                        open(-1);
                      }}
                    >
                      Удалить выбранное
                    </button>
                  </>
                )}
                {panel === 8 && (
                  <>
                    <small>
                      Только для посещаемых сайтов в настольной версии.
                      Подключайте только собственный код.
                    </small>
                    <textarea
                      placeholder="JavaScript"
                      defaultValue={p.script}
                      onChange={(e) => input(e.target.value)}
                    />
                    <textarea
                      placeholder="CSS"
                      defaultValue={p.css}
                      onChange={(e) => value(e.target.value)}
                    />
                    <button
                      onClick={(e) => {
                        const fields =
                          e.currentTarget.parentElement!.querySelectorAll(
                            "textarea",
                          );
                        update({
                          script: fields[0].value,
                          css: fields[1].value,
                        });
                        open(-1);
                      }}
                    >
                      Применить к новым страницам
                    </button>
                  </>
                )}
                {panel === 9 && (
                  <>
                    <div className="row">
                      {btn("Уменьшить", <I.Minus />, () =>
                        scale(Math.max(50, zoom - 10)),
                      )}
                      <button onClick={() => scale(100)}>{zoom}%</button>
                      {btn("Увеличить", <I.Plus />, () =>
                        scale(Math.min(200, zoom + 10)),
                      )}
                    </div>
                    <button onClick={full}>Полный экран · F11</button>
                  </>
                )}
                {panel === 10 && (
                  <>
                    <button
                      onClick={() => {
                        open(-1);
                        setTimeout(
                          () => (url ? send("print") : window.print()),
                          100,
                        );
                      }}
                    >
                      Печать / сохранить PDF
                    </button>
                    <button
                      onClick={() =>
                        url
                          ? send("download", url)
                          : info("Сначала откройте страницу в SplashWaveMC")
                      }
                    >
                      Скачать HTML
                    </button>
                    <img width="176" src={qr} />
                    <button
                      onClick={() =>
                        navigator.clipboard
                          .writeText(url || location.href)
                          .then(() => info("Ссылка скопирована"))
                          .catch(() => info("Буфер обмена недоступен"))
                      }
                    >
                      Скопировать ссылку
                    </button>
                  </>
                )}
                {panel === 11 && (
                  <>
                    <input
                      autoFocus
                      placeholder="Текст на странице"
                      onChange={(e) => input(e.target.value)}
                    />
                    <button
                      onClick={() => {
                        open(-1);
                        setTimeout(
                          () =>
                            url
                              ? send("find", text)
                              : !w.find?.(text) && info("Не найдено"),
                          100,
                        );
                      }}
                    >
                      Найти
                    </button>
                  </>
                )}
                {panel === 12 && (
                  <>
                    <button onClick={() => desk("dev")}>
                      Инструменты разработчика
                    </button>
                    <strong>Диспетчер вкладок</strong>
                    {p.tabs.map((t, i) => (
                      <div className="row" key={t.id}>
                        {host(t.url)}{" "}
                        {i === p.active
                          ? "· активна"
                          : t.url && awake.includes(t.id)
                            ? "· в памяти"
                            : "· не загружена"}
                        {btn("Закрыть", <I.X />, () => close(i))}
                      </div>
                    ))}
                  </>
                )}
                {panel === 13 && (
                  <>
                    <div className="row">
                      <button onClick={() => pick("bgimg")}>
                        <I.Image />
                        {p.bgimg ? "Сменить фото фона" : "Фото на задний фон"}
                      </button>
                      {p.bgimg &&
                        btn("Убрать фото фона", <I.Trash2 />, () =>
                          update({ bgimg: "" }),
                        )}
                      {(p.bgimg || p.video) &&
                        btn("Сбросить фон", <I.RotateCcw />, () => {
                          // Сразу убираем фон в интерфейсе; Rust по команде
                          // reset_background затирает его в SQLite.
                          update({ bgimg: "", video: "" });
                          if (native) send("reset_background");
                        })}
                    </div>
                    <small>
                      Статичное изображение (.png, .jpg, .jpeg, .webp)
                      растягивается на весь фон (cover), сохраняется в
                      локальной БД и имеет приоритет над видеофоном.
                    </small>
                    <label>
                      Размытие фона · {p.bgBlur}px
                      <input
                        type="range"
                        min="0"
                        max="25"
                        value={p.bgBlur}
                        onChange={(e) => update({ bgBlur: +e.target.value })}
                      />
                    </label>
                    <label>
                      Затемнение фона · {p.bgDim}%
                      <input
                        type="range"
                        min="0"
                        max="85"
                        value={p.bgDim}
                        onChange={(e) => update({ bgDim: +e.target.value })}
                      />
                    </label>
                    {field("Видеофон · YouTube, MP4 или WebM", "video")}
                    {check("RGB-подсветка", "rgb")}
                    {p.rgb && (
                      <>
                        <div className="row">
                          {p.rgbColors.map((c, i) => (
                            <label className="colorpick" key={i}>
                              Цвет {i + 1}
                              <input
                                type="color"
                                value={c}
                                onChange={(e) =>
                                  update({
                                    rgbColors: p.rgbColors.map((x, j) =>
                                      j === i ? e.target.value : x,
                                    ),
                                  })
                                }
                              />
                            </label>
                          ))}
                        </div>
                        <div className="row">
                          {rgbPresets.map(([pname, cols]) => (
                            <button
                              key={pname}
                              onClick={() => update({ rgbColors: [...cols] })}
                            >
                              {pname}
                            </button>
                          ))}
                        </div>
                        <label>
                          Длительность цикла · {p.speed} с
                          <input
                            type="range"
                            min="1"
                            max="15"
                            value={p.speed}
                            onChange={(e) => update({ speed: +e.target.value })}
                          />
                        </label>
                      </>
                    )}
                    <strong>Атмосферные частицы</strong>
                    {check("Частицы на стартовой странице", "fxOn")}
                    {p.fxOn && (
                      <>
                        <label>
                          Пресет
                          <select
                            value={p.fxPreset}
                            onChange={(e) => update({ fxPreset: e.target.value })}
                          >
                            <option value="off">Отключено</option>
                            <option value="snow">Снег</option>
                            <option value="rain">Дождь</option>
                            <option value="sparks">Летающие искры</option>
                            <option value="dust">Звёздная пыль</option>
                            <option value="matrix">Матрица</option>
                          </select>
                        </label>
                        <label>
                          Плотность и скорость · {p.fxDensity}%
                          <input
                            type="range"
                            min="0"
                            max="100"
                            value={p.fxDensity}
                            onChange={(e) =>
                              update({ fxDensity: +e.target.value })
                            }
                          />
                        </label>
                        <small>
                          Canvas живёт только на стартовой странице: уход
                          на любой сайт полностью останавливает анимацию.
                        </small>
                      </>
                    )}
                    {(["sound", "png"] as const).map((k, i) => (
                      <div key={k} className="row">
                        <button onClick={() => pick(k)}>
                          <I.Upload />
                          {i ? "Добавить PNG-объект" : "Звук при наведении"}
                        </button>
                        {k === "png" ? (
                          <button
                            disabled={!p.png}
                            onClick={() => {
                              // Сразу убираем стикер в интерфейсе; Rust по
                              // команде remove_png_sticker затирает png/x/y
                              // в SQLite и подтверждает нотой png_removed.
                              update({ png: "", x: 10, y: 20 });
                              if (native) send("remove_png_sticker");
                            }}
                          >
                            <I.Trash2 /> Удалить PNG-объект
                          </button>
                        ) : (
                          p[k] &&
                          btn("Убрать", <I.Trash2 />, () =>
                            update({ [k]: "" }),
                          )
                        )}
                      </div>
                    ))}
                    <strong>Звуки действий интерфейса</strong>
                    <small>
                      Файлы лежат в медиа-папке профиля и отдаются через
                      splashwave-media (без base64 в памяти). Пустой слот —
                      без звука, звук наведения выше не меняется.
                    </small>
                    {check("Звук печати (Typing SFX)", "typingSfxOn")}
                    <div className="row">
                      <button onClick={() => pick("typingSfx")}>
                        <I.Upload /> Звук печати (.wav/.mp3/.ogg)
                      </button>
                      {p.typingSfx &&
                        btn("Убрать звук печати", <I.Trash2 />, () =>
                          update({ typingSfx: "" }),
                        )}
                    </div>
                    {p.typingSfxOn && (
                      <label>
                        Громкость печати · {p.typingVol}%
                        <input
                          type="range"
                          min="0"
                          max="100"
                          value={p.typingVol}
                          onChange={(e) =>
                            update({ typingVol: +e.target.value })
                          }
                        />
                      </label>
                    )}
                    {(
                      [
                        ["clickSfx", "Клик по кнопке"],
                        ["newTabSfx", "Открытие новой вкладки"],
                        ["closeTabSfx", "Закрытие вкладки"],
                      ] as const
                    ).map(([k, label]) => (
                      <div className="row" key={k}>
                        <button onClick={() => pick(k)}>
                          <I.Upload /> {label}
                        </button>
                        {p[k] &&
                          btn("Убрать звук", <I.Trash2 />, () =>
                            update({ [k]: "" }),
                          )}
                      </div>
                    ))}
                    <strong>Интерфейс и вкладки</strong>
                    <div className="row">
                      <label className="colorpick">
                        Акцентный цвет
                        <input
                          type="color"
                          value={p.accent}
                          onChange={(e) => update({ accent: e.target.value })}
                        />
                      </label>
                      {btn("Сбросить цвет", <I.RotateCcw />, () =>
                        update({ accent: "#b9a0ff" }),
                      )}
                    </div>
                    <label>
                      Скругление элементов · {p.radius}px
                      <input
                        type="range"
                        min="0"
                        max="24"
                        value={p.radius}
                        onChange={(e) => update({ radius: +e.target.value })}
                      />
                    </label>
                    <label>
                      Прозрачность панелей (стекло) · {p.glassA}%
                      <input
                        type="range"
                        min="30"
                        max="100"
                        value={p.glassA}
                        onChange={(e) => update({ glassA: +e.target.value })}
                      />
                    </label>
                    <label>
                      Шрифт интерфейса
                      <select
                        value={p.fontPreset}
                        onChange={(e) => update({ fontPreset: e.target.value })}
                      >
                        <option value="system">Системный</option>
                        <option value="mono">Моноширинный</option>
                        <option value="game">Игровой / футуристичный</option>
                        <option value="custom">Свой шрифт</option>
                      </select>
                    </label>
                    <div className="row">
                      <button onClick={() => pick("fontUrl")}>
                        <I.Upload /> Свой шрифт (.ttf/.otf/.woff2)
                      </button>
                      {p.fontUrl &&
                        btn("Сбросить шрифт", <I.Trash2 />, () =>
                          update({ fontUrl: "", fontPreset: "system" }),
                        )}
                    </div>
                    <strong>Виджеты стартовой страницы</strong>
                    {check("Виджет часов и даты", "clockOn")}
                    {p.clockOn && (
                      <>
                        {check("24-часовой формат", "clock24")}
                        {check("Показывать секунды", "clockSec")}
                        {check("Показывать дату", "clockDate")}
                        <small>
                          Положение часов (и остальных элементов) — в
                          режиме редактирования расположения ниже.
                        </small>
                        {p.clockX >= 0 && (
                          <button
                            onClick={() => update({ clockX: -1, clockY: -1 })}
                          >
                            <I.RotateCcw /> Вернуть часы на место
                          </button>
                        )}
                      </>
                    )}
                    {check("Виджет монитора RAM", "ramOn")}
                    <strong>Расположение элементов стартовой</strong>
                    <small>
                      В обычном режиме элементы зафиксированы и случайно
                      не двигаются (кроме PNG-стикера — его можно двигать
                      всегда). В режиме редактирования можно свободно
                      перетаскивать часы, поисковую строку, плитки и
                      PNG-стикер; центральные оси экрана работают как
                      магнитные направляющие.
                    </small>
                    <div className="row lay-actions">
                      <button className="lay-btn" onClick={openLayout}>
                        <I.Move /> Настроить положение элементов
                      </button>
                      <button
                        className="lay-btn"
                        onClick={() =>
                          update({
                            clockX: -1,
                            clockY: -1,
                            searchX: -1,
                            searchY: -1,
                            sitesX: -1,
                            sitesY: -1,
                            x: 10,
                            y: 20,
                          })
                        }
                      >
                        <I.RotateCcw /> Вернуть элементы в изначальное
                        положение
                      </button>
                    </div>
                    <strong>Плитки быстрого доступа</strong>
                    <small>
                      Название, адрес и своя картинка плитки; без картинки
                      показывается первая буква (или брендовая иконка).
                    </small>
                    {p.sites.map(([name, link, icon], idx) => (
                      <div className="tile-row" key={idx}>
                        <input
                          value={name}
                          aria-label="Название плитки"
                          onChange={(e) =>
                            update({
                              sites: p.sites.map((s, j) =>
                                j === idx ? [e.target.value, s[1], s[2] || ""] : s,
                              ),
                            })
                          }
                        />
                        <input
                          value={link}
                          aria-label="Адрес плитки"
                          onChange={(e) =>
                            update({
                              sites: p.sites.map((s, j) =>
                                j === idx ? [s[0], e.target.value, s[2] || ""] : s,
                              ),
                            })
                          }
                        />
                        <button
                          title="Своя картинка плитки"
                          aria-label="Своя картинка плитки"
                          onClick={() => {
                            tileIconIdx.current = idx;
                            pick("tileicon");
                          }}
                        >
                          <I.Image />
                        </button>
                        {(icon || "") &&
                          btn("Убрать картинку", <I.Trash2 />, () =>
                            update({
                              sites: p.sites.map((s, j) =>
                                j === idx ? [s[0], s[1], ""] : s,
                              ),
                            }),
                          )}
                        {btn("Удалить плитку", <I.Trash2 />, () =>
                          update({ sites: p.sites.filter((_, j) => j !== idx) }),
                        )}
                      </div>
                    ))}
                    <button
                      onClick={() =>
                        update({ sites: [...p.sites, ["Новый сайт", "example.com", ""]] })
                      }
                    >
                      <I.Plus /> Добавить плитку
                    </button>
                    <strong>Курсор и шлейф</strong>
                    <div className="row">
                      <button onClick={() => pick("cursorUrl")}>
                        <I.Upload /> Свой курсор (.png/.cur, 32×32)
                      </button>
                      {p.cursorUrl &&
                        btn("Системный курсор", <I.RotateCcw />, () =>
                          update({ cursorUrl: "" }),
                        )}
                    </div>
                    {check("Неоновый шлейф за курсором", "trailOn")}
                    <small>
                      Шлейф и частицы работают только на стартовой
                      странице и полностью останавливаются на сайтах.
                    </small>
                    <button
                      onClick={() =>
                        update({
                          typingSfxOn: false,
                          typingSfx: "",
                          typingVol: 70,
                          clickSfx: "",
                          newTabSfx: "",
                          closeTabSfx: "",
                          bgBlur: 0,
                          bgDim: 0,
                          fxOn: false,
                          fxPreset: "snow",
                          fxDensity: 50,
                          accent: "#b9a0ff",
                          radius: 11,
                          glassA: 100,
                          fontPreset: "system",
                          fontUrl: "",
                          clockOn: true,
                          clock24: true,
                          clockSec: false,
                          clockDate: true,
                          clockX: -1,
                          clockY: -1,
                          searchX: -1,
                          searchY: -1,
                          sitesX: -1,
                          sitesY: -1,
                          x: 10,
                          y: 20,
                          ramOn: false,
                          cursorUrl: "",
                          trailOn: false,
                        })
                      }
                    >
                      <I.RotateCcw /> Сбросить кастомизацию
                    </button>
                  </>
                )}
                {panel === 14 && (
                  <>
                    <strong>Настройки</strong>
                    <small>Выберите категорию:</small>
                    {(
                      [
                        ["Брендинг и внешний вид", 21, <I.Palette />],
                        ["Профиль пользователя", 18, <I.UserRound />],
                        ["Кастомизация (Персонализация)", 13, <I.Image />],
                        ["Вкладки и поведение", 22, <I.Settings />],
                        ["Конфиденциальность и сайты", 23, <I.Shield />],
                        ["Скачивания", 5, <I.Download />],
                      ] as const
                    ).map(([label, target, icon]) => (
                      <button
                        key={target}
                        className="cat-row"
                        onClick={() => open(target)}
                      >
                        {icon}
                        <span>{label}</span>
                        <I.ChevronRight />
                      </button>
                    ))}
                  </>
                )}
                {panel === 22 && (
                  <>
                    <strong>Вкладки и поведение</strong>
                    {check("Сохранять открытые вкладки при выходе", "saveTabs")}
                    <small>
                      Выключено — при следующем запуске откроется только
                      стартовая вкладка (Speed Dial).
                    </small>
                    {engine}
                    <label>
                      Выгружать вкладки через (мин)
                      <input
                        type="number"
                        min={1}
                        value={p.timer}
                        onChange={(e) =>
                          update({ timer: Math.max(1, +e.target.value) })
                        }
                      />
                    </label>
                    {check("Мгновенный переводчик страниц", "translate")}
                    <label>
                      Язык перевода
                      <select
                        value={p.translateLang}
                        onChange={(e) => update({ translateLang: e.target.value })}
                      >
                        <option value="ru">Русский</option>
                        <option value="en">Английский</option>
                        <option value="de">Немецкий</option>
                        <option value="fr">Французский</option>
                        <option value="es">Испанский</option>
                        <option value="it">Итальянский</option>
                        <option value="pt">Португальский</option>
                        <option value="pl">Польский</option>
                        <option value="uk">Украинский</option>
                        <option value="kk">Казахский</option>
                        <option value="zh-CN">Китайский</option>
                      </select>
                    </label>
                    <button
                      onClick={() =>
                        native
                          ? send("translate_current_tab", p.translateLang)
                          : info("Перевод доступен в настольном приложении")
                      }
                    >
                      <I.Languages /> Перевести текущую страницу
                    </button>
                    <small>
                      Если переводчик включён тумблером выше, страницы
                      переводятся автоматически при загрузке.
                    </small>
                  </>
                )}
                {panel === 23 && (
                  <>
                    <strong>Настройки сайтов и разрешения</strong>
                    <small>Глобально по умолчанию:</small>
                    {permRow("camera", "Камера", "global")}
                    {permRow("mic", "Микрофон", "global")}
                    {permRow("geo", "Геолокация", "global")}
                    {permRow("notifications", "Уведомления", "global")}
                    {permRow("popups", "Всплывающие окна", "global")}
                    {permRow("js", "JavaScript", "global")}
                    {url && (
                      <>
                        <small>Для текущего сайта ({host(url)}):</small>
                        {permRow("camera", "Камера", "site")}
                        {permRow("mic", "Микрофон", "site")}
                        {permRow("geo", "Геолокация", "site")}
                        {permRow("notifications", "Уведомления", "site")}
                        {permRow("popups", "Всплывающие окна", "site")}
                        {permRow("js", "JavaScript", "site")}
                      </>
                    )}
                    <strong>Сторонние файлы cookie</strong>
                    <select
                      value={p.cookies}
                      onChange={(e) => update({ cookies: e.target.value })}
                    >
                      <option value="allow">Разрешить все cookie</option>
                      <option value="block_incognito">
                        Блокировать сторонние в режиме инкогнито
                      </option>
                      <option value="block_all">
                        Блокировать все сторонние cookie
                      </option>
                    </select>
                    <small>
                      Сторонние cookie удаляются после загрузки страницы;
                      в инкогнито данные и так не сохраняются.
                    </small>
                  </>
                )}
                {panel === 21 && (
                  <>
                    <strong>Брендинг браузера</strong>
                    {field("Название браузера", "brand")}
                    <div className="row">
                      <button onClick={() => pick("logo")}>
                        {logo(p.logo)} Загрузить логотип
                      </button>
                      <button
                        disabled={!p.logo}
                        onClick={() => update({ logo: "" })}
                      >
                        <I.RotateCcw /> Сбросить логотип
                      </button>
                    </div>
                    {check("Светлая тема", "light")}
                    {check("Записывать историю", "record")}
                  </>
                )}
                {panel === 15 && (
                  <>
                    {logo(p.logo)}
                    <strong>{p.brand} 0.1.0</strong>Ctrl+T — новая вкладка
                    <br />
                    Ctrl+W — закрыть вкладку
                    <br />
                    Ctrl+Shift+T — восстановить
                    <br />
                    Ctrl+F — найти
                    <br />
                    F11 — полный экран
                    {!native && (
                      <a
                        href="./splashwave-source.zip"
                        download="splashwave-source.zip"
                        className="flex items-center gap-2 rounded-xl bg-violet-500/20 p-3 hover:bg-violet-500/30"
                      >
                        <I.Download />
                        Скачать исходники Rust и README
                      </a>
                    )}
                  </>
                )}
                {panel === 17 && (
                  <>
                    <input
                      autoFocus
                      placeholder="Название"
                      value={text}
                      onChange={(e) => input(e.target.value)}
                    />
                    <input
                      placeholder="Адрес сайта"
                      value={val}
                      onChange={(e) => value(e.target.value)}
                    />
                    <button
                      onClick={() => {
                        if (!text.trim() || !val.trim())
                          return info("Заполните оба поля");
                        update({
                          sites: [
                            ...p.sites.filter(([x]) => x !== text),
                            [text, val],
                          ],
                        });
                        open(-1);
                      }}
                    >
                      Сохранить
                    </button>
                    {p.sites.map(([s, l], i) => (
                      <div className="row" key={i}>
                        <button
                          onClick={() => {
                            input(s);
                            value(l);
                          }}
                        >
                          {s}
                        </button>
                        {btn("Удалить", <I.X />, () =>
                          update({ sites: p.sites.filter((_, j) => j !== i) }),
                        )}
                      </div>
                    ))}
                  </>
                )}
                {panel === 18 && (
                  <>
                    <div className="profile-head">
                      {avatarDraft ? (
                        <img className="profile-ava" src={avatarDraft} alt="" />
                      ) : (
                        <span className="profile-ava placeholder">
                          {priv ? <I.Glasses /> : <I.UserRound />}
                        </span>
                      )}
                      <strong>
                        {priv
                          ? "Инкогнито"
                          : profName.trim() || w.profile || "Локальный профиль"}
                      </strong>
                    </div>
                    <label>
                      Имя (никнейм)
                      <input
                        value={profName}
                        maxLength={40}
                        placeholder="Как к вам обращаться"
                        onChange={(e) => setProfName(e.target.value)}
                      />
                    </label>
                    <div className="row">
                      <button onClick={() => pick("avatar")}>
                        <I.Upload />
                        {avatarDraft ? "Сменить аватарку" : "Загрузить аватарку"}
                      </button>
                      {avatarDraft &&
                        btn("Убрать аватарку", <I.Trash2 />, () =>
                          setAvatarDraft(""),
                        )}
                    </div>
                    <small>
                      Аватарка .png, .jpg, .jpeg или .webp (до 4 МБ)
                      уменьшается до 256×256. Всё хранится только локально,
                      в SQLite, и не сбрасывается после перезапуска.
                    </small>
                    <button
                      onClick={() => {
                        update({
                          userName: profName.trim(),
                          avatar: avatarDraft,
                        });
                        info(
                          priv
                            ? "В режиме инкогнито профиль не сохраняется"
                            : "Профиль сохранён",
                        );
                        open(-1);
                      }}
                    >
                      <I.Check /> Сохранить
                    </button>
                    {native && (
                      <>
                        <small>Отдельные профили сайтов (окна):</small>
                        <input
                          placeholder="Имя профиля окна"
                          maxLength={40}
                          onChange={(e) => input(e.target.value)}
                        />
                        <button
                          onClick={() => {
                            if (text.trim()) {
                              send("window", text.trim());
                              open(-1);
                            }
                          }}
                        >
                          Создать или открыть профиль
                        </button>
                      </>
                    )}
                    <button onClick={() => action(2)}>{names[2]}</button>
                    <button onClick={() => open(14)}>Настройки профиля</button>
                    <button onClick={() => open(6)}>Хранилище паролей</button>
                  </>
                )}
                {panel === 19 && engine}
              </>
            )}
          </article>
        </div>
      )}
      {toast && <output>{toast}</output>}
    </div>
  );
}
