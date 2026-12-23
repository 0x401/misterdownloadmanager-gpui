; NSIS installer for the GPUI build of Mister Download Manager.
; Built on macOS/Linux by gpui/tools/package_windows.sh with makensis:
;   -DVERSION=0.6.1 -DSTAGE=<folder> -DOUTFILE=<setup.exe> -DAPPICON=<ico>
; Installs for the current user (%LOCALAPPDATA%\Programs) so no administrator
; rights are needed, and removes everything again from "Apps & features".

Unicode true

!ifndef VERSION
  !define VERSION "0.6.1"
!endif
!ifndef STAGE
  !error "STAGE must be defined (the packaged folder)"
!endif
!ifndef OUTFILE
  !error "OUTFILE must be defined (the installer path)"
!endif
!ifndef APPICON
  !define APPICON "${STAGE}\misterdownloadmanager.ico"
!endif

!define APP_NAME "Mister Download Manager"
!define APP_EXE "misterdownloadmanager.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Mister Download Manager"

Name "${APP_NAME}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${APP_NAME}"
InstallDirRegKey HKCU "Software\Mister Download Manager" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!define MUI_ABORTWARNING
!define MUI_ICON "${APPICON}"
!define MUI_UNICON "${APPICON}"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "${APP_NAME}"
  SetOutPath "$INSTDIR"
  File "${STAGE}\${APP_EXE}"
  File "${STAGE}\misterdownloadmanager-cli.exe"
  File "${STAGE}\misterdownloadmanager-mcp.exe"
  File "${STAGE}\misterdownloadmanager-nmhost.exe"
  File "${STAGE}\misterdownloadmanager.ico"
  File "${STAGE}\LICENSE"
  File "${STAGE}\ATTRIBUTION.md"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\misterdownloadmanager.ico" 0
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk" "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "Software\Mister Download Manager" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${APP_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\misterdownloadmanager.ico"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\misterdownloadmanager-cli.exe"
  Delete "$INSTDIR\misterdownloadmanager-mcp.exe"
  Delete "$INSTDIR\misterdownloadmanager-nmhost.exe"
  Delete "$INSTDIR\misterdownloadmanager.ico"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\ATTRIBUTION.md"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"

  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "Software\Mister Download Manager"
SectionEnd