; The installer for Windows, made with NSIS 3. packaging/build.sh says how to run this.
;
; It is for one user and needs no administrator: the program goes to %LOCALAPPDATA%\Programs, and
; its entries go to HKCU. An update runs it as `setup.exe /S /RELAUNCH`: without a window, and
; Tracer Zip opens again at the end, with --after-update.

Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define APP "Tracer Zip"
!define EXE "tracer-zip.exe"
!define KEY "Software\Tracer Zip"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\Tracer Zip"
; The menu of the Explorer. menu/src/lib.rs has the same number.
!define MENU "{6B1F0C52-8E0D-4C7E-9A35-D2F47C10B8E4}"
!define CLASSES "Software\Classes"
; What .taf files are for Windows
!define TAF "TracerZip.taf"
!define PAGE "https://github.com/Xzpy909/tracer-zip"

Name "${APP}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
InstallDirRegKey HKCU "${KEY}" "InstallDir"
BrandingText "${APP} ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${APP} setup"
VIAddVersionKey "LegalCopyright" "Copyright 2026 xzpy"

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "Sections.nsh"

!define MUI_ICON "..\..\assets\tracer-zip.ico"
!define MUI_UNICON "..\..\assets\tracer-zip.ico"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_NODESC
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Start ${APP}"

!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "${APP}"
  SectionIn RO
  SetOutPath "$INSTDIR"

  ; Tracer Zip can be open several times, perhaps in the middle of a long task. Windows does not
  ; let anyone overwrite a program that runs, but it can get another name. The program deletes
  ; these files later.
  StrCpy $1 ""
  ${If} ${FileExists} "$INSTDIR\${EXE}"
    System::Call 'kernel32::GetTickCount()i .r0'
    StrCpy $1 "$INSTDIR\replaced-$0.exe"
    ClearErrors
    Rename "$INSTDIR\${EXE}" "$1"
    ${If} ${Errors}
      StrCpy $1 ""
    ${EndIf}
  ${EndIf}
  ClearErrors
  SetOverwrite try
  File "/oname=${EXE}" "${PROGRAM}"
  SetOverwrite on
  ${If} ${Errors}
    ${If} $1 != ""
      Delete "$INSTDIR\${EXE}"
      Rename "$1" "$INSTDIR\${EXE}"
    ${EndIf}
    Call OpenAgain
    SetErrorLevel 2
    Abort "${APP} could not be written to this folder."
  ${EndIf}
  ${If} $1 != ""
    Delete "$1"
  ${EndIf}

  File "/oname=Licenses.txt" "${LICENSES}"
  File "/oname=Notice.txt" "..\..\NOTICE"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "${KEY}" "InstallDir" "$INSTDIR"

  ; Tracer Zip opens .taf files, and they have the icon of the format. If the user picks another
  ; program for them, Windows keeps that somewhere else, and it counts more than this.
  SetOverwrite try
  File "..\..\assets\taf-archive.ico"
  SetOverwrite on
  ClearErrors
  WriteRegStr HKCU "${CLASSES}\${TAF}" "" "TAF archive"
  WriteRegStr HKCU "${CLASSES}\${TAF}\DefaultIcon" "" "$INSTDIR\taf-archive.ico"
  WriteRegStr HKCU "${CLASSES}\${TAF}\shell\open" "FriendlyAppName" "${APP}"
  WriteRegStr HKCU "${CLASSES}\${TAF}\shell\open\command" "" '"$INSTDIR\${EXE}" "%1"'
  WriteRegStr HKCU "${CLASSES}\.taf" "" "${TAF}"
  WriteRegStr HKCU "${CLASSES}\.taf\OpenWithProgids" "${TAF}" ""
  ${RefreshShellIcons}

  ; For the list of installed apps
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "${APP}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" '"$INSTDIR\${EXE}",0'
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKCU "${UNINSTALL}" "URLInfoAbout" "${PAGE}"
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  SectionGetSize 0 $0
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0
SectionEnd

Section "Start menu shortcut" StartMenu
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}"
SectionEnd

