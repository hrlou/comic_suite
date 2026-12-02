Var ComicSuitePowerShell

!macro ComicSuiteSelectPowerShell
  StrCpy $ComicSuitePowerShell "$SYSDIR\WindowsPowerShell\v1.0\powershell.exe"
  !if "${ARCH}" == "x64"
    ${If} ${RunningX64}
      StrCpy $ComicSuitePowerShell "$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe"
    ${EndIf}
  !else if "${ARCH}" == "arm64"
    ${If} ${RunningX64}
      StrCpy $ComicSuitePowerShell "$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe"
    ${EndIf}
  !endif
!macroend

!macro ComicSuiteInstallIntegration
  !insertmacro ComicSuiteSelectPowerShell
  nsExec::ExecToStack '"$ComicSuitePowerShell" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\comic-suite-path.ps1" -Action Install -InstallDir "$INSTDIR"'
  Pop $0
  Pop $1
  ${If} $0 != 0
    DetailPrint "Could not update the current user's PATH: $1"
    SetErrorLevel 1
    IfSilent +2
      MessageBox MB_ICONEXCLAMATION "Comic Suite was installed, but PATH could not be updated: $1"
  ${EndIf}

  nsExec::ExecToStack '"$ComicSuitePowerShell" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\comic-suite-thumbnail.ps1" -DllPath "$INSTDIR\comic_explorer_thumbnail.dll"'
  Pop $0
  Pop $1
  ${If} $0 != 0
    DetailPrint "Could not register CBZ and CB7 thumbnails: $1"
    SetErrorLevel 1
    IfSilent +2
      MessageBox MB_ICONEXCLAMATION "Comic Suite was installed, but CBZ and CB7 thumbnails could not be registered: $1"
  ${EndIf}
!macroend

!macro ComicSuiteUninstallIntegration
  !insertmacro ComicSuiteSelectPowerShell
  nsExec::ExecToStack '"$ComicSuitePowerShell" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\comic-suite-thumbnail.ps1" -Unregister -DllPath "$INSTDIR\comic_explorer_thumbnail.dll"'
  Pop $0
  Pop $1
  ${If} $0 != 0
    DetailPrint "Could not unregister CBZ and CB7 thumbnails: $1"
    SetErrorLevel 1
    IfSilent +2
      MessageBox MB_ICONSTOP "Uninstallation stopped because CBZ and CB7 thumbnail registration could not be removed: $1"
    Abort
  ${EndIf}

  nsExec::ExecToStack '"$ComicSuitePowerShell" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\comic-suite-path.ps1" -Action Uninstall -InstallDir "$INSTDIR"'
  Pop $0
  Pop $1
  ${If} $0 != 0
    DetailPrint "Could not update the current user's PATH: $1"
    SetErrorLevel 1
    IfSilent +2
      MessageBox MB_ICONEXCLAMATION "The Comic Suite PATH entry could not be removed: $1"
  ${EndIf}
!macroend
