Unicode true
!ifndef APP_VERSION
  !define APP_VERSION "0.20.0"
!endif
!ifndef SOURCE_EXE
  !define SOURCE_EXE "target\\release\\glacier-eq-gpui.exe"
!endif

Name "Glacier EQ"
OutFile "Glacier-EQ-${APP_VERSION}-x64-setup.exe"
; Our own per-user location. .onInit switches to the previous desktop install when one exists
; so an updater handover upgrades in place instead of installing a second copy.
InstallDir "$LOCALAPPDATA\Programs\Glacier EQ"
RequestExecutionLevel user
SetCompressor /SOLID lzma

Page directory
Page instfiles
InstallDirRegKey HKCU "Software\GlacierEQ" "InstallDir"
UninstPage uninstConfirm
UninstPage instfiles

Function .onInit
  ; The previous NSIS bundle installs per-user under $LOCALAPPDATA\<product name>
  ; and registers its uninstaller under the product name. Adopt that layout
  ; when present so the GPUI build replaces the previous build.
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier EQ" "InstallLocation"
  StrCmp $0 "" 0 legacy_dir
  IfFileExists "$LOCALAPPDATA\Glacier EQ\Glacier EQ.exe" 0 done
  StrCpy $INSTDIR "$LOCALAPPDATA\Glacier EQ"
  Goto done
legacy_dir:
  StrCpy $INSTDIR $0
done:
FunctionEnd

Section "Install"
  ; Give the previous process a moment to exit when launched by the updater.
  Sleep 400
  SetOutPath "$INSTDIR"
  File "${SOURCE_EXE}"
  ; Remove the previous executable and leftovers so shortcuts cannot relaunch it.
  Delete "$INSTDIR\Glacier EQ.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  RMDir /r "$INSTDIR\resources"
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
  ; Replace the previous uninstall entry (its uninstaller no longer matches the files).
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier EQ" "DisplayName" "Glacier EQ"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier EQ" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier EQ" "Publisher" "Bukutsu"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier EQ" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier EQ" "UninstallString" "$INSTDIR\uninstall.exe"
  IfSilent 0 +2
  Exec "$INSTDIR\glacier-eq-gpui.exe"
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\glacier-eq-gpui.exe"
  Delete "$INSTDIR\version.txt"
  Delete "$INSTDIR\uninstall.exe"
  Delete "$INSTDIR\Glacier EQ.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  RMDir /r "$INSTDIR\resources"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Glacier EQ\Glacier EQ.lnk"
  RMDir "$SMPROGRAMS\Glacier EQ"
  Delete "$DESKTOP\Glacier EQ.lnk"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GlacierEQ"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier EQ"
  DeleteRegKey HKCU "Software\GlacierEQ"
SectionEnd
