!macro NSIS_HOOK_POSTINSTALL
  ; 迁移路径时仅更新已经启用的启动项。
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "PinyinBreak"
  ${If} $0 != ""
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "PinyinBreak" '$\"$INSTDIR\PinyinBreak.exe$\"'
  ${EndIf}
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PinyinBreak" "QuietUninstallString" '$\"$INSTDIR\uninstall.exe$\" /S'
!macroend
