!include LogicLib.nsh
!define WORKSPACE_MAINTENANCE "${__FILEDIR__}\..\..\.agent\release-sidecars\plan-mcp-x86_64-pc-windows-msvc.exe"

; Embed the new CLI in both installers: never launch an older desktop as a helper.
!macro WorkspaceStopService
  InitPluginsDir
  File /oname=$PLUGINSDIR\workspace-maintenance.exe "${WORKSPACE_MAINTENANCE}"
  nsExec::ExecToStack '"$PLUGINSDIR\workspace-maintenance.exe" stop-service --state "$INSTDIR\data\service"'
  Pop $0
  Pop $1
  ${If} $0 != 0
    DetailPrint "Workspace service shutdown failed: $0 $1"
    MessageBox MB_OK|MB_ICONSTOP "Workspace could not safely stop its Agent service. Close Workspace, stop the service and retry.$\r$\n$1" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro WorkspaceStopService
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro WorkspaceStopService
!macroend
