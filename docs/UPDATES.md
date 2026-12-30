# Обновления

TinyTuya UI умеет обновлять две независимые вещи:

1. **Библиотеку tinytuya** — из GitHub-релизов `jasonacox/tinytuya`. Реализовано полностью и включено по умолчанию.
2. **Само приложение TinyTuya UI** — из GitHub-релизов репозитория `THFNya/tinytuya-UI` (`APP_UPDATE_REPO` в `src/app/src/update.rs`). Проверка и установка включены.

## 1. Обновление tinytuya

![Настройки обновлений](screenshots/settings-updates.png)

### Что проверяется

`GET https://api.github.com/repos/jasonacox/tinytuya/releases/latest` (заголовок `Accept: application/vnd.github+json`, User-Agent `TinyTuyaUI/<версия>`). При наличии переменной окружения `GITHUB_TOKEN` добавляется `Authorization: Bearer …` (на случай лимита анонимных запросов GitHub API).

- `latest` = `tag_name` без ведущей `v` (например, `v1.23.0` → `1.23.0`).
- Сравнение версий — числовое по компонентам (`1.23.0 > 1.22.0`, `2.0.0 > 1.99.99`), суффиксы после `-` игнорируются.
- Текущая версия берётся из `ping` моста (`tinytuya.__version__`).

Для тестов/прокси API-базу можно переопределить переменной `TINYTUYA_UI_GITHUB_API_BASE`.

### Когда проверяется и устанавливается

| Настройка | По умолчанию | Поведение |
| --- | --- | --- |
| `auto_check_tinytuya` | вкл. | Автопроверка при запуске (после готовности моста) и далее раз в 12 часов, если с `last_tinytuya_check` прошло больше 12 часов. |
| `auto_install_tinytuya` | вкл. | Если автопроверка нашла версию новее установленной — обновление сразу устанавливается. |

Ручная кнопка **«Проверить обновления»** в настройках только проверяет: при наличии новой версии появляется кнопка **«Установить vX»** и ссылка на релиз. Ручная проверка не запускает автоустановку.

### Как устанавливается

1. Скачивается архив исходников тега: `https://github.com/jasonacox/tinytuya/archive/refs/tags/<tag>.zip` (лимит 40 МБ; тег проверяется на допустимые символы `[A-Za-z0-9._-]`, чтобы исключить path traversal).
2. Из архива извлекается **только** каталог `tinytuya/` (на любой глубине вложенности верхней папки), без `__pycache__` и `*.pyc`, во временный каталог `pylib/tinytuya.new-<ts>`. Проверяется наличие `__init__.py` и `Cloud.py`.
3. Текущий overlay `pylib/tinytuya` (если есть) переименовывается в `pylib/tinytuya.old-<ts>`, новый каталог — в `pylib/tinytuya`. Запоминается предыдущее содержимое `pylib/overlay.json`.
4. Пишется `pylib/overlay.json`: `{version, tag, installed_at, source_url}`.
5. **Проверка импорта**: запускается отдельный процесс `runtime/python.exe -X utf8 -B -c "..."`, который вставляет `TINYTUYA_UI_PYLIB` в `sys.path`, импортирует `tinytuya`, печатает `__version__` и `__file__`. Успех — только если процесс завершился с кодом 0, версия непустая, а файл находится внутри `pylib`.
6. При успехе старая резервная копия удаляется; Rust перезапускает мост, делает `ping` и сравнивает фактическую версию с ожидаемой. В настройках появляется бейдж «обновление из GitHub».
7. При ошибке проверки импорта новый каталог удаляется, `overlay.json` восстанавливается из предыдущего состояния, старая версия overlay возвращается (если была). Пользователь видит ошибку с причиной (последние строки ошибки импорта).

### Как используется overlay

Встроенный Python использует `python312._pth`, поэтому игнорирует `PYTHONPATH`. Мост (`tinytuya_loader.py`) при первом импорте tinytuya вставляет `TINYTUYA_UI_PYLIB` в `sys.path[0]`; Python находит `pylib/tinytuya` раньше, чем `Lib/site-packages/tinytuya`. Встроенная версия остаётся нетронутой — это позволяет мгновенно откатиться.

### Отказы и защита

