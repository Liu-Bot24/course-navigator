!include "${__FILEDIR__}\installer-hooks.nsh"

; NSIS itself is x86, so an ARM64 package could otherwise replace a working
; x64 installation. Check before the maintenance page and in silent mode.
!define MUI_CUSTOMFUNCTION_GUIINIT CheckArm64Host
Function CheckArm64Host
  ${IfNot} ${IsNativeARM64}
    MessageBox MB_OK|MB_ICONSTOP "This installer requires Windows on Arm. Please download the Windows x64 installer." /SD IDOK
    SetErrorLevel 1633
    Quit
  ${EndIf}
FunctionEnd

Section -CheckArm64Host
  Call CheckArm64Host
SectionEnd
