; DSH Browser App Shell — NSIS 安装钩子
;
; 【为什么存在】
;   安装完成后要检查环境（装 Node、下内核），这由主程序的 --first-run 模式做。
;   主程序已有「读内核 engines / 检查 Node」能力，不必另写 install.exe。
;
; 【为什么用 Exec 而不是 ExecWait】
;   首次运行要下载内核（1.3GB），可能十几分钟。
;   ExecWait 会让安装程序卡在那里，用户以为死了。
;   Exec 立即返回，安装程序正常结束，主程序在后台继续。

!macro NSIS_HOOK_POSTINSTALL
  ; 安装完成后调起首次运行引导
  Exec '"$INSTDIR\dsh-local-shell.exe" --first-run'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; 卸载前：询问是否保留数据目录
  ;
  ; 【为什么必须问】实测发现 Tauri 默认卸载会保留 runtime/ 和 workspaces/
  ; 且不询问，用户不知道数据还在。这里明确问一次。
  ;
  ; 【NSIS 语法坑】MessageBox 不支持反斜杠续行，必须写在一行里。
  MessageBox MB_YESNO|MB_ICONQUESTION "是否保留数据目录？$\r$\n选择「是」保留 data/ 与 workspaces/（下次安装可继续用）；选择「否」一并删除。" IDYES keep_data

  ; 删除数据目录（用户选了「否」）
  RMDir /r "$INSTDIR\data"
  RMDir /r "$INSTDIR\workspaces"
  RMDir /r "$INSTDIR\runtime"

  keep_data:
    ; 保留：什么都不做，卸载程序只删程序文件
!macroend