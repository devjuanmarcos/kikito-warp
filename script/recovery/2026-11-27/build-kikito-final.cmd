@echo off
call "D:\VSBuildToolsFresh\Common7\Tools\VsDevCmd.bat" -arch=x64 -host_arch=x64
if errorlevel 1 exit /b %errorlevel%
cargo build -p warp --profile rltoda --bin warp-oss --features release_bundle,gui --target x86_64-pc-windows-msvc > "target\kikito-oss-build-final.log" 2>&1
exit /b %errorlevel%
