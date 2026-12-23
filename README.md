<p align="center">
  <a href="docs/guide.md">
    <img src="docs/readme/hero.png" alt="SkyMount. Облака и сетевые папки как диски Windows, открытая альтернатива RaiDrive. Главное окно с шестью подключёнными дисками" width="100%">
  </a>
</p>

<p align="center">
  <a href="https://github.com/newfpv/skymount/releases/latest/download/SkyMount-x64-setup.exe"><img src="docs/readme/btn-download.png" height="44" alt="Скачать SkyMount для Windows x64"></a>&nbsp;&nbsp;
  <a href="docs/guide.md"><img src="docs/readme/btn-guide.png" height="44" alt="Руководство"></a>&nbsp;&nbsp;
  <a href="https://github.com/newfpv/skymount/releases"><img src="docs/readme/btn-releases.png" height="44" alt="Все версии"></a>&nbsp;&nbsp;
  <a href="https://github.com/newfpv/skymount/issues"><img src="docs/readme/btn-issues.png" height="44" alt="GitHub Issues"></a>
</p>

<br>

<p align="center">
  <a href="https://github.com/newfpv/skymount/releases/latest">
    <img src="docs/readme/whats-new.png" alt="Последние обновления SkyMount: папки с пробелом в конце имени открываются, свободные потоки помогают отстающим, диски другого компьютера Windows, ключ приложения запоминается" width="100%">
  </a>
</p>

<p align="center">
  <a href="docs/guide.md#поддерживаемые-хранилища">
    <img src="docs/readme/showcase.png" alt="Подключение диска другого компьютера Windows и настройка потоков и кэша" width="100%">
  </a>
</p>

<p align="center">
  <a href="docs/guide.md">
    <img src="docs/readme/bento.png" alt="Google Drive, OneDrive, Dropbox, Яндекс Диск, S3 и другие хранилища, без подписок, копирование через Проводник, мультиван, NAS и серверы, отдельные настройки каждого диска" width="100%">
  </a>
</p>

<br>

<p align="center">
  <a href="docs/guide.md#как-подключить-первый-диск">
    <img src="docs/readme/install.png" alt="Как подключить диск: установите SkyMount, выберите хранилище, войдите в аккаунт" width="100%">
  </a>
</p>

<p align="center">
  <a href="https://github.com/newfpv/skymount/releases/latest/download/SkyMount-x64-setup.exe"><img src="docs/readme/btn-download.png" height="44" alt="Скачать SkyMount для Windows x64"></a>&nbsp;&nbsp;
  <a href="skymount/README.md"><img src="docs/readme/btn-build.png" height="44" alt="Сборка из исходников"></a>
</p>

<details>
<summary><sub>Скачать и проверить установщик в PowerShell</sub></summary>

```powershell
$u = "https://github.com/newfpv/skymount/releases/latest/download"
Invoke-WebRequest "$u/SkyMount-x64-setup.exe" -OutFile SkyMount-x64-setup.exe
(Invoke-RestMethod "$u/SHA256SUMS.txt").Split(" ")[0] -eq (Get-FileHash .\SkyMount-x64-setup.exe).Hash
```

<sub>Команда выводит <code>True</code>, если файл совпадает с опубликованным. Установщик не подписан цифровой подписью, поэтому Windows может показать предупреждение.</sub>

</details>

<br>

<p align="center">
  <a href="docs/guide.md">
    <img src="docs/readme/cta.png" alt="Всё остальное в руководстве: первый диск, потоки и Multi-WAN, резервная копия, личные данные" width="100%">
  </a>
</p>

<p align="center">
  <a href="docs/guide.md"><img src="docs/readme/btn-guide.png" height="44" alt="Руководство"></a>&nbsp;&nbsp;
  <a href="skymount/README.md"><img src="docs/readme/btn-build.png" height="44" alt="Сборка из исходников"></a>&nbsp;&nbsp;
  <a href="https://github.com/newfpv/skymount/issues"><img src="docs/readme/btn-issues.png" height="44" alt="GitHub Issues"></a>
</p>

<br>

---

<p align="center">
  <sub>
    <a href="docs/guide.md">Руководство</a> · <a href="skymount/rclone-patch/README.md">Изменения в rclone</a> · <a href="https://newfpv.github.io/skymount/privacy.html">Конфиденциальность</a> · <a href="skymount/licenses">Лицензии компонентов</a> · <a href="LICENSE">MIT License</a><br>
    Работает на <a href="https://github.com/rclone/rclone">rclone</a>, <a href="https://github.com/tauri-apps/tauri">Tauri</a> и <a href="https://github.com/winfsp/winfsp">WinFsp - Windows File System Proxy, Copyright (C) Bill Zissimopoulos</a><br>
    Независимый open-source проект · не связан с разработчиками RaiDrive и облачных сервисов
  </sub>
</p>
