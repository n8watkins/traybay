; Traybay's installer (NSIS 3, per-user, no administrator rights).
;
; It installs Traybay into %LOCALAPPDATA%\Programs\Traybay, with its Installed-apps entry, its Start
; menu shortcut and the AppUserModelID dev.n8builds.traybay, and it replaces the install of the same
; app under its old name (the native 0.7.x or the Tauri 0.6.x) as an ordinary update: the old app's
; updater runs it, and the migration section (below, the only place that names the old app) removes
; the old entry, shortcuts and files (docs/NATIVE-SWITCH.md, "The install itself, on Windows"). The
; first start of traybay.exe does the rest (traybay-core's migrate module). Its shape and flags follow
; what Tauri's NSIS template did for the old app, so the old updaters can run it:
;
;   /P        passive: progress only, no questions
;   /S        silent: no window at all (NSIS's own flag)
;   /UPDATE   an update: never uninstall first, keep the shortcuts as they are
;   /R        start the app again when done (only with /P or /S)
;   /ARGS x   the arguments for that start: everything after it on the command line
;   /NS       do not create the Start menu or desktop shortcut
;   /D=dir    NSIS's own: the install folder (must be the last argument)
;
; native/installer/build-installer.ps1 passes the defines below with /D. Every name comes from this
; block, so a test build can use another name and never touch a real install:
;   PRODUCT_NAME  shown name, install folder, shortcut and Installed-apps key ("Traybay")
;   MANUFACTURER  Publisher, and the name of the registry key above the product's ("n8builds.dev")
;   BUNDLE_ID     the AppUserModelID of the shortcut ("dev.n8builds.traybay")
;   MAIN_BINARY   the exe's name without ".exe" ("traybay")
;   VERSION       x.y.z
;   VERSION_4     x.y.z.0, for the installer's own file version
;   EXE_SRC       the built exe (native\target\release\traybay.exe); it is installed as MAIN_BINARY.exe
;   ICON_FILE     the icon of the installer and of the uninstaller
;   OUT_FILE      path of the installer to write
;   OLD_PRODUCT_NAME, OLD_MAIN_BINARY, OLD_BUNDLE_ID: the install this one replaces (defaults in the
;                 migration section); a test build passes test names here too
;
; The shortcut macros follow Tauri's NSIS template (Apache-2.0 or MIT); closing the running app does
; not (see "closing the running app" below).
;
; Never touched, by the installer and the uninstaller alike: %LOCALAPPDATA%\Traybay and the old
; app's data folder (the host's own folders: settings, history, hosted apps; the first start moves
; the old one's files) and every process except the traybay.exe of this folder and the old app's
; exe in its install folder.

!ifndef PRODUCT_NAME
  !define PRODUCT_NAME "Traybay"
!endif
!ifndef MANUFACTURER
  !define MANUFACTURER "n8builds.dev"
!endif
!ifndef BUNDLE_ID
  !define BUNDLE_ID "dev.n8builds.traybay"
!endif
!ifndef MAIN_BINARY
  !define MAIN_BINARY "traybay"
!endif
!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef VERSION_4
  !define VERSION_4 "0.0.0.0"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "${PRODUCT_NAME}-${VERSION}-setup.exe"
!endif
!ifndef EXE_SRC
  !error "pass /DEXE_SRC=<path to the built exe>"
!endif
!ifndef ICON_FILE
  !error "pass /DICON_FILE=<path to the icon>"
!endif
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_NAME}"
!define MANUKEY "Software\${MANUFACTURER}"
!define MANUPRODUCTKEY "${MANUKEY}\${PRODUCT_NAME}"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"
; The installed size in kB. As in Tauri's template, the sum written is the uninstaller's size plus
; this, the exe's size (build-installer.ps1 passes /DESTIMATEDSIZE).
!ifndef ESTIMATEDSIZE
  !define ESTIMATEDSIZE "0"
!endif

Unicode true
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2
SetCompressor /SOLID lzma
RequestExecutionLevel user
Name "${PRODUCT_NAME}"
BrandingText "Copyright (c) 2026 ${MANUFACTURER}"
OutFile "${OUT_FILE}"
; Only a placeholder (as in Tauri's template): .onInit sets the real default, so a /D=dir
; argument is told apart from "none given".
!define PLACEHOLDER_INSTALL_DIR "placeholder\${PRODUCT_NAME}"
InstallDir "${PLACEHOLDER_INSTALL_DIR}"

VIProductVersion "${VERSION_4}"
VIAddVersionKey "ProductName" "${PRODUCT_NAME}"
VIAddVersionKey "FileDescription" "${PRODUCT_NAME}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 ${MANUFACTURER}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

!include MUI2.nsh
!include FileFunc.nsh
!include LogicLib.nsh
!include x64.nsh
!include "Win\COM.nsh"
!include "Win\Propkey.nsh"
!include "Win\RestartManager.nsh"

Var PassiveMode
Var UpdateMode
Var NoShortcutMode
; The exe whose running copies CloseOurCopies closes: ours, or the old app's.
Var CloseExe
; The old install that this install replaces (the migration section below), and which of its
; shortcuts the user had: Traybay's take their place.
Var OldDir
Var HadOldStartMenu
Var HadOldDesktop

!define MUI_ICON "${ICON_FILE}"
!define MUI_UNICON "${ICON_FILE}"
!define MUI_ABORTWARNING

; Installer pages: the welcome, folder and finish pages are skipped in passive mode.
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_NOAUTOCLOSE
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Create a desktop shortcut"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION CreateOrUpdateDesktopShortcut
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION RunMainBinary
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_FINISH

!define MUI_PAGE_CUSTOMFUNCTION_PRE un.SkipIfPassive
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; ---- shortcut helpers -----------------------------------------------------------------------

; Sets the AppUserModelID on a shortcut (Windows keys notifications and the taskbar by it).
!macro SetLnkAppUserModelId shortcut
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
    ${If} $1 P<> 0
      ${IPersistFile::Load} $1 '("${shortcut}", ${STGM_READWRITE})'
      ${IUnknown::QueryInterface} $0 '("${IID_IPropertyStore}",.r2)'
      ${If} $2 P<> 0
        System::Call 'Oleaut32::SysAllocString(w "${BUNDLE_ID}") i.r3'
        System::Call '*${SYSSTRUCT_PROPERTYKEY}(${PKEY_AppUserModel_ID})p.r4'
        System::Call '*${SYSSTRUCT_PROPVARIANT}(${VT_BSTR},,&i4 $3)p.r5'
        ${IPropertyStore::SetValue} $2 '($4,$5)'

        System::Call 'Oleaut32::SysFreeString($3)'
        System::Free $4
        System::Free $5
        ${IPropertyStore::Commit} $2 ""
        ${IUnknown::Release} $2 ""
        ${IPersistFile::Save} $1 '("${shortcut}",1)'
      ${EndIf}
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
!macroend

; Deletes jump list entries and recent destinations of the AppUserModelID (from Tauri's template).
!macro DeleteAppUserModelId id
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_DestinationList} ${IID_ICustomDestinationList} r1 ""
  ${If} $1 P<> 0
    ${ICustomDestinationList::DeleteList} $1 '("${id}")'
    ${IUnknown::Release} $1 ""
  ${EndIf}
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ApplicationDestinations} ${IID_IApplicationDestinations} r1 ""
  ${If} $1 P<> 0
    ${IApplicationDestinations::SetAppID} $1 '("${id}")i.r0'
    ${If} $0 >= 0
      ${IApplicationDestinations::RemoveAllDestinations} $1 ''
    ${EndIf}
    ${IUnknown::Release} $1 ""
  ${EndIf}
!macroend

; Unpins a shortcut from the Start menu and the taskbar (from Tauri's template).
!macro UnpinShortcut shortcut
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_StartMenuPin} ${IID_IStartMenuPinnedList} r0 ""
  ${If} $0 P<> 0
    System::Call 'SHELL32::SHCreateItemFromParsingName(ws, p0, g "${IID_IShellItem}", *p0r1)' "${shortcut}"
    ${If} $1 P<> 0
      ${IStartMenuPinnedList::RemoveFromList} $0 '(r1)'
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
!macroend

!define /ifndef MAX_PATH 260
!define /ifndef SLGP_RAWPATH 0x4

; Pushes 1 when the .lnk's target is `target`, else 0. Modifies $0 to $3.
!macro IsShortcutTarget shortcut target
  StrCpy $3 0
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}", .r1)'
    ${If} $1 P<> 0
      ${IPersistFile::Load} $1 '("${shortcut}", ${STGM_READ})'
      System::Alloc ${MAX_PATH}
      Pop $2
      ${IShellLink::GetPath} $0 '(.r2, ${MAX_PATH}, 0, ${SLGP_RAWPATH})'
      ${If} $2 == "${target}"
        StrCpy $3 1
      ${EndIf}
      System::Free $2
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
  Push $3
