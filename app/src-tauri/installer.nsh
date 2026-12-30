; Windows entries that Iterum itself made for this person. Records and backups stay unless the person
; ticks the box in the uninstaller.
; A virus scanner can hold a program for a moment, and then deleting it once is not enough. After ten
; seconds Windows gets the rest to do when it starts next.
!macro ITERUM_DELETE FILE
  StrCpy $R9 0
  ${DoWhile} ${FileExists} "$INSTDIR\${FILE}"
    ClearErrors
    Delete "$INSTDIR\${FILE}"
    ${IfNot} ${Errors}
      ${ExitDo}
    ${EndIf}
    IntOp $R9 $R9 + 1
    ${If} $R9 > 20
      Delete /REBOOTOK "$INSTDIR\${FILE}"
      ${ExitDo}
    ${EndIf}
    Sleep 500
  ${Loop}
!macroend
!macro NSIS_HOOK_POSTUNINSTALL
  !insertmacro ITERUM_DELETE "iterum.exe"
  !insertmacro ITERUM_DELETE "iterum-cli.exe"
  !insertmacro ITERUM_DELETE "iterum-helper.exe"
  !insertmacro ITERUM_DELETE "iterum-recover.exe"
  RMDir "$INSTDIR"
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Iterum"
    DeleteRegKey HKCU "Software\Classes\*\shell\Iterum"
    DeleteRegKey HKCU "Software\Classes\*\shell\IterumVersions"
    DeleteRegKey HKCU "Software\Classes\Directory\shell\Iterum"
    DeleteRegKey HKCU "Software\Classes\.iterum"
    DeleteRegKey HKCU "Software\Classes\Iterum.Backup"
  ${EndIf}
!macroend
