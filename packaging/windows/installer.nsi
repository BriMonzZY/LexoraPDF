# -*- coding: utf-8 -*-
Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
AllowSkipFiles off
Name "LexoraPDF"
BrandingText "LexoraPDF ${VERSION}  ·  Windows x64"
OutFile "..\..\dist\LexoraPDF-x64-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\LexoraPDF"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\LexoraPDF"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"

VIProductVersion "${VERSION_NUM}"
VIAddVersionKey /LANG=2052 "ProductName" "LexoraPDF"
VIAddVersionKey /LANG=2052 "FileDescription" "LexoraPDF 安装程序"
VIAddVersionKey /LANG=2052 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "LegalCopyright" "Copyright © 2026 BriMonzZY"

!include MUI2.nsh
!include nsDialogs.nsh
!include x64.nsh

!define MUI_ICON "..\..\resources\LexoraPDF.ico"
!define MUI_UNICON "${MUI_ICON}"
!define MUI_PAGE_HEADER_SUBTEXT "仅为当前 Windows 账户安装，也可以在原目录更新。"
!define MUI_DIRECTORYPAGE_TEXT_TOP "请先关闭正在运行的 LexoraPDF。安装后，你可以从开始菜单启动阅读器。"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "已安装 LexoraPDF"
!define MUI_FINISHPAGE_TEXT "从开始菜单启动阅读器后，可以打开随附的 example.pdf 试读。$\r$\n$\r$\n如需卸载，请运行安装目录中的 Uninstall.exe。"
!define MUI_FINISHPAGE_TEXT_LARGE
!define MUI_FINISHPAGE_RUN "$INSTDIR\LexoraPDF.exe"
!define MUI_PAGE_CUSTOMFUNCTION_SHOW ShowAppIcon
!define MUI_PAGE_CUSTOMFUNCTION_DESTROYED FreeAppIcon
!insertmacro MUI_PAGE_FINISH

UninstPage custom un.Confirm un.ReadChoice
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
SetFont /LANG=2052 "Microsoft YaHei UI" 9

Var PreviousDir
Var FinishIcon
Var LocalData
Var ClearCheckbox
Var ClearData

Function ShowAppIcon
    ShowWindow $mui.FinishPage.Image ${SW_HIDE}
    System::Call 'user32::GetSystemMetrics(i 11) i.r1' ; SM_CXICON
    IntOp $1 $1 * 3
    ${NSD_CreateIcon} 29u 14u $1 $1 ""
    Pop $0
    SetCtlColors $0 "${MUI_TEXTCOLOR}" "${MUI_BGCOLOR}"
    LoadAndSetImage /EXERESOURCE /RESIZETOFIT $0 ${IMAGE_ICON} 0 103 $FinishIcon
FunctionEnd

Function FreeAppIcon
    ${NSD_FreeIcon} $FinishIcon
FunctionEnd

!macro Fail Message
    MessageBox MB_OK|MB_ICONSTOP "${Message}" /SD IDOK
    SetErrorLevel 2
    Abort
!macroend

; Never follow a junction to somebody else's files during upgrades or removal.
!macro CheckDirectory Path
    System::Call 'kernel32::GetFileAttributesW(w "${Path}") i.r0'
    ${If} $0 != -1
    ${AndIf} $0 & 0x400
        !insertmacro Fail "为保护文件，无法操作链接目录。$\r$\n${Path}"
    ${EndIf}
!macroend

; Probe for a running reader without truncating files or killing any processes.
!macro CheckClosed Path
    ${If} ${FileExists} "${Path}"
        System::Call 'kernel32::CreateFileW(w "${Path}", i 0x40000000, i 0, p 0, i 3, i 0, p 0) p.r0'
        ${If} $0 == -1
            !insertmacro Fail "文件正在使用或无法写入。请关闭所有 LexoraPDF 窗口后重试。$\r$\n${Path}"
        ${EndIf}
        System::Call 'kernel32::CloseHandle(p r0)'
    ${EndIf}
!macroend

!macro CheckInstallDir
    !insertmacro CheckDirectory "$INSTDIR"
    !insertmacro CheckDirectory "$INSTDIR\licenses"
    !insertmacro CheckDirectory "$INSTDIR\licenses\pdfium"
    !insertmacro CheckClosed "$INSTDIR\LexoraPDF.exe"
    !insertmacro CheckClosed "$INSTDIR\pdfium.dll"
!macroend

Function .onInit
    ${Unless} ${RunningX64}
        !insertmacro Fail "LexoraPDF 需要 Windows x64。"
    ${EndUnless}
    SetShellVarContext current
    ReadRegStr $PreviousDir HKCU "${UNINSTALL_KEY}" "InstallLocation"
FunctionEnd

!macro CheckFile Item
    ${If} ${FileExists} "$INSTDIR\${Item}"
        !insertmacro Fail "目标文件已存在，请选择其他安装目录。$\r$\n$INSTDIR\${Item}"
    ${EndIf}
!macroend

!macro InstallFile Item
    File "/oname=$INSTDIR\${Item}" "..\..\dist\LexoraPDF-x64\${Item}"
!macroend

!macro RemoveFile Item
    Delete "$INSTDIR\${Item}"
!macroend

!macro PackageFiles Action
    !include "${MANIFEST}"
!macroend

