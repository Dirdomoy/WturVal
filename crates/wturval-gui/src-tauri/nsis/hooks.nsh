!macro NSIS_HOOK_PREINSTALL
  nsExec::ExecToLog 'powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -Command "try { Invoke-RestMethod -Method Post -Uri http://127.0.0.1:38413/control -Body ''{\"action\":\"shutdown\"}'' -ContentType ''application/json'' -TimeoutSec 1 | Out-Null; Start-Sleep -Milliseconds 300 } catch {}; Stop-Process -Name wturval-daemon -Force -ErrorAction SilentlyContinue"'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::ExecToLog 'powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -Command "try { Invoke-RestMethod -Method Post -Uri http://127.0.0.1:38413/control -Body ''{\"action\":\"shutdown\"}'' -ContentType ''application/json'' -TimeoutSec 1 | Out-Null; Start-Sleep -Milliseconds 300 } catch {}; Stop-Process -Name wturval-daemon -Force -ErrorAction SilentlyContinue"'
!macroend

!macro NSIS_HOOK_POSTINSTALL
  nsExec::ExecToLog 'powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -Command "try { @(''HKLM:\SYSTEM\CurrentControlSet\Enum\USB\VID_256F&PID_C633*\*\Device Parameters'',''HKLM:\SYSTEM\CurrentControlSet\Enum\HID\VID_256F&PID_C633*\*\Device Parameters'') | ForEach-Object { Get-Item $_ -ErrorAction SilentlyContinue } | ForEach-Object { Set-ItemProperty -Path $_.PSPath -Name EnhancedPowerManagementEnabled -Type DWord -Value 0 -ErrorAction SilentlyContinue; Set-ItemProperty -Path $_.PSPath -Name AllowIdleIrpInD3 -Type DWord -Value 0 -ErrorAction SilentlyContinue; Set-ItemProperty -Path $_.PSPath -Name DeviceSelectiveSuspended -Type DWord -Value 0 -ErrorAction SilentlyContinue } } catch {}"'
!macroend