!macroend

; ---- failing without waiting for anyone -----------------------------------------------------

; Abort ends the install, but a passive install then stays on its "failed" page until someone
; clicks Close or Cancel (and .onInstFailed only runs on that click): nobody does in an update. So
; passive and silent runs leave at once with exit code 2, and the installer starts the app that
; was there again first (/R), as .onInstFailed's comment promises.
!macro FailInstall message
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    DetailPrint "${message}"
    Call RestartApp
    SetErrorLevel 2
    Quit
  ${EndIf}
  Abort "${message}"
!macroend

!macro FailUninstall message
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    SetErrorLevel 2
    Quit
  ${EndIf}
  Abort "${message}"
!macroend

; ---- closing the running app ----------------------------------------------------------------

; Ends the traybay.exe that runs from $INSTDIR, and nothing else. The Restart Manager is asked which
; processes hold that one file (RmGetList), and every one is written to the setup's log (below).
; Only the processes whose image IS that file are closed, through a second Restart Manager session
; that names just those processes: the app is asked to close as at a sign-out (WM_QUERYENDSESSION
; and WM_ENDSESSION with ENDSESSION_CLOSEAPP, which the native shell answers by stopping as on
; Exit), and ended if it does not answer in time. Anything else that holds the file (Explorer
; reading its icon, a virus scanner, a copy running from another folder) is left alone: shutting
; down the file's holders, as Tauri's template did, can end Explorer and leave it down.
; None of ours running (or no such file) is a success; another holder does not count.
;
; If a copy of ours is still there after a few tries, or the Restart Manager failed every time:
;   - a normal (interactive) run says so and stops, so the user can close the app;
;   - a passive or silent run never shows a dialog (an update has nobody to click it, and one
;     here once hung a CI run for good): it fails at once with exit code 2, and an install with
;     /R starts the app again. It never goes on: the exe is replaced by renaming, which works
;     while the exe runs, so going on would report success and leave the old version running.
;   The log says which of the two it was.
;
; The log is "%TEMP%\<product> setup.log", appended to by every run, so a silent setup can be
; looked into afterwards.