Section "LexoraPDF" App
    ${If} $PreviousDir == ""
        !insertmacro CheckFile "Uninstall.exe"
        !insertmacro PackageFiles CheckFile
    ${ElseIf} $PreviousDir != $INSTDIR
        !insertmacro Fail "请在原目录更新 LexoraPDF。如需更换目录，请先卸载原版本。$\r$\n$PreviousDir"
    ${EndIf}
    !insertmacro CheckInstallDir
    ClearErrors
    SetOutPath "$INSTDIR"
    CreateDirectory "$INSTDIR\licenses\pdfium"
    !insertmacro PackageFiles InstallFile
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    ${If} ${Errors}
        !insertmacro Fail "无法写入程序文件，请检查安装目录的写入权限。"
    ${EndIf}

    CreateShortcut "$SMPROGRAMS\LexoraPDF.lnk" "$INSTDIR\LexoraPDF.exe"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "LexoraPDF"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "BriMonzZY"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\LexoraPDF.exe,0"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
    SectionGetSize ${App} $0
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0
    ${If} ${Errors}
        !insertmacro Fail "无法创建开始菜单快捷方式或登记卸载信息。请重新运行安装程序。"
    ${EndIf}
SectionEnd

Function un.onInit
    SetShellVarContext current
    ReadRegStr $PreviousDir HKCU "${UNINSTALL_KEY}" "InstallLocation"
    ${If} $PreviousDir != $INSTDIR
        !insertmacro Fail "请从当前账户的 LexoraPDF 安装目录运行卸载程序。"
    ${EndIf}
    ; Match reader-store and reader-ai, including an isolated Windows profile.
    ReadEnvStr $LocalData "LOCALAPPDATA"
    StrCpy $ClearData ${BST_UNCHECKED}
FunctionEnd

Function un.Confirm
    !insertmacro MUI_HEADER_TEXT "卸载 LexoraPDF" "请先关闭所有 LexoraPDF 窗口。"
    nsDialogs::Create 1018
    Pop $0
    ${If} $0 == error
        Abort
    ${EndIf}
    ${NSD_CreateLabel} 0 0 100% 12u "将移除以下目录中的程序文件和开始菜单快捷方式。"
    Pop $0
    ${NSD_CreateLabel} 0 14u 100% 24u "$INSTDIR"
    Pop $0
    ${NSD_CreateCheckBox} 0 44u 100% 14u "同时清除当前账户的所有 LexoraPDF 用户数据(&D)"
    Pop $ClearCheckbox
    ${NSD_CreateLabel} 0 63u 100% 32u "默认保留阅读历史、进度、设置和已保存的 API 密钥。安装版与便携版共用这些数据。清除后无法恢复。你的 PDF 文档会保留。"
    Pop $0
    ${NSD_CreateLabel} 0 99u 100% 12u "用户数据目录"
    Pop $0
    ${NSD_CreateLabel} 0 113u 100% 26u "$LocalData\LexoraPDF"
    Pop $0
    nsDialogs::Show
FunctionEnd

Function un.ReadChoice
    ${NSD_GetState} $ClearCheckbox $ClearData
    ${If} $ClearData == ${BST_CHECKED}
        MessageBox MB_YESNO|MB_DEFBUTTON2|MB_ICONEXCLAMATION \
            "确定永久清除当前账户的全部 LexoraPDF 数据并卸载吗？$\r$\n这也会清除便携版的历史、设置和密钥。" IDYES confirmed
        Abort
        confirmed:
    ${EndIf}
FunctionEnd

Function un.RemoveData
    GetFullPathName $0 "$LocalData"
    ${If} $LocalData == ""
    ${OrIf} $LocalData != $0
        !insertmacro Fail "无法确定用户数据目录，已停止卸载。"
    ${EndIf}
    StrCpy $1 "$LocalData\LexoraPDF"
    !insertmacro CheckDirectory "$1"
    !insertmacro CheckDirectory "$1\credentials"
    !insertmacro CheckClosed "$1\history.sqlite3"
    ClearErrors
    ; Keep the previous product's database intact without restoring it on reinstall.
    ${If} ${FileExists} "$LocalData\PDFReader\history.sqlite3"
        CreateDirectory "$1"
        FileOpen $0 "$1\.skip-legacy-import" a
        ${If} ${Errors}
            !insertmacro Fail "无法阻止旧版历史记录再次导入，已停止卸载。"
        ${EndIf}
        FileClose $0
    ${Else}
        Delete "$1\.skip-legacy-import"
    ${EndIf}
    Delete "$1\history.sqlite3"
    Delete "$1\history.sqlite3-wal"
    Delete "$1\history.sqlite3-shm"
    Delete "$1\history.sqlite3-journal"
    Delete "$1\credentials\key-*.dpapi"
    ${If} ${Errors}
        !insertmacro Fail "未能清除全部用户数据。请关闭占用文件的程序，检查目录权限后重试。$\r$\n$1"
    ${EndIf}
    RMDir "$1\credentials"
    RMDir "$1"
FunctionEnd

Section "Uninstall"
    !insertmacro CheckInstallDir
    ${If} $ClearData == ${BST_CHECKED}
        Call un.RemoveData
    ${EndIf}
    ClearErrors
    !insertmacro PackageFiles RemoveFile
    Delete "$SMPROGRAMS\LexoraPDF.lnk"
    ${If} ${Errors}
        !insertmacro Fail "未能移除全部程序文件。请关闭占用文件的程序后重试。"
    ${EndIf}
    Delete "$INSTDIR\Uninstall.exe"
    ${If} ${Errors}
        !insertmacro Fail "无法删除卸载程序，请关闭占用该文件的程序后重试。"
    ${EndIf}
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
    RMDir "$INSTDIR\licenses\pdfium"
    RMDir "$INSTDIR\licenses"
    RMDir "$INSTDIR"
SectionEnd
