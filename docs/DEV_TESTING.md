# Тестирование и разработка

## 1. Быстрый запуск тестов

```powershell
powershell -ExecutionPolicy Bypass -File tools\scripts\run-tests.ps1
```

Скрипт запускает:

1. `cargo test` в `src/app` (12 обычных тестов + 1 `#[ignore]` live-тест).
2. Python-тесты (`unittest`) на встроенном Python 3.12 из `tools/build/runtime-stage`.

Python-тесты можно запустить и вручную (нужен Python с установленной tinytuya 1.22.0, например временный venv):

```powershell
$env:PYTHONPATH = "src\bridge;tests"
python -X utf8 -m unittest discover -s tests -v
```

## 2. Что покрыто тестами

### Python (`tests/test_bridge.py`, 14 тестов)

- `SchemaTests`: объединение `functions` + `status` в `SchemaItem`, сортировка (числовые DP по возрастанию, затем строковые), декодирование `values` (диапазоны, enum, scale/unit), строковые DP без `dp_id`, `build_mapping` (совместимость с `Cloud.getmapping`), извлечение облачных значений из разных форматов `getstatus`, нормализация базовой записи устройства (key/local_key, ip/last_ip, online, uid, raw_device).
- `CloudOpsTests` (с подменённым `make_cloud`): полный `cloud_sync` с двумя устройствами (дубликаты отбрасываются, у второго устройства `getdps` возвращает `not support this device` — ошибка нефатальная), события синхронизации, `cloud_command`, `cloud_logs`, валидация региона и ключей.
- `ExchangeParserTests`: разбор 55AA и 6699 кадров, `ExchangeRecorder` парсит TX/RX, игнорирует строку с сессионным ключом, отмечает таймаут заметкой.
- `HintTests`: классификация ошибок облака (`sign invalid`, `clientId is invalid`, `permission denied`, `too many requests`, `Read timed out`, `not support this device`).

### Python (`tests/test_bridge_local.py`, 13 тестов, эмулятор устройства и mock tinytuya)

- `status` для v3.3: 2 кадра (`DP_QUERY` → `STATUS`), `retcode=0`.
- `status` для v3.4: 5 кадров согласования сессии (`SESS_KEY_NEG_START/RESP/FINISH`, `DP_QUERY_NEW`, `STATUS`), в журнале нет Local Key.
- `set_value` и `set_multiple` для 3.3 и 3.4.
- `heartbeat` с пустым ACK (`ok=true, response=null`).
- `updatedps`.
- Ошибка `no_ip` при отсутствии адреса.
- Неверный Local Key: `ok=false`, ошибка устройства, кадры всё равно присутствуют.
- `local.discover` использует `tinytuya.scanner` и не раскрывает ключи из broadcast-ответа.
- Автоперебор версии протокола для read-only действий при `Err 914`.
- Zigbee через шлюз: создаётся родительский `Device` (IP/ключ/версия шлюза) и дочерний с `cid` и `parent`; `effective.via_gateway/cid`, оба сокета закрываются; проверяются ошибки `gateway_no_key`, `gateway_no_ip`, `gateway_missing`, `no_cid`. Отдельно проверяется, что виртуальное IR/RF-устройство (`via_kind: "ir_rf"`) получает `effective.dev_type = "ir_rf"`, а не `"zigbee"`.
- `local_monitor`: фейковое устройство меняет DP — приходят события `monitor.started` и `monitor.dps` со старыми/новыми значениями (`old/new`), постоянный сокет восстанавливается и закрывается, токен очищается.

### Rust (`src/app/src/update.rs`, `mod tests`, и `src/app/src/exports.rs`, `generator_tests`)

- `version_comparison_works` — числовое сравнение версий, `v`-префикс, суффиксы.
- `safe_tag_rejects_traversal` — валидация тега релиза.
- `extracts_only_the_tinytuya_package` — извлечение только `tinytuya/`, без `__pycache__` и посторонних файлов.
- `rejects_archives_with_unexpected_layout` — архив без `Cloud.py` отклоняется, временный каталог удаляется.
- `app_update_is_configured_for_the_github_repo` — `APP_UPDATE_REPO = "THFNya/tinytuya-UI"`, сравнение версий.
- `select_app_asset_prefers_win64_zip_and_ignores_source` — выбирается `TinyTuyaUI-<версия>-win64.zip`, исходники не принимаются за обновление.
- `checksum_for_asset_parses_sha256sums` — разбор `SHA256SUMS.txt` (включая `*` перед именем файла).
- `stage_app_update_requires_newer_release_with_asset` — установка без более новой версии/ассета отклоняется.
- `hidden_dps_are_detected_against_schema` — ключи локального `dps` вне облачной схемы (числовая сортировка, `is_hidden_dp`).
- `z2m_converter_contains_types_converters_and_exposes` — `.mjs` содержит `export default`, `tuyaBase({dp: true})`, exposes и конвертеры scale/enum/boolean.
- `tuya_local_yaml_maps_entities` — YAML tuya-local: `products`, sensor/number/select/switch/binary_sensor, scale 100, mapping enum.
- `localtuya_yaml_maps_platforms` — YAML localtuya: host/device_id/local_key/protocol_version, платформы switch/number/select/sensor/binary_sensor, scaling/units/options.
- `live_overlay_install` (`#[ignore]`) — live-установка указанного тега tinytuya с GitHub в временный `pylib` с реальным импортом и последующим удалением overlay.