!define RM_PROCESS_INFO_SIZE 668 ; RM_PROCESS_INFO: RM_UNIQUE_PROCESS (12), 256 + 64 WCHARs, 4 DWORDs
!define RM_APP_TYPE_OFFSET 652
!define RM_UNIQUE_PROCESS_SIZE 12
!define ERROR_MORE_DATA 234

!macro CloseAppFunction un
Function ${un}SetupLog
  Exch $0
  Push $1
  DetailPrint "$0"
  ClearErrors
  FileOpen $1 "$TEMP\${PRODUCT_NAME} setup.log" a
  ${IfNot} ${Errors}
    FileSeek $1 0 END
    FileWrite $1 "$0$\r$\n"
    FileClose $1
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

; Pushes how many copies of ours held the exe in this round (each one was asked to close), or -1
; when the Restart Manager could not be asked.
Function ${un}CloseOurCopies
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  Push $8
  Push $9
  Push $R0
  Push $R1
  Push $R2
  Push $R3
  Push $R4
  Push $R5
  ; Our exe ($CloseExe), in its long form (as a process's image path is reported).
  System::Call 'kernel32::GetLongPathNameW(w "$CloseExe", w .r9, i ${NSIS_MAX_STRLEN}) i .r0'
  ${If} $0 = 0
    StrCpy $9 "$CloseExe"
  ${EndIf}
  StrCpy $5 0 ; ours
  StrCpy $6 0 ; others
  StrCpy $3 0 ; the list
  StrCpy $8 0 ; our processes, as RM_UNIQUE_PROCESS
  StrCpy $7 0 ; how many hold the exe
  System::Call 'RSTRTMGR::RmStartSession(*i .r1, i 0, w .r2) i .r0'
  ${If} $0 <> 0
    Push "Restart Manager: no session (error $0)"
    Call ${un}SetupLog
    StrCpy $5 -1
    Goto done
  ${EndIf}
  System::Call 'RSTRTMGR::RmRegisterResources(i r1, i 1, *w "$CloseExe", i 0, p 0, i 0, p 0) i .r0'
  ${If} $0 = 0
    ; Room for 16 holders first; more are listed on a second call with the size asked for.
    StrCpy $7 16
    ${Do}
      IntOp $4 $7 * ${RM_PROCESS_INFO_SIZE}
      System::Alloc $4
      Pop $3
      StrCpy $4 0
      System::Call 'RSTRTMGR::RmGetList(i r1, *i .r4, *i r7r7, p r3, *i .r2) i .r0'
      ${If} $0 <> ${ERROR_MORE_DATA}
        ${ExitDo}
      ${EndIf}
      System::Free $3
      StrCpy $3 0
      IntOp $7 $4 + 4
    ${Loop}
  ${EndIf}
  ${If} $0 <> 0
    Push "Restart Manager: ${MAIN_BINARY}.exe's holders could not be listed (error $0)"
    Call ${un}SetupLog
    StrCpy $5 -1
  ${Else}
    ${If} $7 > 0
      IntOp $4 $7 * ${RM_UNIQUE_PROCESS_SIZE}
      System::Alloc $4
      Pop $8
    ${EndIf}
    StrCpy $R0 0
    ${While} $R0 < $7
      IntOp $R1 $R0 * ${RM_PROCESS_INFO_SIZE}
      IntPtrOp $R1 $3 + $R1
      ; dwProcessId, ProcessStartTime (two DWORDs), strAppName
      System::Call '*$R1(i .R2, i, i, &w256 .R3)'
      IntPtrOp $R4 $R1 + ${RM_APP_TYPE_OFFSET}
      System::Call '*$R4(i .R4)'
      ; The process's image, in its long form; empty when it cannot be read (never ours, then).
      StrCpy $R5 ""
      System::Call 'kernel32::OpenProcess(i 0x1000, i 0, i R2) p .r4'
      ${If} $4 P<> 0
        System::Call 'kernel32::QueryFullProcessImageNameW(p r4, i 0, w .R5, *i ${NSIS_MAX_STRLEN})'
        System::Call 'kernel32::CloseHandle(p r4)'
        System::Call 'kernel32::GetLongPathNameW(w R5, w .r2, i ${NSIS_MAX_STRLEN}) i .r0'
        ${If} $0 <> 0
          StrCpy $R5 $2
        ${EndIf}
      ${EndIf}
      ${If} $R5 == $9
        IntOp $4 $5 * ${RM_UNIQUE_PROCESS_SIZE}
        IntPtrOp $4 $8 + $4
        System::Call 'kernel32::RtlMoveMemory(p r4, p R1, i ${RM_UNIQUE_PROCESS_SIZE})'
        IntOp $5 $5 + 1
        Push "Closing ${PRODUCT_NAME}: '$R3' (pid $R2, Restart Manager type $R4)"
      ${Else}
        IntOp $6 $6 + 1
        Push "Left running: '$R3' (pid $R2, Restart Manager type $R4, image '$R5') also has ${MAIN_BINARY}.exe open"
      ${EndIf}
      Call ${un}SetupLog
      IntOp $R0 $R0 + 1
    ${EndWhile}
  ${EndIf}
  System::Call 'RSTRTMGR::RmEndSession(i r1)'
  ; Test setups only (built with a test name): TRAYBAY_TEST_SETUP_KEEPS_APP=1 leaves our copies
  ; running, so CI can check what an install does when the app cannot be closed.
  StrCpy $2 ""
  !ifdef TEST_HOOKS
    ReadEnvStr $2 TRAYBAY_TEST_SETUP_KEEPS_APP
    ${If} $2 == "1"
    ${AndIf} $5 > 0
      Push "Test: $5 copy(ies) of ${PRODUCT_NAME} are not asked to close (TRAYBAY_TEST_SETUP_KEEPS_APP)"
      Call ${un}SetupLog
    ${EndIf}
  !endif
  ; Ours only: a session that names those processes and no file.
  ${If} $5 > 0
  ${AndIf} $2 != "1"
    System::Call 'RSTRTMGR::RmStartSession(*i .r1, i 0, w .r2) i .r0'
    ${If} $0 = 0
      System::Call 'RSTRTMGR::RmRegisterResources(i r1, i 0, p 0, i r5, p r8, i 0, p 0) i .r0'
      ${If} $0 = 0
        System::Call 'RSTRTMGR::RmShutdown(i r1, i ${RmForceShutdown}, p 0) i .r0'
      ${EndIf}
      System::Call 'RSTRTMGR::RmEndSession(i r1)'
    ${EndIf}
    Push "Restart Manager: asked $5 copy(ies) of ${PRODUCT_NAME} to close (result $0); $6 other holder(s) left alone"
    Call ${un}SetupLog
  ${EndIf}
  done:
  ${If} $3 P<> 0
    System::Free $3
  ${EndIf}
  ${If} $8 P<> 0
    System::Free $8
  ${EndIf}
  StrCpy $0 $5
  Pop $R5
  Pop $R4
  Pop $R3
  Pop $R2
  Pop $R1
  Pop $R0
  Pop $9
  Pop $8
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

Function ${un}CloseApp
  StrCpy $CloseExe "$INSTDIR\${MAIN_BINARY}.exe"
  ${If} ${FileExists} "$INSTDIR\${MAIN_BINARY}.exe"
    Push "${PRODUCT_NAME} ${VERSION} setup ($CMDLINE): closing the ${MAIN_BINARY}.exe of $INSTDIR"
    Call ${un}SetupLog
    StrCpy $1 0
    ${Do}
      Call ${un}CloseOurCopies
      Pop $0
      ${If} $0 = 0
        ${ExitDo}
      ${EndIf}
      IntOp $1 $1 + 1
      ${If} $1 >= 5
        ${ExitDo}
      ${EndIf}
      Sleep 1000
    ${Loop}
    ${If} $0 = 0
      Push "No copy of ${PRODUCT_NAME} runs from $INSTDIR"
      Call ${un}SetupLog
    ${Else}
      ${If} $0 < 0
        Push "Not installed: the Restart Manager failed in every one of $1 tries, so it is not known whether ${PRODUCT_NAME} still runs from $INSTDIR"
      ${Else}
        Push "Not installed: $0 copy(ies) of ${PRODUCT_NAME} still run from $INSTDIR after $1 tries"
      ${EndIf}
      Call ${un}SetupLog
      ${If} $PassiveMode <> 1
      ${AndIfNot} ${Silent}
        MessageBox MB_ICONSTOP "${PRODUCT_NAME} is running and could not be closed. Close it and try again."
      ${EndIf}
      !if "${un}" == ""
        ; Never go on: the exe is replaced by renaming, which works while it runs, so the install
        ; would "succeed" and leave the old version running. A passive or silent run leaves with
        ; exit code 2 and, with /R, starts the app again (it then shows the copy that runs).
        !insertmacro FailInstall "${PRODUCT_NAME} is running and could not be closed."
      !else
        !insertmacro FailUninstall "${PRODUCT_NAME} is running and could not be closed."
      !endif
    ${EndIf}
  ${EndIf}
FunctionEnd
!macroend
!insertmacro CloseAppFunction ""
!insertmacro CloseAppFunction "un."

; ---- install --------------------------------------------------------------------------------

Function .onInit
  ${GetOptions} $CMDLINE "/P" $PassiveMode
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}
  ${GetOptions} $CMDLINE "/NS" $NoShortcutMode
  ${IfNot} ${Errors}
    StrCpy $NoShortcutMode 1
  ${EndIf}
  ${GetOptions} $CMDLINE "/UPDATE" $UpdateMode
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
  StrCpy $HadOldStartMenu 0
  StrCpy $HadOldDesktop 0

  SetShellVarContext current
  ${If} ${RunningX64}
    SetRegView 64
  ${EndIf}

  ; Without /D=dir: the folder an earlier install of Traybay recorded, else the per-user default,
  ; the per-user program folder Windows suggests (so the program and the data folder
  ; %LOCALAPPDATA%\Traybay never share a name). The old app's folder is never reused.
  ${If} $INSTDIR == "${PLACEHOLDER_INSTALL_DIR}"
    StrCpy $INSTDIR "$LOCALAPPDATA\Programs\${PRODUCT_NAME}"
    ReadRegStr $4 HKCU "${MANUPRODUCTKEY}" ""
    ${If} $4 != ""
      StrCpy $INSTDIR $4
    ${EndIf}
  ${EndIf}
