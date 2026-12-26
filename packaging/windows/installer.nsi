Unicode true
RequestExecutionLevel user
SetCompressor /SOLID lzma
!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include x64.nsh

!define PRODUCT "{{product_name}}"
!define VERSION "{{version}}"
; A backslash right before two braces makes the packager keep the braces as text. Setups up to
; 2.7.2 did that: they left this key behind, and their uninstall kept every file but two.
!define STRAYKEY "Software\{{manufacturer}}"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"

Name "${PRODUCT}"
OutFile "{{out_file}}"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT}"
VIProductVersion "{{version_with_build}}"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "FileDescription" "{{short_description}}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Suraj Mandal"
!define MUI_ICON "{{installer_icon}}"
!define MUI_UNICON "{{installer_icon}}"
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\hushpen.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  ; NSIS removes /D from $CMDLINE and replaces invalid destinations with its default.
  System::Call 'kernel32::GetCommandLineW() w.r0'
  ClearErrors
  ${GetOptions} $0 "/D=" $1
  ${IfNot} ${Errors}
    ${If} ${FileExists} "$1"
      ${IfNot} ${FileExists} "$1\*.*"
        SetErrorLevel 1
        Abort
      ${EndIf}
    ${EndIf}
  ${EndIf}
  SetShellVarContext current
  SetRegView 64
  ${If} $INSTDIR == "$LOCALAPPDATA\Programs\${PRODUCT}"
    ReadRegStr $0 HKCU "${UNINSTKEY}" "InstallLocation"
    ${If} $0 != ""
      StrCpy $INSTDIR $0
    ${EndIf}
  ${EndIf}
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Hushpen requires 64-bit Windows." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  ; The programs are built for AVX2 (.cargo/config.toml) and would crash at start without it.
  ; 40 is PF_AVX2_INSTRUCTIONS_AVAILABLE. Arm PCs emulate it for x64 but not for this setup.
  ${If} ${IsNativeAMD64}
    System::Call 'kernel32::IsProcessorFeaturePresent(i 40) i .r0'
    ${If} $0 = 0
      MessageBox MB_ICONSTOP "Hushpen requires a processor with AVX2. Most processors made since 2015 have it." /SD IDOK
      SetErrorLevel 1
      Abort
    ${EndIf}
  ${EndIf}
FunctionEnd

; Waits up to 10 seconds for a program to stop.
!macro WaitForExit EXE
  StrCpy $1 0
  ${Do}
    nsis_tauri_utils::FindProcess "${EXE}"
    Pop $0
    ${If} $0 <> 0
    ${OrIf} $1 >= 50
      ${ExitDo}
    ${EndIf}
    Sleep 200
    IntOp $1 $1 + 1
  ${Loop}
!macroend

!macro CheckApp
  nsis_tauri_utils::FindProcess "hushpen.exe"
  Pop $0
  ${If} $0 = 0
    IfSilent +2
    MessageBox MB_ICONSTOP "Close Hushpen before you continue."
    SetErrorLevel 2
    Abort
  ${EndIf}
  ; The workers stop just after the app does, and Windows locks a program that still runs.
  !insertmacro WaitForExit "hushpen-asr.exe"
  !insertmacro WaitForExit "hushpen-llm.exe"
  !insertmacro WaitForExit "hushpen-tts.exe"
!macroend

