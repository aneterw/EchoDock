; EchoDock 0.5.1 NSIS installer script
; Usage: makensis EchoDock.nsi  ->  produces dist/EchoDock-0.5.1-setup.exe
!define APP_NAME "EchoDock"
!define APP_VERSION "0.5.1"
!define APP_PUB "aneterw"
!define SRC_EXE "L:\Projects\EchoDock\dist\EchoDock\EchoDock.exe"
!define SRC_MODELS "L:\Projects\EchoDock\dist\EchoDock\models"
!define OUT_FILE "L:\Projects\EchoDock\dist\EchoDock-0.5.1-setup.exe"

Unicode true
!define MUI_ICON "L:\Projects\EchoDock\assets\EchoDock.ico"
!include "MUI2.nsh"
!include "LogicLib.nsh"

Name "EchoDock ${APP_VERSION}"
OutFile "${OUT_FILE}"
InstallDir "$PROGRAMFILES64\${APP_NAME}"
InstallDirRegKey HKLM "Software\${APP_PUB}\${APP_NAME}" "InstallDir"
RequestExecutionLevel admin
SetCompressor lzma
SetCompressorDictSize 64

; Language order matters - first is default fallback
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "TradChinese"

; --- Installer UI language: follow the Windows system language ---
; MUI2 automatically detects system locale and selects the best matching language
; from the MUI_LANGUAGE list (English, SimpChinese, TradChinese).
; zh-Hant* -> Traditional Chinese, zh-Hans* -> Simplified Chinese, else English.
Function .onInit
  ; MUI2 auto-detects language from system locale
  !insertmacro MUI_LANGDLL_DISPLAY
FunctionEnd

; --- License page (EULA / disclaimer + terms, Chinese first then English)
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "L:\Projects\EchoDock\LICENSE.md"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

Section "EchoDock"
  SetOutPath "$INSTDIR"
  File "${SRC_EXE}"
  SetOutPath "$INSTDIR\models"
  File /r "${SRC_MODELS}\*"

  ; Start menu + desktop shortcut
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\EchoDock.exe"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk" "$INSTDIR\uninstall.exe"
  CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\EchoDock.exe"

  ; Uninstaller
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; Record install dir
  WriteRegStr HKLM "Software\${APP_PUB}\${APP_NAME}" "InstallDir" "$INSTDIR"
  WriteRegStr HKLM "Software\${APP_PUB}\${APP_NAME}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}" "DisplayName" "EchoDock"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}" "Publisher" "${APP_PUB}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}" "UninstallString" "$INSTDIR\uninstall.exe"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}" "InstallLocation" "$INSTDIR"
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\EchoDock.exe"
  RMDir /r "$INSTDIR\models"
  Delete "$SMPROGRAMS\${APP_NAME}\*.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"
  Delete "$DESKTOP\${APP_NAME}.lnk"
  DeleteRegKey HKLM "Software\${APP_PUB}\${APP_NAME}"
  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd