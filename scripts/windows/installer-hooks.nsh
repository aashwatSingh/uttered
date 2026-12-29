; Extra steps for the NSIS installer that Tauri generates. Tauri already closes a
; running copy, makes the Start menu entry and offers "delete the application data"
; (history, settings, models) as an unticked box in the uninstaller.

!macro NSIS_HOOK_POSTUNINSTALL
  ; The "open at login" entry is written by the app, so the installer does not know it.
  ; An update runs the uninstaller too and must keep it.
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
    ; "Delete the application data" also means the API key in Credential Manager.
    ${If} $DeleteAppDataCheckboxState = 1
      nsExec::Exec 'cmdkey /delete:polish-key.app.uttered.desktop'
      Pop $0
    ${EndIf}
  ${EndIf}
!macroend