; An update writes every file as NAME.new first. Only when all are there does each one take its
; place, and NAME.old waits for the last one. A failure puts the old version back whole, so a
; locked file or a full disk never leaves programs of two versions. $R9 is 1 after a failure.
!macro EachFile ACTION
  !insertmacro ${ACTION} "hushpen.exe"
  {{#each resources}}
  !insertmacro ${ACTION} "{{this}}"
  {{/each}}
  {{#each binaries}}
  !insertmacro ${ACTION} "{{this}}"
  {{/each}}
!macroend

!macro DeleteFile NAME
  Delete "$INSTDIR\${NAME}"
!macroend

!macro DeleteNew NAME
  Delete "$INSTDIR\${NAME}.new"
!macroend

!macro DeleteOld NAME
  Delete "$INSTDIR\${NAME}.old"
!macroend

; Tries for 2 seconds: a virus scan may hold a file that was just written.
!macro Move FROM TO
  StrCpy $1 0
  ${Do}
    ClearErrors
    Rename "$INSTDIR\${FROM}" "$INSTDIR\${TO}"
    ${IfNot} ${Errors}
      ${ExitDo}
    ${EndIf}
    IntOp $1 $1 + 1
    ${If} $1 >= 10
      StrCpy $R9 1
      ${ExitDo}
    ${EndIf}
    Sleep 200
  ${Loop}
!macroend

!macro Swap NAME
  ${If} $R9 = 0
  ${AndIf} ${FileExists} "$INSTDIR\${NAME}"
    !insertmacro Move "${NAME}" "${NAME}.old"
  ${EndIf}
  ${If} $R9 = 0
    !insertmacro Move "${NAME}.new" "${NAME}"
    ${If} $R9 = 0
      IntOp $R8 $R8 + 1
    ${EndIf}
  ${EndIf}
!macroend

!macro Undo NAME
  ; Swap stops at the first failure. Remove exactly the files already installed,
  ; including any that had no previous version. The last backup may still need
  ; restoring if its replacement failed to move into place.
  ${If} $R8 > 0
    Delete "$INSTDIR\${NAME}"
    IntOp $R8 $R8 - 1
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\${NAME}.old"
    Rename "$INSTDIR\${NAME}.old" "$INSTDIR\${NAME}"
  ${EndIf}
!macroend

Section Install
  !insertmacro CheckApp
  SetOverwrite try
  ClearErrors
  SetOutPath "$INSTDIR"
  ${If} ${Errors}
    SetErrorLevel 1
    Abort
  ${EndIf}
  !insertmacro EachFile DeleteOld
  ClearErrors
  StrCpy $R8 0
  StrCpy $R9 0
  File /a "/oname=hushpen.exe.new" "{{main_binary_path}}"
  {{#each resources}}
  File /a "/oname={{this}}.new" "{{@key}}"
  {{/each}}
  {{#each binaries}}
  File /a "/oname={{this}}.new" "{{@key}}"
  {{/each}}
  ${If} ${Errors}
    StrCpy $R9 1
  ${EndIf}
  !insertmacro EachFile Swap
  ${If} $R9 <> 0
    !insertmacro EachFile Undo
    !insertmacro EachFile DeleteNew
    SetErrorLevel 1
    Abort
  ${EndIf}
  !insertmacro EachFile DeleteOld
  DeleteRegKey HKCU "${STRAYKEY}"
  ClearErrors
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateDirectory "$SMPROGRAMS\${PRODUCT}"
  CreateShortcut "$SMPROGRAMS\${PRODUCT}\${PRODUCT}.lnk" "$INSTDIR\hushpen.exe"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "{{manufacturer}}"
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" "$INSTDIR\hushpen.exe"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" $0
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
  ${If} ${Errors}
    SetErrorLevel 1
    Abort
  ${EndIf}
SectionEnd

Section Uninstall
  SetShellVarContext current
  SetRegView 64
  !insertmacro CheckApp
  !insertmacro EachFile DeleteOld
  ClearErrors
  !insertmacro EachFile DeleteFile
  Delete "$INSTDIR\uninstall.exe"
  ${If} ${Errors}
    SetErrorLevel 1
    Abort
  ${EndIf}
  ; Windows keeps a folder that a program is in.
  SetOutPath "$TEMP"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${PRODUCT}\${PRODUCT}.lnk"
  RMDir "$SMPROGRAMS\${PRODUCT}"
  ; "Open at login" writes this value. Keep one that starts another copy.
  ReadRegStr $0 HKCU "${RUNKEY}" "${PRODUCT}"
  ${If} $0 == '"$INSTDIR\hushpen.exe" --hidden'
    DeleteRegValue HKCU "${RUNKEY}" "${PRODUCT}"
  ${EndIf}
  DeleteRegKey HKCU "${UNINSTKEY}"
SectionEnd
