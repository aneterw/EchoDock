; EchoDock 0.6.4 NSIS installer script
; Usage: makensis EchoDock.nsi  ->  produces dist/EchoDock-0.6.4-setup.exe
!define APP_NAME "EchoDock"
!define APP_VERSION "0.6.4"
!define APP_PUB "aneterw"
!define SRC_EXE "L:\Projects\EchoDock\windows_app\target\release\EchoDock.exe"
!define SRC_MODELS "L:\Projects\EchoDock\windows_app\target\release\models"
!define SRC_LICENSE "L:\Projects\EchoDock\LICENSE.md"
!define OUT_FILE "L:\Projects\EchoDock\dist\EchoDock-0.6.4-setup.exe"

Unicode true
!define MUI_ICON "L:\Projects\EchoDock\assets\EchoDock.ico"
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "StrFunc.nsh"
${Using:StrFunc} StrStr

Name "EchoDock ${APP_VERSION}"
OutFile "${OUT_FILE}"
InstallDir "$PROGRAMFILES64\${APP_NAME}"
InstallDirRegKey HKLM "Software\${APP_PUB}\${APP_NAME}" "InstallDir"
RequestExecutionLevel admin
SetCompressor lzma
SetCompressorDictSize 64

!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${SRC_LICENSE}"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "TradChinese"

LangString SEC_MAIN ${LANG_ENGLISH} "EchoDock (required)"
LangString SEC_MAIN ${LANG_SIMPCHINESE} "EchoDock（必選）"
LangString SEC_MAIN ${LANG_TRADCHINESE} "EchoDock（必選）"
LangString SEC_DESKTOP ${LANG_ENGLISH} "Desktop shortcut"
LangString SEC_DESKTOP ${LANG_SIMPCHINESE} "建立桌面捷徑"
LangString SEC_DESKTOP ${LANG_TRADCHINESE} "建立桌面捷徑"
LangString SEC_STARTMENU ${LANG_ENGLISH} "Start Menu shortcuts"
LangString SEC_STARTMENU ${LANG_SIMPCHINESE} "建立開始功能表捷徑"
LangString SEC_STARTMENU ${LANG_TRADCHINESE} "建立開始功能表捷徑"

Function .onInit
  !insertmacro MUI_LANGDLL_DISPLAY
  ${GetParameters} $R0
  ${StrStr} $R1 "$R0" "/D="
  ${If} $R1 == ""
    ReadRegStr $0 HKLM "Software\${APP_PUB}\${APP_NAME}" "InstallDir"
    ${If} $0 != ""
      ${IfNot} ${FileExists} "$0\EchoDock.exe"
        DeleteRegValue HKLM "Software\${APP_PUB}\${APP_NAME}" "InstallDir"
        DeleteRegValue HKLM "Software\${APP_PUB}\${APP_NAME}" "DisplayVersion"
        ReadRegStr $3 HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}" "UninstallString"
        ${If} $3 != ""
          ${IfNot} ${FileExists} "$3"
            DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}"
          ${EndIf}
        ${EndIf}
        StrCpy $INSTDIR "$PROGRAMFILES64\${APP_NAME}"
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} ${Silent}
    nsExec::ExecToStack '"$SYSDIR\taskkill.exe" /IM EchoDock.exe /F'
    Pop $0
    Pop $1
    Sleep 500
  ${EndIf}
FunctionEnd

Section "$(SEC_MAIN)"
  SectionIn RO
  SetOutPath "$INSTDIR"
  File "${SRC_EXE}"
  SetOutPath "$INSTDIR\models"
  File /r "${SRC_MODELS}\*"

  WriteUninstaller "$INSTDIR\uninstall.exe"

  WriteRegStr HKLM "Software\${APP_PUB}\${APP_NAME}" "InstallDir" "$INSTDIR"
  WriteRegStr HKLM "Software\${APP_PUB}\${APP_NAME}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}" "DisplayName" "EchoDock"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}" "Publisher" "${APP_PUB}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}" "UninstallString" "$INSTDIR\uninstall.exe"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}" "InstallLocation" "$INSTDIR"

  # 安裝完成後自動啟動 EchoDock（升級時舊程式已被 taskkill 杀死，此處安全啟動新版本）
  Exec '"$INSTDIR\EchoDock.exe"'
SectionEnd

Section "$(SEC_DESKTOP)"
  CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\EchoDock.exe"
SectionEnd

Section "$(SEC_STARTMENU)"
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\EchoDock.exe"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk" "$INSTDIR\uninstall.exe"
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
