import Vault from "./Vault";
import { useEffect, useState, useRef, type ReactNode } from "react";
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
  native = !!w.orbitPost,
  priv = !!w.privateMode || (!native && location.hash === "#private");
const send = (cmd: string, data: any = null) => w.orbitPost?.(cmd, data);
const engines: Record<string, string> = {
  Google: "https://www.google.com/search?q=",
  Яндекс: "https://yandex.ru/search/?text=",
  DuckDuckGo: "https://duckduckgo.com/?q=",
  Bing: "https://www.bing.com/search?q=",
};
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
  "Новое окно инкогнито",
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
  "Звуки природы",
  "Профиль",
  "Поисковая система",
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
const fresh = () => ({
  id: Math.random().toString(36).slice(2),
  url: "",
  back: [] as string[],
  next: [] as string[],
});
type Tab = ReturnType<typeof fresh>;
const initial = {
  completed: {} as Record<string, string>,
  brand: "Orbit",
  engine: "Google",
  sites,
  history: [] as string[][],
  favorites: [] as string[],
  reading: [] as string[],
  logo: "",
  sound: "",
  png: "",
  x: 10,
  y: 20,
  video: "",
  rgb: false,
  speed: 5,
  light: false,
  bar: false,
  record: true,
  timer: 5,
  ai: "https://chatgpt.com",
  script: "",
  css: "",
  vault: "",
  tabs: [fresh()],
  active: 0,
};
function logo(src: string) {
  return src ? (
    <img className="logo" src={src} />
  ) : (
    <svg
      width="29"
      height="29"
      viewBox="0 0 32 32"
      fill="none"
      stroke="#b599ff"
    >
      <circle cx="16" cy="16" r="10" strokeWidth="4" />
      <ellipse
        cx="16"
        cy="16"
        rx="17"
        ry="5"
        transform="rotate(-37 16 16)"
        strokeWidth="2"
      />
    </svg>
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
export default function App() {
  const [p, set] = useState<typeof initial>(() => ({
      ...initial,
      ...(!priv &&
        (native ? w.initial : JSON.parse(localStorage.orbit || "{}"))),
    })),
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
    [music, sound] = useState(0),
    [closed, store] = useState<Tab[]>([]),
    [mini, minimize] = useState(false),
    [downloads, files] = useState<Record<string, string>>(p.completed),
    [period, range] = useState(0),
    [clear, select] = useState([true, false, false]),
    [awake, status] = useState<string[]>([]);
  const audio = useRef<HTMLAudioElement | null>(null),
    timer = useRef(0),
    bar = useRef<HTMLInputElement>(null),
    current = p.tabs[p.active],
    url = current.url,
    open = (i: number) => {
      input("");
      value("");
      show(i);
    };
  const info = (s: string) => {
    notify(s);
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => notify(""), 3200);
  };
  const desk = (action: string, data?: any) =>
    native
      ? send(action, data)
      : info("Доступно в настольном приложении Orbit");
  const toggle = (k: "favorites" | "reading", s: string) =>
    update({
      [k]: p[k].includes(s) ? p[k].filter((x) => x !== s) : [s, ...p[k]],
    });
  function tab(t = fresh()) {
    update({ tabs: [...p.tabs, t], active: p.tabs.length });
    open(-1);
  }
  function close(i: number) {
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
  function go(s: string, dir = 0) {
    s = s.trim();
    if (!s && !dir) return;
    let dest = !s
      ? ""
      : /^https?:\/\//i.test(s)
        ? s
        : /^(localhost|[^\s/]+\.[^\s/]+)(:\d+)?(\/.*)?$/.test(s)
          ? "https://" + s
          : engines[p.engine] + encodeURIComponent(s);
    if (dest) {
      try {
        dest = new URL(dest).href;
      } catch {
        return info("Проверьте адрес");
      }
    }
    open(-1);
    search("");
    const history =
      dest && !priv && p.record
        ? [[dest, String(Date.now())], ...p.history].slice(0, 1500)
        : p.history;
    if (!native && dest) {
      update({ history });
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
    update({ tabs: p.tabs.map((x) => (x === current ? t : x)), history });
  }
  function full() {
    if (native) send("full");
    else if (document.fullscreenElement) document.exitFullscreen();
    else
      document.documentElement
        .requestFullscreen()
        .catch(() => info("Полный экран запрещён в этом окне"));
  }
  function action(i: number) {
    if (!i) tab();
    else if (i < 3) {
      if (native) send("window", i === 2 ? true : w.profile);
      else
        window.open(
          location.href.split("#")[0] + (i === 2 ? "#private" : ""),
          "_blank",
          "noopener",
        );
      open(-1);
    } else if (i === 16) {
      if (native) send("exit");
      else minimize(true);
      open(-1);
    } else open(i);
  }
  function pick(k: "logo" | "png" | "sound") {
    if (native) return send("pick", k);
    const el = document.createElement("input");
    el.type = "file";
    el.accept =
      k === "sound" ? ".wav,.mp3,.ogg" : k === "logo" ? ".ico,.png" : ".png";
    el.onchange = () => {
      const f = el.files?.[0];
      if (!f) return;
      if (f.size > 3000000) return info("Выберите файл до 3 МБ");
      const r = new FileReader();
      r.onload = () => update({ [k]: r.result });
      r.readAsDataURL(f);
    };
    el.click();
  }
  useEffect(() => {
    const id = setInterval(() => time(new Date()), 1000);
    return () => clearInterval(id);
  }, []);
  useEffect(() => {
    document.title = p.brand + " — " + host(url);
    if (native) send("save", p);
    else if (!priv) {
      try {
        localStorage.orbit = JSON.stringify(p);
      } catch {
        info("Недостаточно места для сохранения");
      }
    }
  }, [p]);
  useEffect(() => {
    address(url);
    search("");
    scale(100);
  }, [current.id, url]);
  useEffect(() => {
    send("view", {
      id: current.id,
      url,
      ids: p.tabs.map((x) => x.id),
      hidden: panel !== -1,
      top: p.bar ? 126 : 92,
      timer: Math.ceil(p.timer),
      script: p.script,
      css: p.css,
      zoom,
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
    if (!music || url) return;
    const ctx = new AudioContext(),
      buf = ctx.createBuffer(1, ctx.sampleRate * 5, ctx.sampleRate),
      a = buf.getChannelData(0);
    for (let i = 0; i < a.length; i++) a[i] = Math.random() * 2 - 1;
    const source = ctx.createBufferSource(),
      gain = ctx.createGain(),
      filter = ctx.createBiquadFilter();
    filter.frequency.value = [0, 1600, 270, 600][music];
    source.buffer = buf;
    source.loop = true;
    source.connect(filter).connect(gain).connect(ctx.destination);
    source.start();
    gain.gain.value = 0.14;
    const id = setInterval(
      () =>
        gain.gain.setTargetAtTime(
          music === 1
            ? 0.14
            : 0.22 + 0.16 * Math.sin(Date.now() / (music === 2 ? 1800 : 900)),
          ctx.currentTime,
          0.2,
        ),
      150,
    );
    return () => {
      clearInterval(id);
      ctx.close();
    };
  }, [music, url]);
  useEffect(() => {
    w.eventOrbit = (k: string, d: any) => {
      if (k === "awake") status(d);
      else if (k === "vault") {
        pending.get(d[0])?.(d[1]);
        pending.delete(d[0]);
      } else if (k === "popup") tab({ ...fresh(), url: d });
      else if (k === "download") {
        files((old) => ({ ...old, [d[0]]: d[1] }));
        if (d[1] === "Готово")
          set((old) => ({
            ...old,
            completed: { ...old.completed, [d[0]]: d[1] },
          }));
      } else if (k === "location") {
        if (d[0] === current.id && url && url !== d[1]) go(d[1]);
        else if (d[0] !== current.id)
          update({
            tabs: p.tabs.map((t) => (t.id === d[0] ? { ...t, url: d[1] } : t)),
          });
      } else if (k === "info") info(d);
      else if (k === "key") key(d);
      else if (["logo", "png", "sound"].includes(k)) update({ [k]: d });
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
  const field = (label: string, k: "brand" | "video" | "ai") => (
    <label>
      {label}
      <input value={p[k]} onChange={(e) => update({ [k]: e.target.value })} />
    </label>
  );
  const check = (label: string, k: "rgb" | "bar" | "record" | "light") => (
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
  return (
    <div
      className={"app " + (p.light ? "light" : "")}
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
      <header>
        <div
          className="tabs"
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) send("drag");
          }}
          onDoubleClick={(e) => {
            if (e.target === e.currentTarget) send("max");
          }}
        >
          <button className="brand" onClick={() => open(15)}>
            {logo(p.logo)}
            {p.brand}
          </button>
          {p.tabs.map((t, i) => (
            <div
              key={t.id}
              className={"tab " + (i === p.active ? "active" : "")}
            >
              <button onClick={() => update({ active: i })}>
                {priv ? <I.Glasses /> : t.url ? <I.Globe /> : <I.LayoutGrid />}
                <span>{host(t.url)}</span>
              </button>
              {btn("Закрыть вкладку", <I.X />, () => close(i))}
            </div>
          ))}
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
          {btn("Обновить", <I.RotateCw />, () =>
            url ? send("reload") : location.reload(),
          )}
          {btn("Домой", <I.House />, () => (url ? go("", 2) : search("")))}
          <div className="address">
            {btn("Параметры сайта", <I.SlidersHorizontal />, () => open(14))}
            <input
              ref={bar}
              value={addr}
              onFocus={(e) => e.target.select()}
              onChange={(e) => address(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && go(addr)}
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
          {btn("Скачивания", <I.Download />, () => open(5))}
          {btn("Расширения", <I.Puzzle />, () => open(8))}
          <i />
          {btn(
            "Профиль",
            priv ? <I.Glasses /> : <I.UserRound />,
            () => open(19),
            "avatar",
          )}
          {btn("Меню", <I.Menu />, () => open(21))}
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
      <main>
        {!url && (
          <>
            {p.video &&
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
              ))}
            <section style={{ transform: `scale(${zoom / 100})` }}>
              <div className="clock">
                {now.toLocaleTimeString("ru", {
                  hour: "2-digit",
                  minute: "2-digit",
                })}
              </div>
              <div className="date">
                {now.toLocaleDateString("ru", {
                  weekday: "long",
                  month: "long",
                  day: "numeric",
                })}
              </div>
              <div
                className={"search " + (p.rgb ? "rgb" : "")}
                style={{ animationDuration: p.speed + "s" }}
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
                  () => open(20),
                )}
                <input
                  placeholder="Поиск в интернете"
                  value={query}
                  onKeyDown={(e) => e.key === "Enter" && go(query)}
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
              <div className="sites">
                {p.sites.map(([name, link], i) => (
                  <button
                    key={i}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      open(17);
                      input(name);
                      value(link);
                    }}
                    onClick={() => go(link)}
                  >
                    <b
                      className={
                        ["youtube.com", "web.telegram.org", "vk.com"].includes(
                          link,
                        )
                          ? "whiteback"
                          : ""
                      }
                    >
                      {brands[link] || name[0]}
                    </b>
                    {name}
                  </button>
                ))}
                <button onClick={() => open(17)}>
                  <b>
                    <I.Plus size={29} />
                  </b>
                  Добавить
                </button>
              </div>
            </section>
            {p.png && (
              <img
                draggable={false}
                className="sticker"
                src={p.png}
                style={{ left: p.x + "%", top: p.y + "%" }}
                onPointerDown={(e) =>
                  e.currentTarget.setPointerCapture(e.pointerId)
                }
                onPointerMove={(e) => {
                  if (e.currentTarget.hasPointerCapture(e.pointerId)) {
                    const rect =
                      e.currentTarget.parentElement!.getBoundingClientRect();
                    update({
                      x: Math.max(
                        4,
                        Math.min(96, (e.clientX / rect.width) * 100),
                      ),
                      y: Math.max(
                        6,
                        Math.min(
                          94,
                          ((e.clientY - rect.top) / rect.height) * 100,
                        ),
                      ),
                    });
                  }
                }}
              />
            )}
            <footer>
              <button onClick={() => open(18)}>
                <I.AudioLines />
                {["Звуки природы", "Дождь", "Ветер", "Прибой"][music]}
                <I.ChevronUp size={15} />
              </button>
              <button onClick={() => open(13)}>
                <I.SlidersHorizontal />
                Настроить
              </button>
            </footer>
          </>
        )}
      </main>
      {panel >= 0 && (
        <div
          className={"overlay " + (panel === 21 ? "menu" : "")}
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) open(-1);
          }}
        >
          <article>
            {panel === 21 ? (
              icons.map((Icon, i) => (
                <button key={i} onClick={() => action(i)}>
                  <Icon />
                  {names[i]}
                </button>
              ))
            ) : (
              <>
                <div className="row">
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
                    {!p.history.length && <small>История пуста</small>}
                    {p.history.map(([s, d], i) => {
                      const label =
                        new Date(+d).toLocaleString("ru") + " · " + s;
                      return (
                        label.toLowerCase().includes(text.toLowerCase()) && (
                          <button key={i} onClick={() => go(s)}>
                            {label}
                          </button>
                        )
                      );
                    })}
                  </>
                )}
                {panel === 5 && (
                  <>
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
                    {Object.entries(downloads).map(([s, d]) => (
                      <button key={s} onClick={() => send("pause", s)}>
                        {s} · {d}
                      </button>
                    ))}
                    <small>
                      {Object.keys(downloads).length
                        ? "Нажмите на активную загрузку для паузы или продолжения"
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
                          update({
                            history: p.history.filter(
                              ([, d]) =>
                                period &&
                                Date.now() - Number(d) > period * 3600000,
                            ),
                          });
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
                          : info("Сначала откройте страницу в Orbit")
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
                    {field("Видеофон · YouTube, MP4 или WebM", "video")}
                    {check("RGB-подсветка", "rgb")}
                    {p.rgb && (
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
                    )}
                    {(["sound", "png"] as const).map((k, i) => (
                      <div key={k} className="row">
                        <button onClick={() => pick(k)}>
                          <I.Upload />
                          {i ? "Добавить PNG-объект" : "Звук при наведении"}
                        </button>
                        {p[k] &&
                          btn("Убрать", <I.Trash2 />, () =>
                            update({ [k]: "" }),
                          )}
                      </div>
                    ))}
                    <button onClick={() => open(14)}>
                      Название, логотип и тема <I.ChevronRight />
                    </button>
                    <button onClick={() => open(-1)}>Готово</button>
                  </>
                )}
                {panel === 14 && (
                  <>
                    {field("Название браузера", "brand")}
                    <button onClick={() => pick("logo")}>
                      {logo(p.logo)} Загрузить логотип
                    </button>
                    {engine}
                    {check("Светлая тема", "light")}
                    {check("Записывать историю", "record")}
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
                    {field("Адрес ИИ-помощника", "ai")}
                    <button onClick={() => go(p.ai)}>Открыть помощника</button>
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
                        href="./orbit-source.zip"
                        download="orbit-source.zip"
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
                {panel === 18 &&
                  ["Выкл.", "Дождь", "Ветер", "Прибой"].map((s, i) => (
                    <button
                      key={s}
                      onClick={() => {
                        sound(i);
                        open(-1);
                      }}
                    >
                      {music === i ? <I.Check /> : <I.AudioLines />}
                      {s}
                    </button>
                  ))}
                {panel === 19 && (
                  <>
                    <strong>
                      {priv ? "Инкогнито" : w.profile || "Локальный профиль"}
                    </strong>
                    {native && (
                      <>
                        <input
                          placeholder="Имя локального профиля"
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
                {panel === 20 && engine}
              </>
            )}
          </article>
        </div>
      )}
      {toast && <output>{toast}</output>}
    </div>
  );
}
