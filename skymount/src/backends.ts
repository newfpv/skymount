// Описание хранилищ: какие поля показывать в панели подключения.

export type Field = {
  key: string;
  /** Подпись для сообщений об ошибках и подсказка в поле. */
  label: string;
  type: "text" | "password" | "number" | "select" | "checkbox";
  /** Строка формы, в которую попадает поле (подпись слева). */
  row: string;
  prefix?: string;
  width?: number;
  file?: boolean;
  def?: string;
  options?: [string, string][];
  required?: boolean;
  advanced?: boolean;
  help?: string;
};

export type Category = "personal" | "business" | "nas";

export type Backend = {
  id: string;
  /** Тип хранилища в rclone (если отличается от id). */
  rtype?: string;
  name: string;
  category: Category;
  glyph: Glyph;
  mark?: string;
  oauth?: boolean;
  fields: Field[];
  /** Подпись строки с папкой; если pathAfter задан — папка идёт второй строкой под ним. */
  pathLabel: string;
  pathAfter?: string;
  pathPlaceholder?: string;
  pathRequired?: boolean;
  uploadChunk?: boolean;
  /** Кнопка «Показать диски»: список дисков и общих папок компьютера по SMB. */
  shares?: boolean;
  /** Значения по умолчанию, которые не показываются в форме. */
  fixed?: Record<string, string>;
};

export type Glyph = "cloud" | "terminal" | "ftp" | "globe" | "bucket" | "nas" | "pc";

export const CATEGORIES: [Category, string][] = [
  ["personal", "Облака"],
  ["business", "Бизнес"],
  ["nas", "NAS и серверы"],
];

const client: Field[] = [
  { key: "client_id", label: "Client ID", type: "text", row: "Client ID", advanced: true, help: "Свой ключ приложения — убирает общий лимит запросов." },
  { key: "client_secret", label: "Client Secret", type: "password", row: "Client Secret", advanced: true },
];

const account = (userLabel = "логин", passLabel = "пароль", required = false): Field[] => [
  { key: "user", label: userLabel, type: "text", row: "Аккаунт", required },
  { key: "pass", label: passLabel, type: "password", row: "Аккаунт", required },
];