- **Повреждённый overlay после ручного вмешательства или сбоя**: при старте `ping` вернёт ошибку импорта; Rust перенесёт `pylib/tinytuya` в `pylib/tinytuya.failed-<ts>`, удалит `overlay.json`, перезапустит мост на встроенной версии и покажет тост об откате.
- **Новая версия tinytuya требует новых зависимостей** (которых нет в `Lib/site-packages`): импорт завершится `ModuleNotFoundError`; установка автоматически откатится (п. 7), а при ручном вмешательстве сработает откат при старте. Для поддержки такой версии нужен новый релиз приложения с обновлёнными колёсами (`tools/scripts/fetch-deps.ps1` + пересборка `components.zip`).
- **Ручной возврат к встроенной версии**: в настройках кнопка «Вернуться к встроенной версии» (с подтверждением) удаляет `pylib/tinytuya`, `overlay.json` и временные каталоги `tinytuya.old-*`/`tinytuya.new-*`, перезапускает мост. Остается `tinytuya.failed-*` (если был автоматический откат) — его можно удалить вручную.
- **GitHub API недоступен** (лимит 60 запросов/час на IP, нет сети): ошибка показывается в настройках (для ручной проверки) или тихо игнорируется (для автопроверки); приложение продолжает работать.

### Где посмотреть

- Настройки → «Библиотека tinytuya»: текущая версия, бейдж источника, время последней проверки, чекбоксы, кнопки, ошибки, заметки к релизу.
- `logs/app.log`: строки `tinytuya update: downloading …`, `extracted N files`, `installed: overlay version …`, `verification failed … rolling back`.
- `pylib/overlay.json`: метаданные установленного overlay.

## 2. Самообновление приложения (GitHub: `THFNya/tinytuya-UI`)

### Текущее состояние

В `src/app/src/update.rs`:

```rust
pub const APP_UPDATE_REPO: &str = "THFNya/tinytuya-UI";
pub const APP_UPDATE_ASSET_PREFIX: &str = "TinyTuyaUI-";
pub const APP_CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
```

- `app_update_configured() == true` — в настройках бейдж с именем репозитория, кнопка проверки и чекбокс автопроверки активны.
- `auto_check_app` по умолчанию включён (для существующих `settings.json` версии 1 выполняется однократная миграция: `auto_check_app = true`, `version = 2`). Проверка выполняется один раз при запуске после готовности моста; установка всегда требует подтверждения пользователем.
- Если в репозитории ещё нет ни одного опубликованного релиза, проверка возвращает понятное сообщение «В репозитории THFNya/tinytuya-UI пока нет опубликованных релизов / No published releases…» вместо HTTP 404.

### Требования к релизу