FunctionEnd

Function SkipIfPassive
  ${IfThen} $PassiveMode = 1 ${|} Abort ${|}
FunctionEnd

Function un.SkipIfPassive
  ${IfThen} $PassiveMode = 1 ${|} Abort ${|}
FunctionEnd

Function RunMainBinary
  Exec '"$INSTDIR\${MAIN_BINARY}.exe"'
FunctionEnd

Function CreateOrUpdateStartMenuShortcut
  ; An update keeps the shortcuts as they are, so a shortcut the user removed stays removed; an
  ; update from the old app puts Traybay's where the old one's was.
  ${If} $NoShortcutMode = 1
    Return
  ${EndIf}
  ${If} $UpdateMode = 1
  ${AndIf} $HadOldStartMenu <> 1
    Return
  ${EndIf}
  CreateShortcut "$SMPROGRAMS\${PRODUCT_NAME}.lnk" "$INSTDIR\${MAIN_BINARY}.exe"
  !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCT_NAME}.lnk"
FunctionEnd

Function CreateOrUpdateDesktopShortcut
  ${If} $NoShortcutMode = 1
    Return
  ${EndIf}
  ${If} $UpdateMode = 1
  ${AndIf} $HadOldDesktop <> 1
    Return
  ${EndIf}
  CreateShortcut "$DESKTOP\${PRODUCT_NAME}.lnk" "$INSTDIR\${MAIN_BINARY}.exe"
  !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCT_NAME}.lnk"
