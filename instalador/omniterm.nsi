Unicode true
!include LogicLib.nsh
!include FileFunc.nsh
!define NOME "OmniTerm"
!define CURTO "OmniTerm"
!define VERSAO "0.6.0"
!define EXE "omniterm.exe"
!define DESINST "Software\Microsoft\Windows\CurrentVersion\Uninstall"
!define ALVO "../target/release"
Name "${NOME}"
OutFile "OmniTerm-Instalador.exe"
InstallDir "$LOCALAPPDATA\Programs\${CURTO}"
InstallDirRegKey HKCU "${DESINST}\${CURTO}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
Icon "../src-tauri/icons/icon.ico"
UninstallIcon "../src-tauri/icons/icon.ico"
LoadLanguageFile "${NSISDIR}/Contrib/Language files/PortugueseBR.nlf"
VIProductVersion "${VERSAO}.0"
VIAddVersionKey "ProductName" "${NOME}"
VIAddVersionKey "FileDescription" "Instalador do ${CURTO}"
VIAddVersionKey "FileVersion" "${VERSAO}"
VIAddVersionKey "LegalCopyright" "Licença MIT"
Page directory
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles
Var ATUALIZA
; O botão de atualização do programa chama com /S /ATUALIZA: espera ele fechar e abre de novo no fim.
Function .onInit
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/ATUALIZA" $1
  ${IfNot} ${Errors}
    StrCpy $ATUALIZA 1
  ${EndIf}
FunctionEnd
Section
  ${If} $ATUALIZA == 1
  ${AndIf} ${FileExists} "$INSTDIR\${EXE}"
    ${For} $3 1 40
      ClearErrors
      FileOpen $4 "$INSTDIR\${EXE}" a
      ${IfNot} ${Errors}
        FileClose $4
        ${Break}
      ${EndIf}
      Sleep 500
    ${Next}
    ${If} ${Errors}
      MessageBox MB_OK|MB_ICONEXCLAMATION "O ${CURTO} não fechou a tempo. Feche todas as janelas dele e tente atualizar de novo."
      SetErrorLevel 2
      Abort
    ${EndIf}
  ${EndIf}
  SetOutPath $INSTDIR
  ClearErrors
  File "/oname=${EXE}" "${ALVO}/omniterm.exe"
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONEXCLAMATION "Feche o ${CURTO} e rode o instalador de novo." /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
  File "../LICENCAS.txt"
  File "/oname=LICENSE.txt" "../LICENSE"
  WriteUninstaller "$INSTDIR\desinstalar.exe"
  CreateShortcut "$SMPROGRAMS\${NOME}.lnk" "$INSTDIR\${EXE}"
  CreateShortcut "$DESKTOP\${CURTO}.lnk" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${DESINST}\${CURTO}" "DisplayName" "${NOME}"
  WriteRegStr HKCU "${DESINST}\${CURTO}" "DisplayVersion" "${VERSAO}"
  WriteRegStr HKCU "${DESINST}\${CURTO}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${DESINST}\${CURTO}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${DESINST}\${CURTO}" "UninstallString" '"$INSTDIR\desinstalar.exe"'
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${If} $0 == ""
    ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${EndIf}
  ${If} $0 == ""
    MessageBox MB_OK|MB_ICONINFORMATION "Falta o WebView2 da Microsoft, que normalmente já vem no Windows. Instale por: developer.microsoft.com/microsoft-edge/webview2" /SD IDOK
  ${EndIf}
  ${If} $ATUALIZA == 1
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
SectionEnd
Section "Uninstall"
  ; os hosts salvos em %LOCALAPPDATA%\br.omniterm.app ficam
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\LICENCAS.txt"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\desinstalar.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NOME}.lnk"
  Delete "$DESKTOP\${CURTO}.lnk"
  DeleteRegKey HKCU "${DESINST}\${CURTO}"
SectionEnd
