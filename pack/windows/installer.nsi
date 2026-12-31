; The Windows installer: for this user only, so Windows asks for no administrator. Run by make_windows.sh.
Unicode true
!include MUI2.nsh
!include x64.nsh
Name "BeatAI"
OutFile "..\..\dist\BeatAI-Setup-${VERSION}.exe"
InstallDir "$LOCALAPPDATA\Programs\BeatAI"
RequestExecutionLevel user
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "BeatAI"
VIAddVersionKey "FileDescription" "BeatAI Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" ""
!define MUI_ICON "..\icon\BeatAI.ico"
!define MUI_UNICON "..\icon\BeatAI.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\BeatAI.exe"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!define GONE "Software\Microsoft\Windows\CurrentVersion\Uninstall\BeatAI"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "BeatAI needs 64-bit Windows 10 or 11." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

Section
  SetOutPath "$INSTDIR"
  ; a running BeatAI keeps its file: ask, never end it, since it may hold an unsaved song
  again:
  ClearErrors
  SetOverwrite try
  File "${FROM}\BeatAI.exe"
  SetOverwrite on
  IfErrors 0 written
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "BeatAI is open. Close it, then press Retry." /SD IDCANCEL IDRETRY again
    Abort
  written:
  File "${FROM}\Licences.txt"
  ; all of the Agent anew: a file of an older version must not stay beside the new ones
  RMDir /r "$INSTDIR\adzim"
  SetOutPath "$INSTDIR\adzim"
  File /r "${FROM}\adzim\*.*"
  SetOutPath "$INSTDIR\tools"
  File "${FROM}\tools\uv.exe"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\BeatAI.lnk" "$INSTDIR\BeatAI.exe"
  CreateShortcut "$DESKTOP\BeatAI.lnk" "$INSTDIR\BeatAI.exe"
  WriteRegStr HKCU "Software\Classes\.beatai" "" "BeatAI.Song"
  WriteRegStr HKCU "Software\Classes\BeatAI.Song" "" "BeatAI Song"
  WriteRegStr HKCU "Software\Classes\BeatAI.Song\DefaultIcon" "" "$INSTDIR\BeatAI.exe,0"
  WriteRegStr HKCU "Software\Classes\BeatAI.Song\shell\open\command" "" '"$INSTDIR\BeatAI.exe" "%1"'
  WriteRegStr HKCU "${GONE}" "DisplayName" "BeatAI"
  WriteRegStr HKCU "${GONE}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${GONE}" "DisplayIcon" "$INSTDIR\BeatAI.exe"
  WriteRegStr HKCU "${GONE}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${GONE}" "NoModify" 1
  WriteRegDWORD HKCU "${GONE}" "NoRepair" 1
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

; The songs and the settings stay.
Section Uninstall
  gone:
  ClearErrors
  Delete "$INSTDIR\BeatAI.exe"
  IfErrors 0 free
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "BeatAI is open. Close it, then press Retry." /SD IDCANCEL IDRETRY gone
    Abort
  free:
  Delete "$INSTDIR\Licences.txt"
  Delete "$INSTDIR\tools\uv.exe"
  RMDir "$INSTDIR\tools"
  RMDir /r "$INSTDIR\adzim"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\BeatAI.lnk"
  Delete "$DESKTOP\BeatAI.lnk"
  DeleteRegKey HKCU "Software\Classes\.beatai"
  DeleteRegKey HKCU "Software\Classes\BeatAI.Song"
  DeleteRegKey HKCU "${GONE}"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