FunctionEnd

; ---- the move from N8 Tray (removed in R3) ---------------------------------------------------
;
; After Traybay is installed, an N8 Tray install is removed: its running copy closed (the one in
; its folder only; in an update its updater has already exited), its files, its Start menu and
; desktop shortcuts (only those that start its exe; Traybay's take their place), its jump lists
; and its Installed-apps and publisher keys. A file still locked is left for Traybay's first
; start, which deletes the folder when only N8 Tray's files are left in it. N8 Tray's data folder
; (%LOCALAPPDATA%\N8Tray) and its sign-in value are the first start's too, never this.
; Nothing here can fail the install: Traybay is in place already, and the log says what was left.

; The install this one replaces.
!ifndef OLD_PRODUCT_NAME
  !define OLD_PRODUCT_NAME "N8 Tray"
!endif
!ifndef OLD_MAIN_BINARY
  !define OLD_MAIN_BINARY "n8tray"
!endif
!ifndef OLD_BUNDLE_ID
  !define OLD_BUNDLE_ID "com.n8watkins.n8tray"
!endif
!define OLD_UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLD_PRODUCT_NAME}"
!define OLD_MANUPRODUCTKEY "${MANUKEY}\${OLD_PRODUCT_NAME}"

; Sets $OldDir to N8 Tray's install folder ("" when there is none).
Function FindOldInstall
  StrCpy $OldDir ""
  ReadRegStr $0 HKCU "${OLD_UNINSTKEY}" "InstallLocation"
  ${If} $0 != ""
    ; Recorded quoted, as both N8 Tray installers wrote it.
    StrCpy $1 $0 1
    ${If} $1 == '"'
      StrCpy $0 $0 "" 1
      StrCpy $0 $0 -1
    ${EndIf}
    StrCpy $OldDir $0
  ${ElseIf} ${FileExists} "$LOCALAPPDATA\${OLD_PRODUCT_NAME}\${OLD_MAIN_BINARY}.exe"
    StrCpy $OldDir "$LOCALAPPDATA\${OLD_PRODUCT_NAME}"
  ${EndIf}
  ; Never this install's own folder (a by-hand /D=dir pointing at it).
  ${If} $OldDir == $INSTDIR
    StrCpy $OldDir ""
  ${EndIf}
