@echo off
call "%~dp0launch.cmd" selftest
if errorlevel 1 (echo SELFTEST FAILED. Give the error to WorkBuddy.) else (echo SELFTEST PASSED. Ready for local audio.)
pause
