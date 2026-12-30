; Windows entries that Iterum itself made for this person. Records and backups stay unless the person
; ticks the box in the uninstaller.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Iterum"
    DeleteRegKey HKCU "Software\Classes\*\shell\Iterum"
    DeleteRegKey HKCU "Software\Classes\*\shell\IterumVersions"
    DeleteRegKey HKCU "Software\Classes\Directory\shell\Iterum"
    DeleteRegKey HKCU "Software\Classes\.iterum"
    DeleteRegKey HKCU "Software\Classes\Iterum.Backup"
  ${EndIf}
!macroend
