@setlocal EnableExtensions EnableDelayedExpansion
@rem Expand the command line after cmd has parsed metacharacters.
@set "cartCommandLine=!CMDCMDLINE:"=!"
@if /i "!cartCommandLine!"=="cmd" goto notice
@if /i "!cartCommandLine!"=="cmd.exe" goto notice
@if /i "!cartCommandLine!"=="!ComSpec!" goto notice
@if /i "!cartCommandLine!"=="!SystemRoot!\System32\cmd.exe" goto notice
@exit /b 0

:notice
@"%~dp0cart-setup-helper.exe" startup-notice
@exit /b 0
