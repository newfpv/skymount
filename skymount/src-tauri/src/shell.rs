//! Встраивание в Проводник: пункт «Вставить в облако (SkyMount)» в контекстном
//! меню папок и ярлык «SkyMount (в облако)» в меню «Отправить».

const VERB: &str = "SkyMountPaste";
const VERB_TITLE: &str = "Вставить в облако (SkyMount)";
const SENDTO_NAME: &str = "SkyMount (в облако).lnk";

/// Места меню: фон открытой папки, сама папка, значок диска.
const ROOTS: [(&str, &str); 3] = [
    ("Software\\Classes\\Directory\\Background\\shell", "%V"),
    ("Software\\Classes\\Directory\\shell", "%1"),
    ("Software\\Classes\\Drive\\shell", "%1"),
];

#[cfg(windows)]
#[allow(dead_code)]
pub fn install() {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let Ok(exe) = std::env::current_exe() else { return };
    let exe = exe.display().to_string();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    for (root, arg) in ROOTS {
        if let Ok((key, _)) = hkcu.create_subkey(format!("{root}\\{VERB}")) {
            let _ = key.set_value("", &VERB_TITLE);
            let _ = key.set_value("Icon", &format!("\"{exe}\",0"));
            if let Ok((cmd, _)) = key.create_subkey("command") {
                let _ = cmd.set_value("", &format!("\"{exe}\" --paste \"{arg}\""));
            }
        }
    }
    sendto_shortcut(&exe);
}

#[cfg(windows)]
fn sendto_shortcut(exe: &str) {
    let Ok(appdata) = std::env::var("APPDATA") else { return };
    let lnk = std::path::Path::new(&appdata).join("Microsoft\\Windows\\SendTo").join(SENDTO_NAME);
    if lnk.exists() {
        return;
    }
    let q = |s: &str| s.replace('\'', "''");
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $s.TargetPath='{}'; $s.Arguments='--send'; $s.IconLocation='{},0'; $s.Description='Отправить в облако через SkyMount'; $s.Save()",
        q(&lnk.to_string_lossy()),
        q(exe),
        q(exe)
    );
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    crate::rclone::hide_window(&mut cmd);
    let _ = cmd.status();
}

#[cfg(not(windows))]
pub fn install() {}

/// Файлы и папки, скопированные в буфер обмена (Ctrl+C в Проводнике).
#[cfg(windows)]
pub fn clipboard_files() -> Result<Vec<String>, String> {
    use clipboard_win::{formats, get_clipboard};
    let files: Vec<String> = get_clipboard(formats::FileList).map_err(|_| {
        "В буфере обмена нет файлов. Выделите файлы или папки, нажмите Ctrl+C и повторите.".to_string()
    })?;
    if files.is_empty() {
        return Err("В буфере обмена нет файлов. Выделите файлы или папки, нажмите Ctrl+C и повторите.".into());
    }
    Ok(files)
}

#[cfg(not(windows))]
pub fn clipboard_files() -> Result<Vec<String>, String> {
    Err("Не поддерживается".into())
}
