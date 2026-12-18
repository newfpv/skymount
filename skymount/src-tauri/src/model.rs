use serde::{Deserialize, Serialize};

/// Настройки скорости и кеша для одного диска.
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Perf {
    /// Сколько файлов загружается/качается параллельно (--transfers).
    pub transfers: u32,
    /// Сколько параллельных потоков читает ОДИН файл (--vfs-read-chunk-streams).
    pub read_streams: u32,
    /// Размер куска, который читает каждый поток, МБ.
    pub read_chunk_mb: u32,
    /// Размер куска при загрузке (Google Drive, Dropbox, S3), МБ.
    pub upload_chunk_mb: u32,
    /// off | minimal | writes | full
    pub cache_mode: String,
    /// Лимит кеша, ГБ. 0 — без лимита.
    pub cache_max_gb: u32,
    /// Отключить HTTP/2: каждый поток идёт отдельным TCP-соединением,
    /// чтобы мультиван-роутер мог разложить их по разным каналам.
    pub disable_http2: bool,
    /// Ограничение скорости в формате rclone (например "10M"), пусто — без ограничения.
    pub bwlimit: String,
    /// Ограничение скачивания (приём), МБ/с. 0 — без ограничения.
    pub limit_down_mb: u32,
    /// Ограничение загрузки (отдача), МБ/с. 0 — без ограничения.
    pub limit_up_mb: u32,
}

impl Default for Perf {
    fn default() -> Self {
        Self {
            transfers: 16,
            read_streams: 16,
            read_chunk_mb: 32,
            upload_chunk_mb: 32,
            cache_mode: "full".into(),
            cache_max_gb: 20,
            disable_http2: true,
            bwlimit: String::new(),
            limit_down_mb: 0,
            limit_up_mb: 0,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
#[serde(default)]
pub struct Drive {
    pub id: String,
    pub name: String,
    /// Тип хранилища в терминах rclone: drive, sftp, ftp, webdav, s3, ...
    pub backend: String,
    /// Вид хранилища в интерфейсе (например nextcloud — это webdav). Пусто — как backend.
    pub ui: String,
    /// Папка внутри хранилища ("" — корень; для S3 — имя бакета).
    pub remote_path: String,
    /// Буква диска, например "G:".
    pub letter: String,
    pub auto_mount: bool,
    pub read_only: bool,
    pub network_mode: bool,
    /// HTTP(S)-прокси для этого диска, например "http://127.0.0.1:8080". Пусто — без прокси.
    pub proxy: String,
    /// Что показывать справа в строке: почта аккаунта или user@host.
    pub account: String,
    pub perf: Perf,
}

impl Drive {
    pub fn remote_name(&self) -> String {
        format!("sm_{}", self.id)
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Settings {
    pub autostart: bool,
    pub start_minimized: bool,
    pub close_to_tray: bool,
    /// Папка кэша; пусто — стандартная (%LOCALAPPDATA%\app.skymount.desktop\cache).
    pub cache_dir: String,
    /// Автозапуск уже включали по умолчанию (чтобы не включать его заново, если выключили).
    pub autostart_init: bool,
    /// Папку кэша уже выбирали автоматически.
    pub cache_auto: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { autostart: true, start_minimized: false, close_to_tray: true, cache_dir: String::new(), autostart_init: false, cache_auto: false }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
#[serde(default)]
pub struct Store {
    pub drives: Vec<Drive>,
    pub settings: Settings,
    /// Последний введённый ключ приложения (client_id / client_secret) для
    /// каждого облака — подставляется в новые диски того же облака.
    pub app_keys: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
}

/// Состояние подключения диска для интерфейса.
#[derive(Clone, Serialize, Debug)]
#[serde(tag = "state", content = "message", rename_all = "lowercase")]
pub enum Status {
    Unmounted,
    Mounting,
    Mounted,
    Unmounting,
    Error(String),
}

pub const OAUTH_BACKENDS: &[&str] = &["drive", "onedrive", "dropbox", "yandex", "pcloud", "box"];

pub fn is_oauth(backend: &str) -> bool {
    OAUTH_BACKENDS.contains(&backend)
}
