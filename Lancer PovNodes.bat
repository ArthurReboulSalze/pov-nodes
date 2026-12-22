@echo off
rem Lance PovNodes : exe a la racine (paquet release) ou build local.
if exist "%~dp0pov-nodes.exe" (
    start "" "%~dp0pov-nodes.exe"
) else (
    start "" "%~dp0pov-nodes-rs\target\release\pov-nodes.exe"
)
