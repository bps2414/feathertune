; NSIS hooks for the Tauri installer (bundle.windows.nsis.installerHooks).
;
; What the stock template already does, and this app relies on:
; - install: Start menu shortcut $SMPROGRAMS\feathertune.lnk carrying the AppUserModelID
;   dev.feathertune.desktop (the bundle identifier, same as smtc.rs APP_ID), so the media flyout
;   shows the app name;
; - uninstall: removes that shortcut and the "Start with Windows" entry (Run key "feathertune");
; - uninstall: a "delete the application data" checkbox, which only clears the folders named after
;   the bundle identifier. The profile lives in %LOCALAPPDATA%\feathertune (main.rs profile_dir),
;   so it is cleared here, and only when the user ticked the checkbox.

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    ; The same two credentials of each other profile: "<user>-<profile id>.<service>", the id being its
    ; folder's name (profiles.rs credential_of).
    FindFirst $0 $1 "$LOCALAPPDATA\feathertune\profiles\*.*"
    ${DoWhile} $1 != ""
      ${If} $1 != "."
      ${AndIf} $1 != ".."
        nsExec::Exec '"$SYSDIR\cmdkey.exe" /delete:lastfm-session-$1.feathertune'
        Pop $2
        nsExec::Exec '"$SYSDIR\cmdkey.exe" /delete:remote-key-$1.feathertune'
        Pop $2
      ${EndIf}
      FindNext $0 $1
    ${Loop}
    FindClose $0
    ; Every profile: the WebView2 data (sign-in), config.toml, Last.fm queue.
    RmDir /r "$LOCALAPPDATA\feathertune"
    ; Last.fm session key and remote device key: Credential Manager entries "<user>.<service>".
    ; Harmless if they do not exist.
    nsExec::Exec '"$SYSDIR\cmdkey.exe" /delete:lastfm-session.feathertune'
    Pop $0
    nsExec::Exec '"$SYSDIR\cmdkey.exe" /delete:remote-key.feathertune'
    Pop $0
  ${EndIf}
!macroend