Section "Entries in the menu of the Explorer" Entries
  SetOutPath "$INSTDIR"
  ; The Explorer has the old one open for as long as it runs.
  ${If} ${FileExists} "$INSTDIR\tracer-zip-menu.dll"
    System::Call 'kernel32::GetTickCount()i .r0'
    StrCpy $1 "$INSTDIR\replaced-$0.dll"
    Rename "$INSTDIR\tracer-zip-menu.dll" "$1"
    Delete "$1"
  ${EndIf}
  ClearErrors
  SetOverwrite try
  File "/oname=tracer-zip-menu.dll" "${MENU_LIBRARY}"
  SetOverwrite on
  ClearErrors
  WriteRegStr HKCU "${CLASSES}\CLSID\${MENU}" "" "${APP}"
  WriteRegStr HKCU "${CLASSES}\CLSID\${MENU}\InprocServer32" "" "$INSTDIR\tracer-zip-menu.dll"
  WriteRegStr HKCU "${CLASSES}\CLSID\${MENU}\InprocServer32" "ThreadingModel" "Apartment"
  WriteRegStr HKCU "${CLASSES}\*\shellex\ContextMenuHandlers\${APP}" "" "${MENU}"
  WriteRegStr HKCU "${CLASSES}\Directory\shellex\ContextMenuHandlers\${APP}" "" "${MENU}"
  ${RefreshShellIcons}
SectionEnd

Section /o "Desktop shortcut" Desktop
  CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\${EXE}"
SectionEnd

Section "-End"
  Call OpenAgain
SectionEnd

Function OpenAgain
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/RELAUNCH" $R1
  ${IfNot} ${Errors}
    Exec '"$INSTDIR\${EXE}" --after-update'
  ${EndIf}
FunctionEnd

Function un.onInit
  SetRegView 64
FunctionEnd

Function .onInit
  ; This installer is a 32-bit program. Without this, the 64-bit Explorer would not see the menu.
  SetRegView 64
  ; An update does not bring back a shortcut that the user has deleted.
  ${If} ${Silent}
  ${AndIf} ${FileExists} "$INSTDIR\${EXE}"
    !insertmacro UnselectSection ${StartMenu}
    ; The same for the menu, if it was not wanted before.
    ReadRegStr $0 HKCU "${CLASSES}\CLSID\${MENU}\InprocServer32" ""
    ${If} $0 == ""
      !insertmacro UnselectSection ${Entries}
    ${EndIf}
  ${EndIf}
FunctionEnd

Section "Uninstall"
  ; If the program runs, nothing is deleted.
  ClearErrors
  Delete "$INSTDIR\${EXE}"
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONEXCLAMATION "${APP} is still open. Close it, and try again." /SD IDOK
    SetErrorLevel 2
    Abort "${APP} is still open."
  ${EndIf}
  DeleteRegKey HKCU "${CLASSES}\*\shellex\ContextMenuHandlers\${APP}"
  DeleteRegKey HKCU "${CLASSES}\Directory\shellex\ContextMenuHandlers\${APP}"
  DeleteRegKey HKCU "${CLASSES}\CLSID\${MENU}"
  ; Another program can have taken over .taf files since then.
  ReadRegStr $0 HKCU "${CLASSES}\.taf" ""
  ${If} $0 == "${TAF}"
    DeleteRegValue HKCU "${CLASSES}\.taf" ""
  ${EndIf}
  DeleteRegValue HKCU "${CLASSES}\.taf\OpenWithProgids" "${TAF}"
  DeleteRegKey /ifempty HKCU "${CLASSES}\.taf\OpenWithProgids"
  DeleteRegKey /ifempty HKCU "${CLASSES}\.taf"
  DeleteRegKey HKCU "${CLASSES}\${TAF}"
  ${RefreshShellIcons}
  ; If the Explorer still has it open, Windows only deletes it at the next start.
  Delete /REBOOTOK "$INSTDIR\tracer-zip-menu.dll"
  Delete /REBOOTOK "$INSTDIR\replaced-*.dll"
  Delete "$INSTDIR\replaced-*.exe"
  Delete "$INSTDIR\Licenses.txt"
  Delete "$INSTDIR\Notice.txt"
  Delete "$INSTDIR\taf-archive.ico"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  ; Only what the updater keeps
  Delete "$LOCALAPPDATA\${APP}\updates.json"
  RMDir /r "$LOCALAPPDATA\${APP}\updates"
  RMDir "$LOCALAPPDATA\${APP}"
  DeleteRegKey HKCU "${KEY}"
  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
