!macro NSIS_HOOK_POSTINSTALL
  IfSilent tools_setup_done
  MessageBox MB_YESNO|MB_ICONQUESTION "Would you like to download NVEncC, FFmpeg and ffprobe now? You can choose individual tools in the setup window." IDNO tools_setup_done
  ExecWait '"$INSTDIR\vsr-studio.exe" --setup-tools' $0
  IntCmp $0 0 tools_setup_done
  MessageBox MB_OK|MB_ICONEXCLAMATION "Tool setup did not finish successfully. You can configure tools from VSR Studio settings."
  tools_setup_done:
!macroend
