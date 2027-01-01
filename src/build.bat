@echo off
chcp 65001 >nul
cd /d "%~dp0"

rem Spypaper açıkken Windows exe dosyasını kilitler ve yeni exe yazılamaz.
tasklist /fi "imagename eq Spypaper.exe" 2>nul | find /i "Spypaper.exe" >nul
if not errorlevel 1 (
  echo.
  echo HATA: Spypaper şu an açık. Önce Spypaper'ı tamamen kapatın
  echo ^(Görev çubuğunda ya da Görev Yöneticisi'nde Spypaper.exe kalmasın^), sonra tekrar çalıştırın.
  echo.
  pause
  exit /b 1
)

rem Google Drive istemci bilgileri depoda tutulmaz; varsa exe'ye eklenir (bkz. core/gdrive.py).
set "EXTRA="
if exist "gdrive_client.json" set "EXTRA=--add-data gdrive_client.json;."
if not exist "gdrive_client.json" (
  echo.
  echo UYARI: gdrive_client.json bu klasörde yok. Bu exe'de Google Drive yedeği ÇALIŞMAZ.
  echo Yayınlamadan önce dosyayı src klasörüne geri koyup yeniden derleyin.
  echo Yine de derlemek için bir tuşa basın, vazgeçmek için pencereyi kapatın.
  echo.
  pause
)

uv run --python 3.12 --with pyinstaller --with nbtlib --with pyside6 --with psutil --with pyyaml --with segno --with soundfile pyinstaller --clean -y --noconsole --onefile --collect-all nbtlib --collect-all _soundfile_data --collect-binaries numpy --collect-submodules numpy._core --hidden-import numpy._core._multiarray_umath --name Spypaper --add-data "locales;locales" --add-data "legal;legal" --add-data "ui/icons;ui/icons" --add-data "ui/assets;ui/assets" --add-data "remote_web;remote_web" --icon "ui/assets/spypaper.ico" %EXTRA% ^
  --exclude-module PySide6.QtPdf --exclude-module PySide6.QtPdfWidgets ^
  --exclude-module PySide6.Qt3DCore --exclude-module PySide6.QtMultimedia --exclude-module PySide6.QtCharts ^
  main.py
if errorlevel 1 (
  echo.
  echo DERLEME BAŞARISIZ. Yukarıdaki son hata satırlarına bakın; exe güncellenmedi.
  echo.
  pause
  exit /b 1
)

echo.
echo Bitti: %~dp0dist\Spypaper.exe
for %%F in ("dist\Spypaper.exe") do echo Oluşturulma: %%~tF  Boyut: %%~zF bayt
echo (config.json, Translation ve Icons exenin yanında durur; eski dist klasöründen kopyalayın.)
pause
