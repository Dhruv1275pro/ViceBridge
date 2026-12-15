@echo off
rem EN: fixes the 0x887A0005 crash (device removed): NVIDIA shader heap at 1024 MiB. Run once as administrator.
rem PT: corrige o crash 0x887A0005 (perda de dispositivo) da GTX 1660:
rem aumenta o heap de shaders do driver NVIDIA para 1024 MiB (placas de 6 GB).
rem Rode UMA vez: clique com o botao direito > Executar como administrador.
net session >nul 2>&1
if errorlevel 1 (
    echo Clique com o botao direito neste arquivo e escolha "Executar como administrador".
    pause
    exit /b 1
)
"%~dp0bin\ViceBridge.exe" nv-profile --mb 1024 
echo.
echo Conferindo:
"%~dp0bin\ViceBridge.exe" nv-profile
echo.
echo Pronto. Agora abra o aura.cmd normalmente (sem administrador).
pause