export const BACKENDS: Backend[] = [
  // ---------- облака ----------
  {
    id: "drive",
    name: "Google Drive",
    category: "personal",
    glyph: "cloud",
    mark: "G",
    oauth: true,
    uploadChunk: true,
    pathLabel: "Папка",
    pathPlaceholder: "Мой диск/папка",
    fields: [
      {
        key: "scope",
        label: "Доступ",
        type: "select",
        row: "Доступ",
        advanced: true,
        def: "drive",
        options: [
          ["drive", "Полный доступ"],
          ["drive.readonly", "Только чтение"],
          ["drive.file", "Только файлы, созданные этой программой"],
        ],
      },
      { key: "client_id", label: "Client ID", type: "text", row: "Client ID" },
      { key: "client_secret", label: "Client Secret", type: "password", row: "Client Secret" },
    ],
  },
  { id: "onedrive", name: "OneDrive", category: "personal", glyph: "cloud", mark: "O", oauth: true, pathLabel: "Папка", fields: client },
  { id: "dropbox", name: "Dropbox", category: "personal", glyph: "cloud", mark: "D", oauth: true, uploadChunk: true, pathLabel: "Папка", fields: client },
  { id: "yandex", name: "Yandex Disk", category: "personal", glyph: "cloud", mark: "Я", oauth: true, pathLabel: "Папка", fields: client },
  {
    id: "mailru",
    name: "Mail.ru Cloud",
    category: "personal",
    glyph: "cloud",
    mark: "@",
    pathLabel: "Папка",
    fields: [
      { key: "user", label: "почта", type: "text", row: "Аккаунт", required: true },
      {
        key: "pass",
        label: "пароль приложения",
        type: "password",
        row: "Аккаунт",
        required: true,
        help: "Пароль для внешних приложений из настроек безопасности Mail.ru.",
      },
    ],
  },
  { id: "mega", name: "MEGA", category: "personal", glyph: "cloud", mark: "M", pathLabel: "Папка", fields: account("почта", "пароль", true) },
  { id: "pcloud", name: "pCloud", category: "personal", glyph: "cloud", mark: "P", oauth: true, pathLabel: "Папка", fields: client },
  { id: "box", name: "Box", category: "personal", glyph: "cloud", mark: "B", oauth: true, pathLabel: "Папка", fields: client },

  // ---------- бизнес ----------
  {
    id: "s3",
    name: "Amazon S3",
    category: "business",
    glyph: "bucket",
    uploadChunk: true,
    pathLabel: "Бакет",
    pathPlaceholder: "bucket/папка",
    pathRequired: true,
    fields: [
      {
        key: "provider",
        label: "Провайдер",
        type: "select",
        row: "Провайдер",
        def: "AWS",
        options: [
          ["AWS", "Amazon S3"],
          ["Cloudflare", "Cloudflare R2"],
          ["Minio", "MinIO"],
          ["Wasabi", "Wasabi"],
          ["DigitalOcean", "DigitalOcean Spaces"],
          ["Other", "Другой S3"],
        ],
      },
      { key: "access_key_id", label: "Access Key ID", type: "text", row: "Ключи", required: true },
      { key: "secret_access_key", label: "Secret Access Key", type: "password", row: "Ключи", required: true },
      { key: "region", label: "регион", type: "text", row: "Регион", width: 0.6 },
      { key: "endpoint", label: "endpoint (для не-AWS)", type: "text", row: "Регион" },
    ],
  },
  {
    id: "sharepoint",
    rtype: "webdav",
    name: "SharePoint (WebDAV)",
    category: "business",
    glyph: "globe",
    pathLabel: "",
    pathAfter: "Адрес",
    pathPlaceholder: "путь",
    fixed: { vendor: "sharepoint" },
    fields: [
      { key: "url", label: "адрес", type: "text", row: "Адрес", required: true, prefix: "", def: "" },
      ...account(),
    ],
  },

  // ---------- NAS и серверы ----------
  {
    id: "windows",
    rtype: "smb",
    name: "Компьютер Windows",
    category: "nas",
    glyph: "pc",
    pathLabel: "Диск или папка",
    pathPlaceholder: "C$  или  общая папка",
    pathRequired: true,
    shares: true,
    fixed: { hide_special_share: "false" },
    fields: [
      { key: "host", label: "имя компьютера или IP", type: "text", row: "Компьютер", prefix: "\\\\", required: true },
      { key: "user", label: "пользователь или почта Microsoft", type: "text", row: "Аккаунт", required: true },
      { key: "pass", label: "пароль", type: "password", row: "Аккаунт", required: true },
      { key: "domain", label: "WORKGROUP", type: "text", row: "Домен", advanced: true },
    ],
  },
  {
    id: "webdav",
    name: "WebDAV",
    category: "nas",
    glyph: "globe",
    pathLabel: "",
    pathAfter: "Адрес",
    pathPlaceholder: "путь",
    fields: [
      { key: "url", label: "https://host.example.com/dav", type: "text", row: "Адрес", required: true },
      ...account(),
      {
        key: "vendor",
        label: "Сервер",
        type: "select",
        row: "Сервер",
        def: "other",
        options: [
          ["other", "Другой"],
          ["nextcloud", "Nextcloud"],
          ["owncloud", "ownCloud"],
          ["sharepoint", "SharePoint"],
          ["fastmail", "Fastmail"],
          ["rclone", "rclone"],
        ],
      },
      { key: "bearer_token", label: "токен", type: "password", row: "Токен", advanced: true },
    ],
  },
  {
    id: "sftp",
    name: "SFTP",
    category: "nas",
    glyph: "terminal",
    pathLabel: "",
    pathAfter: "Адрес",
    pathPlaceholder: "путь",
    fields: [
      { key: "host", label: "host.example.com", type: "text", row: "Адрес", prefix: "sftp://", required: true },
      { key: "port", label: "порт", type: "number", row: "Адрес", prefix: ":", width: 0.18, def: "22" },
      ...account(),
      { key: "key_file", label: "Выберите приватный ключ", type: "text", row: "Приватный ключ", file: true },
      { key: "key_file_pass", label: "пароль ключа", type: "password", row: "Пароль ключа", advanced: true },
    ],
  },
  {
    id: "ftp",
    name: "FTP",
    category: "nas",
    glyph: "ftp",
    pathLabel: "",
    pathAfter: "Адрес",
    pathPlaceholder: "путь",
    fields: [
      { key: "host", label: "host.example.com", type: "text", row: "Адрес", prefix: "ftp://", required: true },
      { key: "port", label: "порт", type: "number", row: "Адрес", prefix: ":", width: 0.18, def: "21" },
      ...account(),
      { key: "explicit_tls", label: "Явный TLS (FTPES)", type: "checkbox", row: "Шифрование" },
      { key: "tls", label: "Неявный TLS (FTPS)", type: "checkbox", row: "Шифрование" },
      { key: "no_check_certificate", label: "Не проверять сертификат", type: "checkbox", row: "Сертификат", advanced: true },
    ],
  },
  {
    id: "nextcloud",
    rtype: "webdav",
    name: "Nextcloud",
    category: "nas",
    glyph: "globe",
    pathLabel: "",
    pathAfter: "Адрес",
    pathPlaceholder: "путь",
    fixed: { vendor: "nextcloud" },
    fields: [
      { key: "url", label: "https://cloud.example.com/remote.php/dav/files/USER", type: "text", row: "Адрес", required: true },
      ...account(),
    ],
  },
  {
    id: "smb",
    name: "SMB / Samba",
    category: "nas",
    glyph: "nas",
    pathLabel: "",
    pathAfter: "Адрес",
    pathPlaceholder: "общая папка/путь",
    pathRequired: true,
    fields: [
      { key: "host", label: "nas.local", type: "text", row: "Адрес", prefix: "smb://", required: true },
      ...account(),
      { key: "domain", label: "WORKGROUP", type: "text", row: "Домен", advanced: true },
    ],
  },
];