FunctionEnd

; Records which of N8 Tray's shortcuts the user had (those that start its exe), before they go.
Function FindOldShortcuts
  ${If} $OldDir != ""
    !insertmacro IsShortcutTarget "$SMPROGRAMS\${OLD_PRODUCT_NAME}.lnk" "$OldDir\${OLD_MAIN_BINARY}.exe"
    Pop $HadOldStartMenu
    !insertmacro IsShortcutTarget "$DESKTOP\${OLD_PRODUCT_NAME}.lnk" "$OldDir\${OLD_MAIN_BINARY}.exe"
    Pop $HadOldDesktop
  ${EndIf}
FunctionEnd

Function RemoveOldInstall
  ${If} $OldDir == ""
  ${AndIfNot} ${FileExists} "$SMPROGRAMS\${OLD_PRODUCT_NAME}.lnk"
    ReadRegStr $0 HKCU "${OLD_UNINSTKEY}" "DisplayName"
    ${If} $0 == ""
      Return
    ${EndIf}
  ${EndIf}
  Push "${PRODUCT_NAME} ${VERSION} setup: removing ${OLD_PRODUCT_NAME} ('$OldDir')"
  Call SetupLog
  ${If} $OldDir != ""
  ${AndIf} ${FileExists} "$OldDir\${OLD_MAIN_BINARY}.exe"
    StrCpy $CloseExe "$OldDir\${OLD_MAIN_BINARY}.exe"
    StrCpy $1 0
    ${Do}
      Call CloseOurCopies
      Pop $0
      ${If} $0 = 0
        ${ExitDo}
      ${EndIf}
      IntOp $1 $1 + 1
      ${If} $1 >= 3
        Push "${OLD_PRODUCT_NAME} still runs from $OldDir; Traybay's first start asks it to exit and deletes what is left"
        Call SetupLog
        ${ExitDo}
      ${EndIf}
      Sleep 1000
    ${Loop}
    Delete "$OldDir\${OLD_MAIN_BINARY}.exe"
    Delete "$OldDir\${OLD_MAIN_BINARY}.exe.old"
    Delete "$OldDir\${OLD_MAIN_BINARY}.exe.new"
    Delete "$OldDir\uninstall.exe"
    RMDir "$OldDir"
    ${If} ${FileExists} "$OldDir\*.*"
      Push "Left in place: $OldDir still holds files (a locked file, or one that is not ${OLD_PRODUCT_NAME}'s)"
      Call SetupLog
    ${EndIf}
  ${EndIf}
  ${If} $HadOldStartMenu = 1
    !insertmacro UnpinShortcut "$SMPROGRAMS\${OLD_PRODUCT_NAME}.lnk"
    Delete "$SMPROGRAMS\${OLD_PRODUCT_NAME}.lnk"
  ${EndIf}
  ${If} $HadOldDesktop = 1
    !insertmacro UnpinShortcut "$DESKTOP\${OLD_PRODUCT_NAME}.lnk"
    Delete "$DESKTOP\${OLD_PRODUCT_NAME}.lnk"
  ${EndIf}
  !insertmacro DeleteAppUserModelId "${OLD_BUNDLE_ID}"
  DeleteRegKey HKCU "${OLD_UNINSTKEY}"
  DeleteRegKey HKCU "${OLD_MANUPRODUCTKEY}"
  DeleteRegKey /ifempty HKCU "${MANUKEY}"
  Push "${OLD_PRODUCT_NAME}'s Installed-apps entry and shortcuts are removed"
  Call SetupLog
FunctionEnd

; ---- end of the move (removed in R3) ---------------------------------------------------------

