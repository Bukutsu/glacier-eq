Unicode true
!ifndef APP_VERSION
  !define APP_VERSION "0.20.0"
!endif
!ifndef SOURCE_EXE
  !define SOURCE_EXE "target\\release\\glacier-eq-gpui.exe"
!endif

Name "Glacier EQ"
OutFile "Glacier-EQ-${APP_VERSION}-x64-setup.exe"
InstallDir "$LOCALAPPDATA\\Programs\\Glacier EQ"
RequestExecutionLevel user
SetCompressor /SOLID lzma

Page directory
Page instfiles
InstallDirRegKey HKCU "Software\GlacierEQ" "InstallDir"
UninstPage uninstConfirm
UninstPage instfiles

Section "Install"
  ; Give the previous process a moment to exit when launched by the updater.
  Sleep 400
  SetOutPath "$INSTDIR"
  File "${SOURCE_EXE}"
  FileOpen $0 "$INSTDIR\version.txt" w
  FileWrite $0 "${APP_VERSION}"
  FileClose $0
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateDirectory "$SMPROGRAMS\Glacier EQ"
  CreateShortcut "$SMPROGRAMS\Glacier EQ\Glacier EQ.lnk" "$INSTDIR\glacier-eq-gpui.exe"
  CreateShortcut "$DESKTOP\Glacier EQ.lnk" "$INSTDIR\glacier-eq-gpui.exe"
  WriteRegStr HKCU "Software\GlacierEQ" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GlacierEQ" "DisplayName" "Glacier EQ"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GlacierEQ" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GlacierEQ" "Publisher" "Bukutsu"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GlacierEQ" "UninstallString" "$INSTDIR\uninstall.exe"
  IfSilent 0 +2
  Exec "$INSTDIR\glacier-eq-gpui.exe"
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\glacier-eq-gpui.exe"
  Delete "$INSTDIR\version.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Glacier EQ\Glacier EQ.lnk"
  RMDir "$SMPROGRAMS\Glacier EQ"
  Delete "$DESKTOP\Glacier EQ.lnk"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GlacierEQ"
SectionEnd
