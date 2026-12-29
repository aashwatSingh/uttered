; What we add to the NSIS installer that Tauri generates: our words and pictures, a check
; of the chosen folder, and the clean-up Tauri cannot know about. Tauri already has the
; pages (welcome, folder with the space needed, progress, "start the app"), closes a
; running copy, keeps the folder on upgrade and deletes only the files it installed.
;
; This file is included before the pages and before PRODUCTNAME is defined, so names are
; written out here.

; --- words --------------------------------------------------------------------------
!define MUI_WELCOMEPAGE_TITLE "Set up Uttered"
!define MUI_WELCOMEPAGE_TEXT "Hold two keys, talk, let go. Clean text appears where your cursor is, in any app. Your voice stays on this computer.$\r$\n$\r$\nSetup installs Uttered for your Windows account only. It needs no administrator password.$\r$\n$\r$\nClick Next to choose a folder."

!define UTTERED_FOLDER_TEXT "Setup will put Uttered in this folder. To use another one, click Browse. A speech model (up to 600 MB) is downloaded later into your user profile."
!define MUI_DIRECTORYPAGE_TEXT_TOP "${UTTERED_FOLDER_TEXT}"

!define MUI_FINISHPAGE_TITLE "Uttered is ready"
!define MUI_FINISHPAGE_TEXT "Keep the box ticked to start it now. Uttered greets you and helps you set up your microphone."
!define MUI_FINISHPAGE_RUN_TEXT "Start Uttered"

; --- upgrading ----------------------------------------------------------------------
; Tauri asks on an upgrade whether to uninstall first, and ticks that. Doing so opens the
; old uninstaller, with its "delete the application data" box, in the middle of setup.
; Installing over the old copy keeps the folder and the history, so that is ticked instead.
; The function is written inside this macro because the macro is placed after the version
; and the page's own variable exist.
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE UtteredKeepOnUpgrade
!macro NSIS_HOOK_PREFINISHPAGE
  Function UtteredKeepOnUpgrade
    Push $0
    ReadRegStr $0 HKCU "${UNINSTKEY}" "DisplayVersion"
    ${If} $0 != ""
      nsis_tauri_utils::SemverCompare "${VERSION}" $0
      Pop $0
      ; 1: this setup is the newer one. The second choice is "do not uninstall".
      ${If} $0 = 1
        StrCpy $ReinstallPageCheck 2
      ${EndIf}
    ${EndIf}
    Pop $0
  FunctionEnd
!macroend

; --- pictures -----------------------------------------------------------------------
; The configured pictures are for 100% scaling. From 150% up, the twice as large ones
; take their place, so Windows does not have to enlarge anything.
!define MUI_HEADERIMAGE_RIGHT
!define UTTERED_PICTURES "${__FILEDIR__}\installer"
!define MUI_CUSTOMFUNCTION_GUIINIT UtteredPictures

Function UtteredPictures
  Push $0
  System::Call 'user32::GetDpiForSystem() i .r0'
  ${If} $0 >= 144
    File "/oname=$PLUGINSDIR\modern-wizard.bmp" "${UTTERED_PICTURES}\sidebar@2x.bmp"
    File "/oname=$PLUGINSDIR\modern-header.bmp" "${UTTERED_PICTURES}\header@2x.bmp"
    SetBrandingImage /IMGID=1046 /RESIZETOFIT "$PLUGINSDIR\modern-header.bmp"
  ${EndIf}
  Pop $0
FunctionEnd

!define UTTERED_NO_WRITE "You are not allowed to write to that folder. Choose one inside your user folder, or another drive."

