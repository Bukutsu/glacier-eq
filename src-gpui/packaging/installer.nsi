Unicode true
!include "FileFunc.nsh"
!ifndef APP_VERSION
  !define APP_VERSION "0.22.0"
!endif
!ifndef SOURCE_EXE
  !define SOURCE_EXE "target\\release\\glacier-eq-gpui.exe"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "Glacier-EQ-${APP_VERSION}-x64-setup.exe"
!endif

Name "Glacier EQ"
OutFile "${OUT_FILE}"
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
  ; The previous desktop (Tauri) NSIS bundle registers under the
  ; Glacier-EQ uninstall key, installs glacier-eq.exe, and writes
  ; InstallLocation quoted. Adopt that directory when present.
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier-EQ" "InstallLocation"
  StrCmp $0 "" check_files
  StrCpy $R0 $0 1 0
  StrCmp $R0 '"' 0 have_dir
  StrLen $R1 $0
  IntCmp $R1 2 check_files
  IntOp $R1 $R1 - 2
  StrCpy $0 $0 $R1 1
  StrCmp $0 "" check_files
have_dir:
  StrCpy $INSTDIR $0
  Goto done
check_files:
  IfFileExists "$LOCALAPPDATA\Glacier-EQ\glacier-eq.exe" 0 check_legacy_name
  StrCpy $INSTDIR "$LOCALAPPDATA\Glacier-EQ"
  Goto done
check_legacy_name:
  IfFileExists "$LOCALAPPDATA\Glacier EQ\Glacier EQ.exe" 0 done
  StrCpy $INSTDIR "$LOCALAPPDATA\Glacier EQ"
done:
FunctionEnd

Section "Install"
  ; Give the previous process a moment to exit when launched by the updater.
  Sleep 400
  SetOutPath "$INSTDIR"
  File "${SOURCE_EXE}"
  ; Remove the previous desktop build's files so shortcuts cannot
  ; relaunch it after the handover.
  Delete "$INSTDIR\glacier-eq.exe"
  Delete "$INSTDIR\Glacier EQ.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  RMDir /r "$INSTDIR\resources"
  FileOpen $0 "$INSTDIR\version.txt" w
  FileWrite $0 "${APP_VERSION}"
  FileClose $0
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ; Clear previous shortcut locations (Start-menu root from the Tauri
  ; bundle, our own earlier subfolder layout), then create fresh ones
  ; pointing at the GPUI executable.
  Delete "$SMPROGRAMS\Glacier EQ.lnk"
  Delete "$SMPROGRAMS\Glacier EQ\Glacier EQ.lnk"
  RMDir "$SMPROGRAMS\Glacier EQ"
  Delete "$DESKTOP\Glacier EQ.lnk"
  CreateShortcut "$SMPROGRAMS\Glacier EQ.lnk" "$INSTDIR\glacier-eq-gpui.exe"
  CreateShortcut "$DESKTOP\Glacier EQ.lnk" "$INSTDIR\glacier-eq-gpui.exe"
  WriteRegStr HKCU "Software\GlacierEQ" "InstallDir" "$INSTDIR"
  ; Single uninstall entry under the same Glacier-EQ key the previous
  ; desktop build used; drop the superseded keys.
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GlacierEQ"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier EQ"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier-EQ" "DisplayName" "Glacier EQ"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier-EQ" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier-EQ" "Publisher" "Bukutsu"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier-EQ" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier-EQ" "DisplayIcon" "$INSTDIR\glacier-eq-gpui.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier-EQ" "UninstallString" '"$INSTDIR\uninstall.exe"'
  ; Relaunch after update installs. The previous updater launches this
  ; installer silent with /P /UPDATE on the command line, where IfSilent
  ; alone would not cover the /P-only case, so scan the parameters too.
  ${GetParameters} $R9
  StrLen $R1 $R9
update_loop:
  IntCmp $R1 7 check_silent
  StrCpy $R8 $R9 7 0
  StrCmp $R8 "/UPDATE" relaunch_app
  StrCpy $R9 $R9 "" 1
  IntOp $R1 $R1 - 1
  Goto update_loop
check_silent:
  IfSilent 0 done_install
relaunch_app:
  Exec "$INSTDIR\glacier-eq-gpui.exe"
done_install:
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\glacier-eq-gpui.exe"
  Delete "$INSTDIR\glacier-eq.exe"
  Delete "$INSTDIR\Glacier EQ.exe"
  Delete "$INSTDIR\version.txt"
  Delete "$INSTDIR\uninstall.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  RMDir /r "$INSTDIR\resources"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Glacier EQ.lnk"
  Delete "$SMPROGRAMS\Glacier EQ\Glacier EQ.lnk"
  RMDir "$SMPROGRAMS\Glacier EQ"
  Delete "$DESKTOP\Glacier EQ.lnk"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier-EQ"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GlacierEQ"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glacier EQ"
  DeleteRegKey HKCU "Software\GlacierEQ"
SectionEnd