export function rtypeOf(b: Backend): string {
  return b.rtype ?? b.id;
}

/** Описание хранилища по сохранённому диску. */
export function backendFor(rtype: string, params: Record<string, string> = {}): Backend {
  if (rtype === "smb" && params.hide_special_share === "false") return BACKENDS.find((b) => b.id === "windows")!;
  if (rtype === "webdav" && params.vendor === "nextcloud") return BACKENDS.find((b) => b.id === "nextcloud")!;
  if (rtype === "webdav" && params.vendor === "sharepoint") return BACKENDS.find((b) => b.id === "sharepoint")!;
  return (
    BACKENDS.find((b) => b.id === rtype) ?? {
      id: rtype,
      name: rtype,
      category: "nas",
      glyph: "cloud",
      fields: [],
      pathLabel: "Папка",
    }
  );
}

export type Perf = {
  transfers: number;
  read_streams: number;
  read_chunk_mb: number;
  upload_chunk_mb: number;
  cache_mode: string;
  cache_max_gb: number;
  disable_http2: boolean;
  bwlimit: string;
  limit_down_mb: number;
  limit_up_mb: number;
};

export const PRESETS: { id: string; name: string; hint: string; perf: Partial<Perf> }[] = [
  {
    id: "std",
    name: "Обычный",
    hint: "4 файла параллельно, файл читается одним потоком",
    perf: { transfers: 4, read_streams: 0, read_chunk_mb: 32, upload_chunk_mb: 16, disable_http2: false },
  },
  {
    id: "multiwan",
    name: "Мультиван",
    hint: "16 файлов отправляются сразу, файл качается в 16 соединений — нагрузка расходится по всем линиям роутера",
    perf: { transfers: 16, read_streams: 16, read_chunk_mb: 32, upload_chunk_mb: 32, disable_http2: true },
  },
  {
    id: "max",
    name: "Максимум",
    hint: "32 файла сразу и 32 соединения на файл — для гигабитных и широких мультиван-каналов, больше памяти",
    perf: { transfers: 32, read_streams: 32, read_chunk_mb: 32, upload_chunk_mb: 32, disable_http2: true },
  },
];

// ---------- иконки (свои, монохромные) ----------

const glyphs: Record<Glyph, string> = {
  cloud: `<path d="M14 36h22a8 8 0 0 0 1.2-15.9A12 12 0 0 0 14.3 17 9 9 0 0 0 14 36z"/>`,
  terminal: `<rect x="7" y="10" width="34" height="28" rx="3"/><path d="M14 20l6 5-6 5M23 31h10"/>`,
  ftp: `<path d="M7 15v21h34V18H22l-4-3z"/><path d="M24 33v-11M19 26l5-5 5 5"/>`,
  globe: `<circle cx="24" cy="24" r="15"/><path d="M9 24h30M24 9c-5 5-5 25 0 30M24 9c5 5 5 25 0 30"/>`,
  bucket: `<ellipse cx="24" cy="14" rx="14" ry="5"/><path d="M10 14l3 21c.5 3 5.5 5 11 5s10.5-2 11-5l3-21"/>`,
  pc: `<rect x="7" y="9" width="34" height="23" rx="2"/><path d="M18 39h12M24 32v7"/>`,
  nas: `<rect x="9" y="8" width="30" height="32" rx="3"/><path d="M9 20h30M9 30h30"/><circle cx="33" cy="14" r="1.2"/><circle cx="33" cy="25" r="1.2"/><circle cx="33" cy="35" r="1.2"/>`,
};

export function glyphSvg(b: Backend, size = 48): string {
  const mark = b.mark
    ? `<text x="24" y="31.5" text-anchor="middle" font-size="11" font-weight="700" font-family="Segoe UI, sans-serif" fill="currentColor" stroke="none">${b.mark}</text>`
    : "";
  return `<svg viewBox="0 0 48 48" width="${size}" height="${size}" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round">${glyphs[b.glyph]}${mark}</svg>`;
}