Section Install
  SetOutPath $INSTDIR
  Call FindOldInstall
  Call FindOldShortcuts

  ; An install that died between its two renames leaves no exe but an .exe.old: put it back first,
  ; so the app that was there is never lost (and /R of a failed install can start it).
  ${IfNot} ${FileExists} "$INSTDIR\${MAIN_BINARY}.exe"
  ${AndIf} ${FileExists} "$INSTDIR\${MAIN_BINARY}.exe.old"
    Rename "$INSTDIR\${MAIN_BINARY}.exe.old" "$INSTDIR\${MAIN_BINARY}.exe"
  ${EndIf}

  Call CloseApp

  ; An exe that stays locked (the app could not be closed in time) must fail the install instead
  ; of leaving the old exe next to a new version number. Writing over it with File would raise
  ; NSIS's own "Error opening file for writing" Abort/Retry/Ignore box (/nonfatal only covers a
  ; missing source file), which waits for a click that never comes in a passive install. So the
  ; exe is replaced by renaming (below), where every failure sets the error flag and no box.
  ;
  ; The uninstaller is written first: if it cannot be (error flag, no box), the install stops before
  ; the exe is touched, and the app that was there can simply be started again.
  ClearErrors
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ${If} ${Errors}
    !insertmacro FailInstall "${PRODUCT_NAME}: could not write uninstall.exe."
  ${EndIf}
  ; The exe is replaced by renaming, in an order that never leaves the folder without an exe (a
  ; running exe cannot be deleted or overwritten, but it CAN be renamed, within its folder):
  ;   1. stale leftovers of an earlier install go (.exe.old, .exe.new);
  ;   2. the new exe is written as .exe.new (after a probe: a file that cannot be opened would
  ;      raise the same Abort/Retry/Ignore box);
  ;   3. the old exe is renamed to .exe.old - if that fails the old exe is untouched;
  ;   4. .exe.new is renamed to the exe - if that fails, .exe.old goes back;
  ;   5. .exe.old is deleted once the registry is written (a failure is harmless: the next install
  ;      and the uninstaller delete it).
  ; A first install has no exe to rename aside.
  Delete "$INSTDIR\${MAIN_BINARY}.exe.old"
  Delete "$INSTDIR\${MAIN_BINARY}.exe.new"
  ClearErrors
  FileOpen $0 "$INSTDIR\${MAIN_BINARY}.exe.new" w
  ${If} ${Errors}
    !insertmacro FailInstall "${PRODUCT_NAME}: could not write ${MAIN_BINARY}.exe.new."
  ${EndIf}
  FileClose $0
  File "/oname=${MAIN_BINARY}.exe.new" "${EXE_SRC}"
  ${If} ${FileExists} "$INSTDIR\${MAIN_BINARY}.exe"
    ClearErrors
    Rename "$INSTDIR\${MAIN_BINARY}.exe" "$INSTDIR\${MAIN_BINARY}.exe.old"
    ${If} ${Errors}
      Delete "$INSTDIR\${MAIN_BINARY}.exe.new"
      !insertmacro FailInstall "${PRODUCT_NAME}: could not replace ${MAIN_BINARY}.exe (is it still running?)."
    ${EndIf}
  ${EndIf}
  ClearErrors
  Rename "$INSTDIR\${MAIN_BINARY}.exe.new" "$INSTDIR\${MAIN_BINARY}.exe"
  ${If} ${Errors}
    Rename "$INSTDIR\${MAIN_BINARY}.exe.old" "$INSTDIR\${MAIN_BINARY}.exe"
    Delete "$INSTDIR\${MAIN_BINARY}.exe.new"
    !insertmacro FailInstall "${PRODUCT_NAME}: could not put ${MAIN_BINARY}.exe in place."
  ${EndIf}

  ; The install folder, for the next install and for the uninstaller (as Tauri's template does).
  WriteRegStr HKCU "${MANUPRODUCTKEY}" "" $INSTDIR

  WriteRegStr HKCU "${UNINSTKEY}" "MainBinaryName" "${MAIN_BINARY}.exe"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" '"$INSTDIR\${MAIN_BINARY}.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "${MANUFACTURER}"
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" '"$INSTDIR"'
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1

  ${GetSize} "$INSTDIR" "/M=uninstall.exe /S=0K /G=0" $0 $1 $2
  IntOp $0 $0 + ${ESTIMATEDSIZE}
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" "$0"

  ; The old exe set aside above is no longer needed (a failure to delete it is harmless).
  Delete "$INSTDIR\${MAIN_BINARY}.exe.old"

  Call CreateOrUpdateStartMenuShortcut
  ; Silent and passive installs have no finish page, so they create the desktop shortcut here.
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    Call CreateOrUpdateDesktopShortcut
  ${EndIf}

  ; Traybay is in place: the old app's install goes.
  Call RemoveOldInstall

  ${If} $PassiveMode = 1
    SetAutoClose true
  ${EndIf}
SectionEnd

; Sets $R0 to everything after "/ARGS " on the command line (Tauri's updater appends the app's
; own arguments there), or to "" when there is none. Uses $R1 to $R3.
Function GetArgsTail
  StrCpy $R0 ""
  StrCpy $R1 0
  StrLen $R2 $CMDLINE
  ${While} $R1 < $R2
    StrCpy $R3 $CMDLINE 6 $R1
    ${If} $R3 == "/ARGS "
      IntOp $R1 $R1 + 6
      StrCpy $R0 $CMDLINE "" $R1
      ${Break}
    ${EndIf}
    IntOp $R1 $R1 + 1
  ${EndWhile}
FunctionEnd

; Starts the installed app with the /ARGS arguments, when /R was given in a passive or silent
; install (the others have a finish page).
;
; The app is started with Exec, so it runs with the installer's rights. The installer asks for no
; elevation (RequestExecutionLevel user) and Tauri's updater runs it as the user, so that is a
; normal, un-elevated start. Only a user who chose "Run as administrator" gets an elevated app;
; starting it un-elevated from there needs a shell trick (Tauri's RunAsUser plugin) that is not
; worth a plugin for a case the update path never takes.
Function RestartApp
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    ${GetOptions} $CMDLINE "/R" $R0
    ${IfNot} ${Errors}
      ${If} ${FileExists} "$INSTDIR\${MAIN_BINARY}.exe"
        Call GetArgsTail
        Exec '"$INSTDIR\${MAIN_BINARY}.exe" $R0'
      ${EndIf}
    ${EndIf}
  ${EndIf}
FunctionEnd

Function .onInstSuccess
  Call RestartApp
FunctionEnd

; An install that fails (the app could not be closed, a file stayed locked) must not leave an
; update without its tray: the app that was there is started again, as /R asked.
;
; A passive install would otherwise stay on its "failed" page waiting for a click: it leaves with a
; nonzero exit code instead (a silent one does so by itself).
Function .onInstFailed
  Call RestartApp
  ${If} $PassiveMode = 1
    SetErrorLevel 2
    Quit
  ${EndIf}
FunctionEnd

; ---- uninstall ------------------------------------------------------------------------------

; Same for a failed passive uninstall: no waiting on a page.
Function un.onUninstFailed
  ${If} $PassiveMode = 1
    SetErrorLevel 2
    Quit
  ${EndIf}
FunctionEnd

Function un.onInit
  SetShellVarContext current
  ${If} ${RunningX64}
    SetRegView 64
  ${EndIf}
  ${GetOptions} $CMDLINE "/P" $PassiveMode
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}
  ${GetOptions} $CMDLINE "/UPDATE" $UpdateMode
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
FunctionEnd

Section Uninstall
  Call un.CloseApp

  Delete "$INSTDIR\${MAIN_BINARY}.exe"
  ; An exe that could not be deleted must not leave the Installed-apps entry gone: stop here, with
  ; the entry, the shortcuts and the uninstaller still in place, so the uninstall can be run again.
  ${If} ${FileExists} "$INSTDIR\${MAIN_BINARY}.exe"
    !insertmacro FailUninstall "${PRODUCT_NAME}: could not delete ${MAIN_BINARY}.exe (is it still running?)."
  ${EndIf}
  Delete "$INSTDIR\${MAIN_BINARY}.exe.new"
  Delete "$INSTDIR\${MAIN_BINARY}.exe.old"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  ; Shortcuts and the sign-in entry stay when this is only the first half of an update.
  ${If} $UpdateMode <> 1
    !insertmacro IsShortcutTarget "$SMPROGRAMS\${PRODUCT_NAME}.lnk" "$INSTDIR\${MAIN_BINARY}.exe"
    Pop $0
    ${If} $0 = 1
      !insertmacro UnpinShortcut "$SMPROGRAMS\${PRODUCT_NAME}.lnk"
      Delete "$SMPROGRAMS\${PRODUCT_NAME}.lnk"
    ${EndIf}
    !insertmacro IsShortcutTarget "$DESKTOP\${PRODUCT_NAME}.lnk" "$INSTDIR\${MAIN_BINARY}.exe"
    Pop $0
    ${If} $0 = 1
      !insertmacro UnpinShortcut "$DESKTOP\${PRODUCT_NAME}.lnk"
      Delete "$DESKTOP\${PRODUCT_NAME}.lnk"
    ${EndIf}
    !insertmacro DeleteAppUserModelId "${BUNDLE_ID}"
    ; "Start with Windows" belongs to the app. Tauri's uninstaller deletes the value outright; here
    ; it goes only when it starts this folder's exe (a value another program wrote is left).
    ReadRegStr $0 HKCU "${RUNKEY}" "${PRODUCT_NAME}"
    ${If} $0 != ""
      System::Call 'shlwapi::StrStrIW(w r0, w "$INSTDIR\${MAIN_BINARY}.exe") p .r1'
      ${If} $1 P<> 0
        DeleteRegValue HKCU "${RUNKEY}" "${PRODUCT_NAME}"
      ${EndIf}
    ${EndIf}
  ${EndIf}

  ; The Installed-apps entry goes. The publisher key (the install folder, for the next install) stays
  ; on an ordinary uninstall, as with Tauri's: it only goes with its "delete app data" box.
  DeleteRegKey HKCU "${UNINSTKEY}"

  ; %LOCALAPPDATA%\Traybay (settings, history, hosted apps) is deliberately left alone.

  ${If} $PassiveMode = 1
  ${OrIf} $UpdateMode = 1
    SetAutoClose true
  ${EndIf}
SectionEnd
