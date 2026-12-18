use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use base64::Engine;
use serde_json::Value;

use crate::model::Drive;

pub const RC_USER: &str = "skymount";

#[cfg(windows)]
pub fn hide_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub fn hide_window(_cmd: &mut Command) {}

#[derive(Clone)]
pub struct Rclone {
    pub exe: PathBuf,
    pub config: PathBuf,
}

impl Rclone {
    pub fn found(&self) -> bool {
        self.exe.is_file()
    }

    /// Команда rclone с нашим конфигом и без окна консоли.
    pub fn cmd(&self) -> Command {
        let mut c = Command::new(&self.exe);
        c.arg("--config").arg(&self.config);
        c.stdin(Stdio::null());
        hide_window(&mut c);
        c
    }

    pub fn run(&self, args: &[String]) -> Result<String, String> {
        let out = self
            .cmd()
            .args(args)
            .output()
            .map_err(|e| format!("Не удалось запустить rclone: {e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            let err = String::from_utf8_lossy(&out.stderr);
            Err(clean_error(&err))
        }
    }

    /// Пароль в виде, в котором rclone хранит его в конфиге (через stdin, чтобы
    /// он не светился в командной строке).
    pub fn obscure(&self, plain: &str) -> Result<String, String> {
        use std::io::Write;
        let mut c = self.cmd();
        c.args(["obscure", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = c.spawn().map_err(|e| format!("Не удалось запустить rclone: {e}"))?;
        if let Some(mut si) = child.stdin.take() {
            let _ = si.write_all(plain.as_bytes());
        }
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(clean_error(&String::from_utf8_lossy(&out.stderr)));
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    /// Общие папки и диски (C$, D$…) компьютера по SMB.
    pub fn smb_shares(&self, host: &str, user: &str, pass_obscured: &str, domain: &str) -> Result<Vec<String>, String> {
        let mut c = self.cmd();
        c.args(["lsjson", ":smb:", "--dirs-only", "--contimeout", "5s", "--timeout", "15s", "--low-level-retries", "1", "--retries", "1"])
            .env("RCLONE_SMB_HOST", host)
            .env("RCLONE_SMB_USER", user)
            .env("RCLONE_SMB_PASS", pass_obscured)
            .env("RCLONE_SMB_HIDE_SPECIAL_SHARE", "false");
        if !domain.is_empty() {
            c.env("RCLONE_SMB_DOMAIN", domain);
        }
        let out = c.output().map_err(|e| format!("Не удалось запустить rclone: {e}"))?;
        if !out.status.success() {
            let err = clean_error(&String::from_utf8_lossy(&out.stderr));
            let low = err.to_lowercase();
            return Err(if low.contains("logon failure") || low.contains("logon is invalid") || low.contains("bad username") {
                "Неверное имя пользователя или пароль. Для учётной записи Microsoft — почта и пароль от неё (не PIN-код).".into()
            } else if low.contains("timeout") || low.contains("no such host") || low.contains("refused") || low.contains("unreachable") {
                format!("Компьютер «{host}» не отвечает. Проверьте имя или IP, что он включён и что на нём включён общий доступ к файлам (Параметры → Сеть → Дополнительно → Общий доступ: сеть — «Частная»).")
            } else {
                err
            });
        }
        let v: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
        let mut names: Vec<String> = v
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x["Name"].as_str().map(String::from))
            // Служебные ресурсы Windows (ADMIN$, IPC$, print$) не нужны; диски C$, D$ — нужны.
            .filter(|n| !n.ends_with('$') || (n.len() == 2 && n.as_bytes()[0].is_ascii_alphabetic()))
            .collect();
        names.sort_by_key(|n| (!n.ends_with('$'), n.to_lowercase()));
        Ok(names)
    }

    pub fn version(&self) -> String {
        self.run(&["version".into()])
            .ok()
            .and_then(|s| s.lines().next().map(|l| l.trim().to_string()))
            .unwrap_or_default()
    }

    /// Все удалённые хранилища из конфига (пароли в обфусцированном виде).
    pub fn dump(&self) -> Result<BTreeMap<String, BTreeMap<String, String>>, String> {
        let s = self.run(&["config".into(), "dump".into()])?;
        serde_json::from_str(&s).map_err(|e| format!("Не удалось прочитать конфиг rclone: {e}"))
    }

    pub fn delete_remote(&self, name: &str) -> Result<(), String> {
        self.run(&["config".into(), "delete".into(), name.into()]).map(|_| ())
    }
}

/// Аргументы `rclone config create/update` в виде key=value, без пустых значений.
pub fn kv_args(params: &BTreeMap<String, String>) -> Vec<String> {
    params
        .iter()
        .filter(|(k, v)| !k.is_empty() && !v.trim().is_empty())
        .map(|(k, v)| format!("{k}={}", v.trim()))
        .collect()
}

/// Из вывода rclone оставляем строки с ошибками, без меток времени.
pub fn clean_error(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.contains("symlinks not supported") && !l.contains("service rclone has been started"))
        .collect();
    let errs: Vec<String> = lines
        .iter()
        .filter(|l| l.contains("ERROR") || l.contains("CRITICAL") || l.contains("Fatal") || l.starts_with("Error"))
        .map(|l| strip_log_prefix(l))
        .collect();
    let pick = if errs.is_empty() {
        lines.iter().rev().take(3).rev().map(|l| strip_log_prefix(l)).collect::<Vec<_>>()
    } else {
        errs.into_iter().rev().take(3).rev().collect()
    };
    let s = pick.join("\n");
    if s.is_empty() { "rclone завершился с ошибкой".into() } else { s }
}

fn strip_log_prefix(line: &str) -> String {
    // "2026/12/01 10:00:00 ERROR : ..." -> "ERROR : ..."
    let mut parts = line.splitn(3, ' ');
    let (a, b, rest) = (parts.next(), parts.next(), parts.next());
    let s = match (a, b, rest) {
        (Some(d), Some(t), Some(rest)) if d.len() == 10 && d.contains('/') && t.contains(':') => rest,
        _ => line,
    };
    // "ERROR : webdav root '': ..." -> "webdav root '': ..."
    let mut s = s;
    for p in ["ERROR : ", "CRITICAL: ", "NOTICE: ", "INFO  : "] {
        if let Some(r) = s.strip_prefix(p) {
            s = r;
            break;
        }
    }
    // "Failed to create file system for "sm_x:": NewFs: couldn't connect ..." -> "couldn't connect ..."
    if let Some(r) = s.strip_prefix("Failed to create file system for \"") {
        if let Some(pos) = r.find("\": ") {
            s = &r[pos + 3..];
        }
    }
    s.strip_prefix("NewFs: ").unwrap_or(s).to_string()
}

/// Хвост лог-файла.
pub fn tail(path: &Path, n: usize) -> String {
    let data = std::fs::read(path).unwrap_or_default();
    let text = String::from_utf8_lossy(&data);
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(n);
    lines[start..].join("\n")
}

pub fn last_error_in_log(path: &Path) -> String {
    clean_error(&tail(path, 60))
}

/// Аргументы `rclone mount` для диска.
pub fn mount_args(d: &Drive, cache_dir: &Path, log: &Path, port: u16, pass: &str) -> Vec<String> {
    let p = &d.perf;
    let mut a: Vec<String> = vec![
        "mount".into(),
        format!("{}:{}", d.remote_name(), d.remote_path.trim_matches('/')),
        d.letter.clone(),
        "--no-console".into(),
        "--cache-dir".into(),
        cache_dir.to_string_lossy().into_owned(),
        "--log-file".into(),
        log.to_string_lossy().into_owned(),
        "--log-level".into(),
        "INFO".into(),
        "--stats".into(),
        "0".into(),
        "--rc".into(),
        "--rc-addr".into(),
        format!("127.0.0.1:{port}"),
        "--rc-user".into(),
        RC_USER.into(),
        "--rc-pass".into(),
        pass.into(),
        "--vfs-cache-mode".into(),
        p.cache_mode.clone(),
        "--transfers".into(),
        p.transfers.max(1).to_string(),
        "--checkers".into(),
        (p.transfers.max(1) * 2).to_string(),
    ];

    // Зависшее соединение на медленной линии не должно стопорить весь файл:
    // через 30 с тишины rclone рвёт его и перезапрашивает кусок.
    a.extend(["--contimeout".into(), "15s".into(), "--timeout".into(), "30s".into()]);

    if p.read_streams > 0 {
        a.push("--vfs-read-chunk-streams".into());
        a.push(p.read_streams.to_string());
        // Каждый поток держит свой кусок в памяти; ограничиваем общий объём,
        // чтобы открытие многих файлов (миниатюры в Проводнике) не съело ОЗУ.
        a.push("--max-buffer-memory".into());
        a.push("2G".into());
    }
    a.push("--vfs-read-chunk-size".into());
    a.push(format!("{}M", p.read_chunk_mb.max(1)));

    if p.cache_mode == "full" {
        a.push("--vfs-cache-max-age".into());
        a.push("24h".into());
        // Скачивание при копировании с диска: держим запас впереди читающего,
        // иначе rclone качает рывками (окно потоков × кусок, потом ждёт) и
        // большой файл идёт вдвое медленнее канала.
        a.push("--vfs-read-ahead".into());
        a.push("1G".into());
    }
    if p.cache_mode == "full" || p.cache_mode == "writes" {
        // Своя сборка rclone: пока в отправке N файлов, запись плавно
        // притормаживается — Проводник показывает реальную скорость, а в облако
        // уходят N файлов сразу. Отправка начинается сразу после закрытия файла.
        a.push("--vfs-write-backlog".into());
        a.push(p.transfers.max(1).to_string());
        a.push("--vfs-write-back".into());
        a.push("0.5s".into());
    }
    if p.cache_max_gb > 0 && p.cache_mode != "off" {
        a.push("--vfs-cache-max-size".into());
        a.push(format!("{}G", p.cache_max_gb));
    }
    if p.disable_http2 {
        a.push("--disable-http2".into());
    }
    if p.limit_up_mb > 0 || p.limit_down_mb > 0 {
        // Формат rclone: "отдача:приём"
        let side = |v: u32| if v > 0 { format!("{v}M") } else { "off".to_string() };
        a.push("--bwlimit".into());
        a.push(format!("{}:{}", side(p.limit_up_mb), side(p.limit_down_mb)));
    } else if !p.bwlimit.trim().is_empty() {
        a.push("--bwlimit".into());
        a.push(p.bwlimit.trim().into());
    }
    if d.read_only {
        a.push("--read-only".into());
    }
    // Проводник и программы видят обычную NTFS, а не «FUSE-rclone».
    a.push("--fuse-flag".into());
    a.push("--ExactFileSystemName=NTFS".into());

    let label = if d.name.trim().is_empty() { d.backend.clone() } else { d.name.trim().to_string() };
    if d.network_mode {
        let share: String = label
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        a.push("--network-mode".into());
        a.push("--volname".into());
        a.push(format!("\\\\SkyMount\\{share}"));
    } else {
        a.push("--volname".into());
        a.push(label);
    }

    let up = p.upload_chunk_mb.max(1);
    match d.backend.as_str() {
        "drive" => {
            // Google Drive принимает куски кратные 256К; мегабайты подходят.
            a.push("--drive-chunk-size".into());
            a.push(format!("{up}M"));
        }
        "dropbox" => {
            a.push("--dropbox-chunk-size".into());
            a.push(format!("{}M", up.min(150)));
        }
        "s3" => {
            // S3 умеет грузить один файл в несколько потоков (multipart).
            a.push("--s3-chunk-size".into());
            a.push(format!("{}M", up.max(5)));
            a.push("--s3-upload-concurrency".into());
            a.push(p.read_streams.max(1).to_string());
        }
        _ => {}
    }
    a
}

/// Вызов rc API запущенного процесса rclone.
pub fn rc(port: u16, pass: &str, method: &str, body: Value, timeout: Duration) -> Result<Value, String> {
    let auth = base64::engine::general_purpose::STANDARD.encode(format!("{RC_USER}:{pass}"));
    let resp = ureq::post(&format!("http://127.0.0.1:{port}/{method}"))
        .timeout(timeout)
        .set("Authorization", &format!("Basic {auth}"))
        .send_json(body)
        .map_err(|e| e.to_string())?;
    resp.into_json::<Value>().map_err(|e| e.to_string())
}

pub fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .ok()
        .and_then(|l| l.local_addr().ok())
        .map(|a| a.port())
        .unwrap_or(53990)
}
