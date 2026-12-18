@echo off
setlocal
cd /d "%~dp0" || exit /b 1
set "report=MothRef-UHD-%RANDOM%-%RANDOM%.txt"
echo Starting MothRef. Close the app after testing to finish %report%.
set "RUST_LOG=mothref=info,moth_render=info,wgpu_core=warn,wgpu_hal=warn"
powershell.exe -NoProfile -NonInteractive -Command "$ErrorActionPreference='Stop'; $p=Start-Process -FilePath '.\mothref.exe' -RedirectStandardError $env:report -Wait -PassThru; 'MothRef exit code: {0} (0x{0:X8})' -f $p.ExitCode | Add-Content -LiteralPath $env:report -Encoding UTF8; exit $p.ExitCode"
set "result=%errorlevel%"
powershell.exe -NoProfile -NonInteractive -Command "Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | ForEach-Object { 'GPU: ' + $_.Name + ' driver ' + $_.DriverVersion }; 'Recent Windows Application Error events for mothref.exe (may include older builds):'; Get-WinEvent -FilterHashtable @{LogName='Application';ProviderName='Application Error';Id=1000;StartTime=(Get-Date).AddDays(-14)} -ErrorAction SilentlyContinue | Where-Object { $_.Properties[0].Value -eq 'mothref.exe' } | Select-Object -First 5 | ForEach-Object { $p=$_.Properties; '{0:u} module={1} version={2} exception={3} offset={4}' -f $_.TimeCreated,[IO.Path]::GetFileName($p[3].Value),$p[4].Value,$p[6].Value,$p[7].Value }" >> "%report%"
echo Saved %report% next to mothref.exe.
exit /b %result%
