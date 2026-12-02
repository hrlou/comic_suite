Section "-Add Comic Suite to PATH"
  InitPluginsDir
  File "/oname=$PLUGINSDIR\comic-suite-path.ps1" "@PATH_SCRIPT@"
  nsExec::ExecToStack '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\comic-suite-path.ps1" -Action Install -InstallDir "$INSTDIR"'
  Pop $0
  Pop $1
  ${If} $0 != 0
    MessageBox MB_ICONSTOP "Could not update the current user's PATH: $1"
    Abort
  ${EndIf}
SectionEnd

Section "un.Remove Comic Suite from PATH"
  nsExec::ExecToStack '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\comic-suite-path.ps1" -Action Uninstall -InstallDir "$INSTDIR"'
  Pop $0
  Pop $1
  ${If} $0 != 0
    MessageBox MB_ICONSTOP "Could not update the current user's PATH: $1"
    Abort
  ${EndIf}
SectionEnd