Запуск live-теста обновления:

```powershell
$env:TINYTUYA_UI_TEST_RUNTIME_DIR = "C:\...\TinyTuyaUI\runtime"   # распакованный runtime
$env:TINYTUYA_UI_TEST_TAG = "v1.22.0"
cd src\app
cargo test live_overlay_install -- --ignored --nocapture
```

Тест скачивает `https://github.com/jasonacox/tinytuya/archive/refs/tags/v1.22.0.zip`, извлекает пакет, проверяет импорт через `python.exe` и удаляет overlay. Требуется интернет.

## 3. Эмулятор Tuya-устройства

`tests/fake_tuya_device.py` — минимальный TCP-сервер, реализующий локальный протокол Tuya для тестов (не входит в релиз):

- v3.3: `DP_QUERY`/`DP_QUERY_NEW` → `STATUS` с `{"dps": {...}, "t": ...}`; `CONTROL`/`CONTROL_NEW` обновляет состояние; `HEARTBEAT` → пустой ACK; `UPDATEDPS` → `STATUS`.
- v3.4: согласование сессионного ключа (`SESS_KEY_NEG_START` → `RESP` → `FINISH`), вычисление XOR-нонса и AES-обёртки как в tinytuya; дальнейшие кадры шифруются сессионным ключом с HMAC-SHA256 трейлером; версия-заголовок шифруется вместе с payload.
- v3.5 (6699/AES-GCM) в эмуляторе не реализован — покрывается протоколом tinytuya; в приложении поддерживается через tinytuya.

Пример использования в своих тестах:

```python
from fake_tuya_device import FakeTuyaDevice
KEY = "0123456789abcdef"
with FakeTuyaDevice("realtestdevice000001", KEY, version=3.4, initial_dps={"1": False}) as srv:
    # подключиться к 127.0.0.1:srv.port (в настройках tinytuya.Device можно передать port=...)
    ...
```

## 4. Демо-режим и скриншоты

- `TinyTuyaUI.exe --demo` — запуск сразу с демо-данными.
- `TinyTuyaUI.exe --demo --lang en --theme light` — английский и светлая тема.
- `--data-dir <путь>` — отдельная папка данных (удобно для тестов, чтобы не трогать реальные ключи).
- `TINYTUYA_UI_COMPONENTS=<путь к components.zip>` — запуск exe из `target/...` без копирования в `app/`.
- `TINYTUYA_UI_DATA_DIR=<путь>` — альтернатива `--data-dir`.

Демо-данные лежат в `src/app/resources/demo_data.json` (7 устройств: лампа 3.4, розетка 3.3 offline, штора 3.3; Zigbee-шлюз TW-ZBGW и датчик воды Zigbee Ultrasonic Water Meter со скрытым DP 99; ИК/RF-пульт Smart IR и виртуальный кондиционер Daikin `infrared_ac`; снимки локальных опросов и override-настройки). Они собираются из реалистичных ответов облака и схем DP. «Локальные» и «облачные» команды в демо-режиме симулируются на стороне Rust (`App::demo_local`), сеть не используется; реальный кэш на диске не изменяется.

## 5. Ручной чек-лист UI

Автотесты не покрывают графический интерфейс, поэтому перед релизом проверяйте:

1. **Первый запуск** (пустой `--data-dir`): экран подключения, 7 регионов, подсказка «Как получить ключи?», переключение RU/EN и темы, демо-режим.
2. **Неверные ключи**: ввести любые непустые Access ID/Secret → «Подключиться и загрузить» → переход на основной экран с прогрессом → через несколько секунд экран «Не удалось загрузить устройства» с ошибкой Tuya, подсказкой и кнопками «Повторить синхронизацию» / «Ключи и настройки».
3. **Реальные ключи**: синхронизация, список устройств, счётчики «Все/В сети/Не в сети», поиск, выбор устройства.
4. **Обзор**: показать/скрыть/скопировать Local Key, копирование ID и `devices.json`, сохранение JSON и TXT (проверить содержимое файлов), копирование таблицы и схемы DP.
5. **Датапоинты**: поиск, фильтр «Только управляемые», переключение DP, редактирование Boolean/Integer/Enum/String/JSON, проверка диапазона (значение вне `min..max` не отправляется), быстрая команда.
6. **Управление**: локальный опрос реального устройства или эмулятора (см. ниже), отправка значения, ответ устройства, Heartbeat, Updatedps, несколько DP JSON; облачная команда (при наличии ключей), ошибка облачной команды.
7. **Обмен**: появление сессии после локальной операции, раскрытие кадров, копирование TXT/JSON, сохранение, очистка.
8. **Облако**: обновление статуса, загрузка журнала за 1/3/7 дней, копирование/сохранение.
9. **JSON**: все документы, копирование, сохранение, отсутствие зависаний на больших ответах.
10. **Настройки**: смена языка/темы, сохранение ключей, удаление ключей (возврат к онбордингу), проверка обновлений tinytuya (должно быть «Установлена последняя версия»), отображение заглушки обновления приложения, открытие папок, копирование диагностики.
11. **Перезапуск**: данные и выбранное устройство восстанавливаются из кэша; при наличии ключей и пустом кэше синхронизация запускается автоматически.
12. **Закрытие**: после выхода процесса `python.exe` из `runtime/` не остаётся.

### Проверка локальных команд без реального устройства

1. Соберите/запустите `tests/fake_tuya_device.py` как сервер на свободном порту (см. пример выше).
2. Создайте отдельную папку данных с `cache/devices.json`, где у устройства `id`/`local_key` совпадают с эмулятором, а в `overrides[id]` указаны `address = "127.0.0.1"`, `port = <порт эмулятора>`, `version = "3.4"`, `timeout = 2.0`, `retries = 1`.
3. Запустите `TinyTuyaUI.exe --data-dir <папка>` (без `--demo`).
4. «Опросить локально» → должны появиться `Отвечает локально`, сессия в «Обмене» с 5 кадрами для v3.4 и декодированный ответ. «Управление» → отправить значение → состояние эмулятора меняется, тост «Команда выполнена».

Именно так проверялась эта сборка: v3.4-эмулятор, реальный мост и встроенный runtime, ответ `{"dps": {"20": false, ...}}`, сессия из 5 кадров за 15 мс, отправка `switch_led = true` с ответом `STATUS`.

## 6. Проверка отката overlay

1. Запустите приложение один раз с любой папкой данных (чтобы распался `runtime/`).
2. Создайте `pylib/tinytuya/__init__.py` с синтаксической ошибкой и `pylib/overlay.json` с произвольной версией.
3. Запустите приложение снова. В `logs/app.log` должны появиться строки `tinytuya overlay failed to import ...; moving ... to ...\tinytuya.failed-...`, затем `bridge process started (generation 2)` и `bridge ready: tinytuya 1.22.0 overlay=false`. Приложение продолжает работать на встроенной версии; в `pylib` остаётся только `tinytuya.failed-*`.

## 7. Разработка

- Rust: `cargo check`, `cargo build` (debug), `cargo test`. Исходники — `src/app/src/`, ресурсы — `src/app/resources/`, ассеты — `src/app/assets/`.
- Python: модули `src/bridge/tinytuya_ui_bridge/`. После изменения кода моста пересоберите `components.zip` (`prepare-runtime.ps1`) и удалите маркер `runtime/bundle.marker` в тестовой папке данных (или смените `--data-dir`), иначе приложение продолжит использовать старую распаковку. При обычной сборке `build.ps1` пересоздаёт `components.zip`, а маркер включает размер и mtime архива, поэтому новая копия в `app\` подхватывается автоматически.
- Стиль Rust: модули по ответственности, все строки интерфейса — через `self.tr("русский", "english")` или `i18n::pick`; новые поля `DeviceRecord` добавляйте с `#[serde(default)]` для совместимости с кэшем.
- При добавлении RPC-метода: реализуйте обработчик в `__main__.py::_resolve`, опишите его в `BRIDGE_PROTOCOL.md`, добавьте тест в `tests/`.
- При обновлении tinytuya: `fetch-deps.ps1 -TinyTuyaVersion X.Y.Z`, проверьте новые поля/методы в `cloud_ops.py`/`local_ops.py`, пересоберите runtime.
