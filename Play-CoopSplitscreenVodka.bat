@echo off
setlocal
if not exist "%~dp0runtime\coop-splitscreen-vodka-launcher.exe" (
    >&2 echo CoopSplitscreenVodka launcher is missing from the runtime folder.
    exit /b 1
)
"%~dp0runtime\coop-splitscreen-vodka-launcher.exe" %*
exit /b %ERRORLEVEL%