1. Тег релиза — версия с ведущей `v` (например, `v0.2.0`). `latest = tag_name` без `v`; `newer = version_gt(latest, APP_CURRENT_VERSION)` (числовое сравнение по компонентам, суффиксы после `-` игнорируются). Запрашивается `/releases/latest`, поэтому пре-релизы и черновики не учитываются.
2. Ассеты релиза:
   - **`TinyTuyaUI-<версия>-win64.zip`** — чистый релизный архив из `dist\` (в корне `TinyTuyaUI.exe`, `components.zip`, `docs/`, `licenses/`, `README.md`, `CHANGELOG.md`, `VERSION`). Именно его скачивает и устанавливает приложение.
   - **`SHA256SUMS.txt`** — контрольная сумма архива (генерируется скриптом упаковки; строка `<sha256>  TinyTuyaUI-<версия>-win64.zip`). Если файл приложен, хэш проверяется перед установкой.
   - `TinyTuyaUI-<версия>-source.zip` можно приложить для разработчиков — он игнорируется апдейтером (архивы с `source`/`-src` в имени не выбираются).
3. Каталог установки должен быть доступен для записи (не `Program Files` без прав).

### Как работает проверка (`check_app_update`)

1. `GET {api}/repos/THFNya/tinytuya-UI/releases/latest` (база API переопределяется `TINYTUYA_UI_GITHUB_API_BASE` для тестов/прокси; при наличии `GITHUB_TOKEN` добавляется `Authorization: Bearer …`; User-Agent `TinyTuyaUI/<версия>`).
2. `latest` = `tag_name` без `v`; `newer = version_gt(latest, APP_CURRENT_VERSION)`; ссылка на страницу релиза и заметки (`body`, до 3000 символов) сохраняются в `AppUpdateInfo`.
3. ZIP-ассет выбирается среди файлов с префиксом `TinyTuyaUI-` и суффиксом `.zip`, исключая `source`/`-src`; предпочтение — именам с `win64` или `windows`.
4. Если среди ассетов есть `SHA256SUMS.txt`, он скачивается, и hex-хэш для выбранного ZIP сохраняется в поле `AppUpdateInfo.sha256` (в заметки релиза больше не подмешивается).
5. Если новой версии нет — в настройках бейдж «Установлена последняя версия». Если релиз новее, но подходящего ZIP-ассета нет — предупреждение.

Проверка запускается вручную кнопкой **«Проверить обновления приложения»** в настройках и автоматически при запуске, если включён чекбокс «Проверять обновления приложения при запуске» (`auto_check_app`).

### Как работает установка (`stage_app_update`)

1. Скачивает ZIP ассета (лимит 200 МБ). Если известен `sha256` (из `SHA256SUMS.txt`), считает SHA-256 скачанного файла и при несовпадении прерывает установку с ошибкой `SHA256 mismatch…`. Если файла контрольных сумм в релизе нет, установка продолжается без проверки хэша.
2. Сохраняет архив в `<data_dir>/updates/app-update.zip`, распаковывает в `<data_dir>/updates/app-staging/` (поддерживается корневой layout архива и одна вложенная верхняя папка).
3. Проверяет наличие `TinyTuyaUI.exe` и `components.zip` в staging.
4. Копирует текущий исполняемый файл в `<data_dir>/updates/TinyTuyaUI-updater.exe` и запускает его скрыто с аргументами:
   `--apply-update <staging> <install_dir> <pid> <updater.log> <data_dir>`.
5. UI показывает тост «Обновление загружено. Приложение закроется для установки…» и инициирует штатное закрытие (`ViewportCommand::Close`), чтобы освободить файлы.

Helper-режим (`--apply-update`, обрабатывается в `main.rs` до создания окна):

1. Ждёт завершения процесса с указанным PID (Win32 `OpenProcess(SYNCHRONIZE)` + `WaitForSingleObject`, до 60 с), затем пауза 400 мс.
2. Рекурсивно копирует файлы из staging поверх каталога установки, пишет журнал в `updates/updater.log`.
3. Удаляет staging и `app-update.zip`.
4. Запускает `<install_dir>/TinyTuyaUI.exe` (с сохранением `--data-dir`, если приложение запускалось с нестандартной папкой данных) и завершается.

Ограничения/нюансы:

- `components.zip` заменяется новым; при следующем запуске `runtime/` пересоберётся по маркеру (версия + путь + размер + mtime `components.zip`).
- Если helper не смог заменить файлы, приложение всё равно попытается запуститься из старого каталога; подробности — в `updates/updater.log`.
- Приватный репозиторий потребует токен; публичный работает без настройки.
- Проверено сквозным тестом с локальным mock-сервером GitHub API: авто-проверка при запуске → «Доступно обновление v0.1.0 → v0.1.1» → скачивание и проверка SHA-256 → helper заменяет файлы и перезапускает приложение с тем же `--data-dir`.

### Ручной тест helper-режима

```powershell
# подготовьте staging с файлами, которые хотите заменить
$stage = "$env:TEMP\ttui-update-test\stage"
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item app\components.zip "$stage\components.zip"
Copy-Item app\TinyTuyaUI.exe "$stage\TinyTuyaUI.exe"
Set-Content "$stage\UPDATED_MARKER.txt" "test"
# запустите helper из копии exe, передав PID уже не существующего процесса (0)
Copy-Item app\TinyTuyaUI.exe "$env:TEMP\ttui-update-test\helper.exe"
& "$env:TEMP\ttui-update-test\helper.exe" --apply-update $stage "C:\path\to\copy" 0 "$env:TEMP\ttui-update-test\updater.log"
# helper скопирует файлы, запустит TinyTuyaUI.exe из целевой папки; проверьте UPDATED_MARKER.txt и updater.log
```

## 3. Чек-лист публикации релиза на GitHub

1. Обновите версию в `src/app/Cargo.toml` и `CHANGELOG.md`.
2. `powershell -ExecutionPolicy Bypass -File tools\scripts\build.ps1 -Release`.
3. Проверьте `dist\TinyTuyaUI-<версия>-win64.zip` (запуск `app\TinyTuyaUI.exe`, демо-режим, онбординг).
4. Создайте GitHub Release с тегом `v<версия>`, приложите `dist\TinyTuyaUI-<версия>-win64.zip`, `dist\SHA256SUMS.txt` (и при желании `dist\TinyTuyaUI-<версия>-source.zip`).
5. `APP_UPDATE_REPO` уже указывает на `THFNya/tinytuya-UI`; после публикации релиза проверьте в приложении «Настройки → Обновления приложения → Проверить обновления приложения». Для следующего релиза поднимите версию в `src/app/Cargo.toml` — иначе он не будет считаться новее.
