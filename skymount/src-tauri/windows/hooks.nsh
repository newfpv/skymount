; Дополнительные шаги установщика SkyMount.
; После копирования файлов ставим WinFsp из комплекта, если его ещё нет в системе.

; Перед копированием: останавливаем rclone из прошлой версии (диски могли остаться
; подключёнными, если программу закрыли принудительно). Если процесс завис и не
; завершается, переименовываем занятый файл — запущенный exe переименовать можно.
!macro NSIS_HOOK_PREINSTALL
  DetailPrint "Остановка подключённых дисков прошлой версии..."
  nsExec::Exec `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "Get-CimInstance Win32_Process -Filter \"Name='rclone.exe'\" | Where-Object { $$_.ExecutablePath -like '$INSTDIR\bin\*' } | ForEach-Object { Stop-Process -Id $$_.ProcessId -Force }"`
  Pop $0
  Sleep 1500
  Delete "$INSTDIR\bin\rclone.exe.old"
  IfFileExists "$INSTDIR\bin\rclone.exe" 0 skymount_pre_done
  ClearErrors
  Delete "$INSTDIR\bin\rclone.exe"
  IfErrors 0 skymount_pre_done
  Rename "$INSTDIR\bin\rclone.exe" "$INSTDIR\bin\rclone.exe.old"
  Delete /REBOOTOK "$INSTDIR\bin\rclone.exe.old"
  skymount_pre_done:
!macroend

!macro NSIS_HOOK_POSTINSTALL
  SetRegView 32
  ReadRegStr $0 HKLM "SOFTWARE\WinFsp" "InstallDir"
  SetRegView lastused
  StrCmp $0 "" skymount_check_file skymount_winfsp_present

  skymount_check_file:
    IfFileExists "$PROGRAMFILES32\WinFsp\bin\winfsp-x64.dll" skymount_winfsp_present skymount_install_winfsp

  skymount_install_winfsp:
    DetailPrint "Установка драйвера WinFsp..."
    ExecWait '"$SYSDIR\msiexec.exe" /i "$INSTDIR\bin\winfsp.msi" /qn /norestart' $1
    DetailPrint "WinFsp: код завершения $1"
    StrCmp $1 "0" skymount_done
    StrCmp $1 "3010" skymount_done
    MessageBox MB_ICONEXCLAMATION|MB_OK "Не удалось установить WinFsp (код $1). Его можно поставить позже кнопкой в SkyMount."
    Goto skymount_done

  skymount_winfsp_present:
    DetailPrint "WinFsp уже установлен"

  skymount_done:
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "Get-CimInstance Win32_Process -Filter \"Name='rclone.exe'\" | Where-Object { $$_.ExecutablePath -like '$INSTDIR\bin\*' } | ForEach-Object { Stop-Process -Id $$_.ProcessId -Force }"`
  Pop $0
  Sleep 1500
  ; Пункты «Вставить в облако (SkyMount)» и «Отправить → SkyMount (в облако)»
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\SkyMountPaste"
  DeleteRegKey HKCU "Software\Classes\Directory\shell\SkyMountPaste"
  DeleteRegKey HKCU "Software\Classes\Drive\shell\SkyMountPaste"
  Delete "$PROFILE\AppData\Roaming\Microsoft\Windows\SendTo\SkyMount (в облако).lnk"
!macroend
