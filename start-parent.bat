@echo off
setlocal
cd /d "%~dp0"

set "SERVER_HOST=8.138.196.29"
set "SSH_USER=root"
if not "%~1"=="" set "SSH_USER=%~1"
set "LOCAL_PORT=8765"

netstat -ano | findstr /R /C:"127\.0\.0\.1:%LOCAL_PORT% .*LISTENING" >nul 2>&1
if not errorlevel 1 (
    echo [PinyinBreak] Port %LOCAL_PORT% is already in use.
    echo [PinyinBreak] Please close any existing local parent.py / start-parent.bat window first, then try again.
    pause
    exit /b 1
)

echo [PinyinBreak] Connecting to cloud parent dashboard (%SSH_USER%@%SERVER_HOST%)...
echo [PinyinBreak] Enter SSH password if prompted. Browser will open automatically once connected.
echo [PinyinBreak] Keep this window open while using the dashboard. Press Ctrl+C to disconnect.
echo.

start "" /b powershell -NoProfile -WindowStyle Hidden -Command "for ($i=0; $i -lt 120; $i++) { try { $c = New-Object Net.Sockets.TcpClient('127.0.0.1', %LOCAL_PORT%); $c.Close(); Start-Process 'http://127.0.0.1:%LOCAL_PORT%'; break } catch { Start-Sleep -Milliseconds 500 } }"

ssh -N -o ExitOnForwardFailure=yes -o ServerAliveInterval=30 -o ServerAliveCountMax=3 -L 127.0.0.1:%LOCAL_PORT%:127.0.0.1:8765 %SSH_USER%@%SERVER_HOST%

if errorlevel 1 (
    echo.
    echo [PinyinBreak] SSH tunnel closed or failed to connect.
    pause
)
