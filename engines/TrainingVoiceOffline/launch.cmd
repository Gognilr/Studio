@echo off
setlocal
chcp 65001 >nul
set "PYTHONUTF8=1"
set "PYTHONIOENCODING=utf-8"
set "PYTHONHOME="
set "PYTHONPATH="
"%~dp0runtime\python\python.exe" -I "%~dp0app\cli.py" %*
exit /b %errorlevel%
