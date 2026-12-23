; Agents that run keep mouse-alerts-hook.exe in use, so it can't be written over. It can be renamed.
!macro NSIS_HOOK_PREINSTALL
  ; First, for the user can still cancel here.
  !insertmacro CheckIfAppIsRunning "${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  Delete "$INSTDIR\hook-old-*.exe"
  Push $0
  System::Call 'kernel32::GetTickCount()i.r0'
  Rename "$INSTDIR\mouse-alerts-hook.exe" "$INSTDIR\hook-old-$0.exe"
  Pop $0
  ClearErrors
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  Delete "$INSTDIR\hook-old-*.exe"
!macroend
