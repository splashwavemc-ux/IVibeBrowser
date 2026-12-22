import { useState } from "react";
import { KeyRound, Lock, Trash2 } from "lucide-react";

type RecordData = {
  origin: string;
  username: string;
  password: string;
  name: string;
  email: string;
  street: string;
  city: string;
  postal: string;
  card: string;
  expires: string;
};
const empty: RecordData = {
  origin: "",
  username: "",
  password: "",
  name: "",
  email: "",
  street: "",
  city: "",
  postal: "",
  card: "",
  expires: "",
};
const labels: Record<keyof RecordData, string> = {
  origin: "Адрес сайта HTTPS",
  username: "Логин",
  password: "Пароль",
  name: "Имя и фамилия",
  email: "Почта",
  street: "Улица и дом",
  city: "Город",
  postal: "Индекс",
  card: "Номер карты",
  expires: "Срок действия ММ/ГГ",
};
interface Props {
  cipher: string;
  url: string;
  crypt: (key: string, data: string, lock: boolean) => Promise<string>;
  persist: (s: string) => void;
  fill: (record: RecordData) => void;
  // Необязательно: App кэширует мастер-ключ после разблокировки,
  // чтобы карточка «Сохранить пароль?» могла шифровать без повторного ввода.
  onKey?: (key: string) => void;
}
export default function Vault({ cipher, url, crypt, persist, fill, onKey }: Props) {
  const [key, master] = useState(""),
    [records, set] = useState<RecordData[] | null>(null),
    [error, warn] = useState(""),
    [draft, edit] = useState<RecordData | null>(null),
    [busy, wait] = useState(false);
  async function open() {
    if (key.length < 10) return warn("Нужно не менее 10 символов");
    wait(true);
    try {
      set(cipher ? JSON.parse(await crypt(key, cipher, false)) : []);
      onKey?.(key);
      warn("");
    } catch {
      warn("Не удалось открыть хранилище");
    } finally {
      wait(false);
    }
  }
  async function save(entries: RecordData[]) {
    wait(true);
    try {
      const s = await crypt(key, JSON.stringify(entries), true);
      persist(s);
      set(entries);
      edit(null);
      warn("");
    } catch {
      warn("Ошибка шифрования");
    } finally {
      wait(false);
    }
  }
  function add() {
    if (!draft) return;
    try {
      const u = new URL(draft.origin);
      if (u.protocol !== "https:") throw Error();
      save([...(records || []), { ...draft, origin: u.origin }]);
    } catch {
      warn("Укажите полный адрес https://…");
    }
  }
  return (
    <>
      {error && <small role="alert">{error}</small>}
      {!records ? (
        <>
          <small>
            Локальное хранилище AES-GCM. Если вы потеряете мастер-пароль,
            восстановить записи не получится.
          </small>
          <input
            type="password"
            autoComplete="off"
            placeholder="Мастер-пароль"
            value={key}
            onChange={(e) => master(e.target.value)}
            onKeyDown={(e) => {
              if (!busy && e.key === "Enter") open();
            }}
          />
          <button disabled={busy} onClick={open}>
            <KeyRound />
            {cipher ? "Открыть" : "Создать хранилище"}
          </button>
        </>
      ) : draft ? (
        <>
          {(Object.keys(labels) as (keyof RecordData)[]).map((k) => (
            <input
              key={k}
              aria-label={labels[k]}
              placeholder={labels[k]}
              type={["password", "card"].includes(k) ? "password" : "text"}
              autoComplete="off"
              value={draft[k]}
              onChange={(e) => edit({ ...draft, [k]: e.target.value })}
            />
          ))}
          <button disabled={busy} onClick={add}>
            Зашифровать и сохранить
          </button>
          <button onClick={() => edit(null)}>Отмена</button>
        </>
      ) : (
        <>
          <small>
            Заполнение доступно в настольном приложении только для открытого
            HTTPS-сайта с совпадающим адресом. Проверьте сайт перед передачей
            данных.
          </small>
          {records.map((entry, i) => (
            <div key={i}>
              <strong>{entry.origin}</strong>
              <div className="row">
                <button disabled={busy} onClick={() => fill(entry)}>
                  Заполнить · {entry.username || entry.name || "Форма"}
                </button>
                <button
                  disabled={busy}
                  aria-label="Удалить запись"
                  onClick={() => save(records.filter((_, j) => i !== j))}
                >
                  <Trash2 />
                </button>
              </div>
            </div>
          ))}
          <button
            onClick={() =>
              edit({
                ...empty,
                origin: url.startsWith("https:") ? new URL(url).origin : "",
              })
            }
          >
            Добавить запись
          </button>
          <button
            onClick={() => {
              set(null);
              master("");
              onKey?.("");
            }}
          >
            <Lock />
            Заблокировать
          </button>
        </>
      )}
    </>
  );
}