; --- the chosen folder --------------------------------------------------------------
; Leaves in $R9 why $INSTDIR cannot be used, or nothing if it can.
Function UtteredCheckFolder
  Push $R8
  Push $0
  StrCpy $R9 ""
  StrCpy $R8 $INSTDIR
  ; Walk up to the part of the path that exists already.
  ${DoWhile} $R8 != ""
    ${If} ${FileExists} "$R8\*.*"
      ${ExitDo}
    ${EndIf}
    ${If} ${FileExists} "$R8"
      StrCpy $R9 "That is not a folder Setup can use. Look for a file of that name, or a space at the end of a name."
      Goto done
    ${EndIf}
    ${GetParent} "$R8" $R8
  ${Loop}
  ${If} $R8 == ""
    StrCpy $R9 "That drive or folder is not there. Choose another one."
    Goto done
  ${EndIf}

  ; Someone else's uninstall.exe would be overwritten. Our own folder stays usable when a
  ; virus scanner has taken uttered.exe away.
  ${If} ${FileExists} "$INSTDIR\uninstall.exe"
  ${AndIfNot} ${FileExists} "$INSTDIR\uttered.exe"
    ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Uttered" "InstallLocation"
    StrCpy $0 $0 -1 1
    ${If} $0 != $INSTDIR
      StrCpy $R9 "Another program is installed in that folder. Choose a different one."
      Goto done
    ${EndIf}
  ${EndIf}

  ; Try it for real: create and delete a file where it would go, or in the nearest folder
  ; that exists. Permissions, read-only drives and security software all count.
  ; Testing ${Errors} also clears it, so each step is judged where it happens.
  ClearErrors
  ${If} $R8 == $INSTDIR
    FileOpen $0 "$INSTDIR\uttered-write-test.tmp" w
    ${If} ${Errors}
      StrCpy $R9 "${UTTERED_NO_WRITE}"
    ${Else}
      FileClose $0
      Delete "$INSTDIR\uttered-write-test.tmp"
    ${EndIf}
  ${Else}
    CreateDirectory "$R8\uttered-write-test.tmp"
    ${If} ${Errors}
      StrCpy $R9 "${UTTERED_NO_WRITE}"
    ${Else}
      FileOpen $0 "$R8\uttered-write-test.tmp\file" w
      ${If} ${Errors}
        StrCpy $R9 "${UTTERED_NO_WRITE}"
      ${Else}
        FileClose $0
        Delete "$R8\uttered-write-test.tmp\file"
      ${EndIf}
      RMDir "$R8\uttered-write-test.tmp"
    ${EndIf}
  ${EndIf}

  done:
  Pop $0
  Pop $R8
FunctionEnd

; Runs on every change on the folder page: says why, and greys out the button. NSIS does not
; call it for a path that is no path, such as a missing drive; it greys the button itself.
Function .onVerifyInstDir
  Push $R9
  Push $0
  Push $1
  Call UtteredCheckFolder
  FindWindow $0 "#32770" "" $HWNDPARENT
  GetDlgItem $1 $HWNDPARENT 1
  ; The next page installs, so say so (Tauri has an unused page in between).
  SendMessage $1 ${WM_SETTEXT} 0 "STR:&Install"
  GetDlgItem $1 $0 1006
  ${If} $R9 == ""
    SendMessage $1 ${WM_SETTEXT} 0 "STR:${UTTERED_FOLDER_TEXT}"
    Pop $1
    Pop $0
    Pop $R9
  ${Else}
    SendMessage $1 ${WM_SETTEXT} 0 "STR:$R9"
    Pop $1
    Pop $0
    Pop $R9
    Abort
  ${EndIf}
FunctionEnd

!macro NSIS_HOOK_PREINSTALL
  ; The page has checked already; a silent install with /D= has not.
  Push $R9
  Call UtteredCheckFolder
  ${If} $R9 != ""
    ${IfNot} ${Silent}
      MessageBox MB_ICONSTOP "$R9"
    ${EndIf}
    SetErrorLevel 2
    Abort "$R9"
  ${EndIf}

  ; Another folder than last time: take the old copy away, or it would stay for ever.
  ; Settings, history and models are not in it.
  ReadRegStr $R9 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Uttered" "InstallLocation"
  StrCpy $R9 $R9 -1 1
  ${If} $R9 != ""
  ${AndIf} $R9 != $INSTDIR
  ${AndIf} ${FileExists} "$R9\uttered.exe"
  ${AndIf} ${FileExists} "$R9\uninstall.exe"
    ExecWait '"$R9\uninstall.exe" /S _?=$R9'
    Delete "$R9\uninstall.exe"
    RMDir "$R9"
    SetOutPath $INSTDIR
  ${EndIf}
  Pop $R9
!macroend

; --- uninstall ----------------------------------------------------------------------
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
