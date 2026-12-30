# Сборка из исходников

## 1. Что нужно

- Windows 10/11 x64.
- Rust с целевой платформой `x86_64-pc-windows-gnu` и MinGW-w64 (`gcc`, `ar`, `windres`) в `PATH` — именно так собрана эта версия; MSVC-сборка возможна после удаления `.cargo/config.toml` и `build.rs`-ветки windres (или установки `windres` в PATH).
- Python 3.10+ на машине сборки — **только** для `pip download` колёс зависимостей (`tools/scripts/fetch-deps.ps1`). В готовом приложении системный Python не используется.
- PowerShell 5.1+ (в комплекте с Windows).

В проекте уже есть `.cargo/config.toml`:

```toml
[build]
target = "x86_64-pc-windows-gnu"

[target.x86_64-pc-windows-gnu]
ar = "x86_64-w64-mingw32-ar"
rustflags = ["-C", "target-feature=+crt-static"]
```

Статическая CRT (`+crt-static`) избавляет от зависимости от `libgcc_s_seh-1.dll`/`libwinpthread-1.dll` на целевой машине. `build.rs` компилирует `assets/app.rc` (иконка exe + манифест DPI) через `windres`; если `windres` не найден, сборка продолжится без встроенной иконки exe (иконка окна всё равно задаётся из кода).

### Portable-тулчейн (как на машине разработки)

В `tools/scripts/build.ps1` и `run-tests.ps1` предусмотрен fallback: если `cargo` не найден в `PATH`, используется переменная `TINYTUYA_UI_TOOLCHAIN`, а затем путь по умолчанию, прописанный в скриптах для машины разработки (каталог portable-тулчейна с `cargo\bin`, `rustup`, `mingw64\mingw64\bin`). На другой машине укажите свой путь:

```powershell
$env:TINYTUYA_UI_TOOLCHAIN = "D:\toolchains\rust-gnu"
```

### Если Rust не установлен

```powershell
# rustup + GNU-тулчейн
winget install Rustlang.Rustup
rustup toolchain install stable-x86_64-pc-windows-gnu
rustup default stable-x86_64-pc-windows-gnu
# MinGW-w64 (например, winlibs или MSYS2) — нужны gcc, ar, windres в PATH
```

## 2. Зависимости для `components.zip`

`tools/downloads/` (не входит в архив исходников; скачивается скриптом):

- `python-embed.zip` — `python-3.12.10-embed-amd64.zip` с python.org;
- `wheels/` — колёса `cp312 win_amd64`:
  - `tinytuya-1.22.0-py3-none-any.whl`
  - `requests`, `urllib3`, `certifi`, `charset_normalizer`, `idna`, `colorama`
  - `cryptography`, `cffi`, `pycparser`

Скачать заново:

```powershell
powershell -ExecutionPolicy Bypass -File tools\scripts\fetch-deps.ps1
```

Скрипт использует `python -m pip download --only-binary=:all: --platform win_amd64 --python-version 3.12 --implementation cp --abi cp312`. Чтобы обновить встроенную версию tinytuya, измените `-TinyTuyaVersion` (или версию в `fetch-deps.ps1`) и пересоберите runtime; при необходимости обновите `prepare-runtime.ps1`/документацию.

## 3. Скрипты

### `tools/scripts/prepare-runtime.ps1`

Создаёт `tools/build/runtime-stage/` и `tools/build/components.zip`:

1. Распаковывает `python-embed.zip`.
2. Распаковывает все `*.whl` из `wheels/` в `runtime-stage/Lib/site-packages` (включая `.dist-info`).
3. Удаляет `__pycache__`.
4. Копирует Python-мост `src/bridge/tinytuya_ui_bridge/*.py` в `runtime-stage/bridge/tinytuya_ui_bridge/`.
5. Перезаписывает `python312._pth`:
   ```
   python312.zip
   .
   Lib\site-packages
   bridge
   import site
   ```
6. Проверяет запуск: `python.exe -c "import tinytuya, requests, cryptography, colorama, tinytuya_ui_bridge; ..."`.
7. Упаковывает `runtime-stage` в `components.zip` (оптимальное сжатие, ~15.7 МБ, ~387 файлов).

Структура `components.zip` (в корне):

```
python.exe, pythonw.exe, python312.dll, python3.dll, vcruntime140*.dll, *.pyd, python312.zip, python312._pth, LICENSE.txt
Lib/site-packages/   tinytuya/, requests/, cryptography/, colorama/, cffi/, ... , *.dist-info/
bridge/tinytuya_ui_bridge/   __init__.py, __main__.py, info.py, cloud_ops.py, local_ops.py, schema.py, exchange.py, errors.py, tinytuya_loader.py
```

### `tools/scripts/build.ps1`

Параметры: `-Release`, `-Run`, `-SkipRuntime`, `-SkipPackage`, `-Package`.

