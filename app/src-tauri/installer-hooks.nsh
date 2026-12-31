; Another app may be running Lara's command line or Node.js while Lara is installed or updated. Windows does not let a
; running program be overwritten, but it can be renamed: the running copy is moved aside and deleted next time.
!macro LARA_FREE FOLDER NAME
  Delete "${FOLDER}\${NAME}.*.old"
  ${If} ${FileExists} "${FOLDER}\${NAME}"
    ClearErrors
    Delete "${FOLDER}\${NAME}"
    ${If} ${Errors}
      System::Call 'kernel32::GetTickCount() i .r9'
      Rename "${FOLDER}\${NAME}" "${FOLDER}\${NAME}.$9.old"
    ${EndIf}
  ${EndIf}
  ClearErrors
!macroend

!macro LARA_FREE_ALL
  !insertmacro LARA_FREE "$INSTDIR" "lara-cli.exe"
  !insertmacro LARA_FREE "$INSTDIR\node" "node.exe"
  !insertmacro LARA_FREE "$INSTDIR\agent\node_modules\@anthropic-ai\claude-agent-sdk-win32-x64" "claude.exe"
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro LARA_FREE_ALL
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro LARA_FREE_ALL
!macroend
