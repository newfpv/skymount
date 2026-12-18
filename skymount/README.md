# Сборка SkyMount для Windows x64

[Описание проекта](../README.md) · [Готовый установщик](https://github.com/newfpv/skymount/releases/latest) · [Изменения в rclone](rclone-patch/README.md)

## Инструменты

- Git и Node.js x64 с npm. Для Vite подходят версии Node.js 20.19+ в ветке 20 или 22.12 и новее.
- [Rust с MSVC](https://rustup.rs/) для `x86_64-pc-windows-msvc`, Visual Studio Build Tools с компонентами C++ и Windows SDK. Подробности есть в [инструкции Tauri для Windows](https://v2.tauri.app/start/prerequisites/#windows).
- [Go](https://go.dev/dl/) версии 1.26 или новее для сборки rclone.
- Для запуска приложения нужны WebView2 и WinFsp. Установщик SkyMount проверяет их наличие. При запуске из исходников установите недостающие компоненты отдельно.

## С чистой копии репозитория

Выполните в PowerShell. Команды `npm.cmd` работают и при ограничении на запуск сценариев PowerShell.

```powershell
git clone https://github.com/newfpv/skymount.git
Set-Location skymount\skymount
npm.cmd ci
npm.cmd run prepare:bin
npm.cmd run tauri build
```

Первая папка — корень репозитория, вторая содержит настольное приложение. В корне также лежат файлы сайта GitHub Pages.

Установщик появится в `src-tauri\target\release\bundle\nsis\`. Для сборки требуется доступ к реестрам npm, Cargo, Go и к GitHub.

### Что делает prepare:bin

[Сценарий подготовки](scripts/prepare.mjs) сверяет SHA-256 установщика [WinFsp 2.2.26323](https://github.com/winfsp/winfsp/releases/tag/v2.2), скачивает исходники [rclone v1.76.0](https://github.com/rclone/rclone/tree/v1.76.0) и проверяет идентификатор коммита. Затем применяет [патч SkyMount](rclone-patch/skymount-rclone.patch) и собирает rclone с поддержкой `cmount`. Результат — `src-tauri/bin/winfsp.msi` и `src-tauri/bin/rclone.exe`. Сценарий только подготавливает файлы для сборки. Он не устанавливает драйвер и не подключает диски.

Запустите команду повторно после изменения патча. Готовый rclone с сайта проекта не поддерживает параметры, необходимые SkyMount при записи через кэш.

## Разработка и проверка

Запускайте команды из каталога приложения после установки зависимостей.

| Команда | Назначение |
| --- | --- |
| `npm.cmd run build` | Проверить типы TypeScript и собрать интерфейс |
| `npm.cmd run prepare:bin -- --test` | Заново собрать rclone и проверить параллельное чтение, VFS, кэш и очередь записи |
| `cargo check --locked --manifest-path src-tauri/Cargo.toml` | Проверить часть на Rust по зафиксированному набору зависимостей |
| `npm.cmd run tauri dev` | Запустить приложение с обновлением интерфейса при изменении файлов |
| `npm.cmd run tauri build -- --ci --bundles nsis` | Собрать релизный установщик без интерактивных запросов |

Отладочная и установленная версии используют один идентификатор приложения и один каталог настроек. Для экспериментов с подключениями используйте отдельный профиль Windows или виртуальную машину.

При сборке для распространения можно убрать путь к домашнему каталогу из сообщений Rust. Выполняйте следующие команды в отдельном сеансе PowerShell.

```powershell
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=/build/home"
npm.cmd run tauri build -- --ci --bundles nsis
```

## Структура приложения

| Путь | Назначение |
| --- | --- |
| [src/main.ts](src/main.ts) и [src/backends.ts](src/backends.ts) | Список дисков, формы подключения, параметры хранилищ и профили скорости |
| [src-tauri/src/core.rs](src-tauri/src/core.rs) | Управление дисками, авторизация, учёт настроек и восстановление подключений |
| [src-tauri/src/rclone.rs](src-tauri/src/rclone.rs) | Параметры монтирования и вызовы локального API rclone |
| [src-tauri/src/explorer.rs](src-tauri/src/explorer.rs) и [explorer-watch.ps1](src-tauri/bin/explorer-watch.ps1) | Обработка состояния окон копирования Проводника через Windows UI Automation |
| [src-tauri/src/upload.rs](src-tauri/src/upload.rs) | Параллельная отправка файлов при перетаскивании в окно |
| [src-tauri/windows/hooks.nsh](src-tauri/windows/hooks.nsh) | Действия установщика при обновлении и установке драйвера |

Код SkyMount распространяется по [лицензии MIT](../LICENSE). [WinFsp - Windows File System Proxy, Copyright (C) Bill Zissimopoulos](https://github.com/winfsp/winfsp). Условия распространения компонентов находятся в [licenses](licenses/).