1. Находит `cargo` (PATH или portable-тулчейн).
2. Если не `-SkipRuntime` — запускает `prepare-runtime.ps1`.
3. `cargo build` / `cargo build --release` из `src/app` с `CARGO_TARGET_DIR=<корень>\target`.
4. Для `-Release` (или `-Package`) вызывает `package-release.ps1 -SkipBuild -SkipRuntime`; для debug-сборки просто копирует exe и `components.zip` в `app\`.
5. `-Run` запускает `app\TinyTuyaUI.exe`.

### `tools/scripts/package-release.ps1`

1. Читает версию из `src/app/Cargo.toml`.
2. Создаёт `release/TinyTuyaUI-<версия>-win64/`:
   - `TinyTuyaUI.exe` (переименованный `tinytuya_ui.exe` из release-сборки);
   - `components.zip`;
   - `VERSION`;
   - `README.md`, `CHANGELOG.md`, `LICENSE`;
   - `docs/` (вся документация и скриншоты);
   - `licenses/`: `TinyTuyaUI-LICENSE.txt`, `Python-LICENSE.txt`, `Inter-OFL.txt`, `JetBrainsMono-OFL.txt`, лицензии и `METADATA` из `.dist-info` Python-пакетов, `THIRD_PARTY_NOTICES.txt`.
3. Упаковывает в `dist/TinyTuyaUI-<версия>-win64.zip`.
4. Если не `-SkipSourceZip`: собирает `release/TinyTuyaUI-<версия>-source/` (README, CHANGELOG, LICENSE, .gitignore, docs, src, tests, tools/scripts) и упаковывает в `dist/TinyTuyaUI-<версия>-source.zip`. В архив исходников не входят `target/`, `tools/build/`, `tools/downloads/`, `app/`, `release/`, `dist/` — зависимости для сборки скачиваются `fetch-deps.ps1`.
5. Пишет `dist/SHA256SUMS.txt` (строка `<sha256>  TinyTuyaUI-<версия>-win64.zip`).
6. Полностью заменяет `app/` содержимым релизной папки — это готовая к запуску и тестированию копия.

### `tools/scripts/run-tests.ps1`

Запускает `cargo test` и Python-тесты моста на встроенном Python (`tools/build/runtime-stage/python.exe`) без venv: скрипт добавляет `src/bridge` и `tests` в `sys.path` и запускает `unittest discover`.

### `tools/scripts/make-icon.py`

Генерирует `src/app/assets/app.ico` (PNG-кадры 16–256 px) тем же алгоритмом, что рисует иконку окна в `icon.rs`. Запускается вручную при изменении иконки; результат уже лежит в репозитории.

### `tools/scripts/fetch-deps.ps1`

Скачивает `python-embed.zip` и колёса. Требует системный Python с pip.

## 4. Полная пересборка с нуля

```powershell
cd <папка проекта>
powershell -ExecutionPolicy Bypass -File tools\scripts\fetch-deps.ps1
powershell -ExecutionPolicy Bypass -File tools\scripts\build.ps1 -Release
powershell -ExecutionPolicy Bypass -File tools\scripts\run-tests.ps1
```

Ожидаемые артефакты:

```
dist\TinyTuyaUI-0.1.0-win64.zip
dist\TinyTuyaUI-0.1.0-source.zip
dist\SHA256SUMS.txt
app\TinyTuyaUI.exe, app\components.zip, app\docs\, app\licenses\, app\VERSION, app\README.md
```

## 5. Ручная сборка без скриптов

```powershell
$env:CARGO_TARGET_DIR = "<папка проекта>\target"
cd "<папка проекта>\src\app"
cargo build --release
# exe: <папка проекта>\target\x86_64-pc-windows-gnu\release\tinytuya_ui.exe
# рядом с ним или в app\ нужен components.zip; можно указать TINYTUYA_UI_COMPONENTS=<путь к components.zip>
```

Для запуска debug-сборки из `target\...\debug\tinytuya_ui.exe` без копирования в `app\` задайте `TINYTUYA_UI_COMPONENTS=<корень>\tools\build\components.zip` или `release\components.zip` (поиск также проверяет несколько относительных путей рядом с exe).

## 6. Особенности сборки

- **Иконка exe**: `windres -I assets -i assets/app.rc -o app_res.o`, объектный файл передаётся линкеру через `cargo:rustc-link-arg`. Если `windres` отсутствует, в логе будет предупреждение `building without the embedded icon`, иконка окна при этом останется.
- **Шрифты** встроены через `include_bytes!` (Inter Regular/Medium/SemiBold/Bold, JetBrains Mono Regular/Medium) — ~2.6 МБ исходников, сжатие LTO даёт компактный exe.
- **Демо-данные и словарь DP** встроены строками (`include_str!`) из `src/app/resources/`.
- **Cargo.lock** зафиксирован; для воспроизводимой сборки не удаляйте его.
- **Кросс-компиляция** не поддерживается (нужен Windows-линкер и `windres`).

## 7. Проверка релиза перед публикацией

1. Распакуйте `dist\TinyTuyaUI-<версия>-win64.zip` в чистую папку.
2. Запустите `TinyTuyaUI.exe`; при первом запуске должен распаковаться `runtime/` и открыться экран подключения.
3. Нажмите «Демо-режим», проверьте вкладки «Обзор», «Датапоинты», «Управление» (отправка команды), «Обмен», «Облако», JSON, «Настройки».
4. Переключите язык и тему, закройте и запустите снова — выбор должен сохраниться.
5. Проверьте `app\licenses\` и `app\docs\`.
6. Сверьте `SHA256SUMS.txt` с `Get-FileHash dist\TinyTuyaUI-<версия>-win64.zip`.
