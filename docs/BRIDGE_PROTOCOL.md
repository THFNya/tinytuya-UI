# Протокол Rust ↔ Python-мост

Мост `tinytuya_ui_bridge` запускается как `python.exe -X utf8 -B -m tinytuya_ui_bridge` с рабочим каталогом `runtime/` и переменной окружения `TINYTUYA_UI_PYLIB=<data_dir>/pylib`.

## Транспорт

- stdin/stdout процесса, UTF-8, по одному JSON-объекту на строку.
- stdout зарезервирован только для протокола: `sys.stdout` внутри моста перенаправлен на stderr, а исходный буфер используется для ответов.
- stderr пишется в `logs/bridge.log`.
- Каждый запрос получает уникальный целочисленный `id` от Rust-стороны. Обычные запросы обрабатываются в отдельном потоке; `ping` — синхронно в основном потоке.
- `shutdown` завершает процесс моста.

### Запрос

```json
{"id": 12, "method": "local.status", "params": {"action": "status", "device": {...}, "settings": {...}}}
```

### Успешный ответ

```json
{"id": 12, "ok": true, "result": {...}}
```

### Ошибка RPC

```json
{"id": 12, "ok": false, "error": {"code": "cloud_error", "message": "...", "hint": "credentials", "details": {...}}}
```

`error.code`:

| Код | Значение |
| --- | --- |
| `bad_json`, `bad_request` | некорректная строка запроса. |
| `unknown_method` | неизвестный метод. |
| `bad_params` | не хватает параметров. |
| `bad_region` | регион не из списка `eu, us, us-e, eu-w, in, sg, cn`. |
| `missing_credentials` | пустые `api_key` или `api_secret`. |
| `cloud_error` | ошибка Tuya Cloud (текст ответа в `message`, `hint` — классификация). |
| `cloud_network` | таймаут/сеть/SSL/прокси. |
| `no_key` | нет Local Key. |
| `no_ip` | не указан IP устройства. |
| `bad_version` | версия протокола не из `3.1..3.5`. |
| `discover_failed` | ошибка UDP-поиска. |
| `gateway_missing` / `gateway_no_key` / `gateway_no_ip` / `no_cid` | Zigbee-субустройство нельзя адресовать через шлюз: неизвестен `gateway_id`, нет Local Key или IP шлюза, либо у суб-устройства нет `node_id` (CID). |
| `tinytuya_import` / `bridge_exception` | ошибка импорта/внутренняя ошибка (см. `traceback`). |

`hint` (используется для локализованных подсказок): `credentials`, `permission`, `token`, `rate_limit`, `network`, `not_supported`, `not_found`.

### События (progress)

```json
{"event": "sync.device", "request_id": 12, "data": {...}}
```

События приходят для `cloud.sync` (`sync.*`) и `local.monitor` (`monitor.*`):

| event | data |
| --- | --- |
| `monitor.started` | `{"token", "duration", "dps": {...}, "address", "version", "via_gateway", "cid", "tried_versions", "at"}` — базовый статус получен, постоянное соединение открыто. |
| `monitor.dps` | `{"token", "dps": {"dp": new}, "changes": [{"dp", "old", "new"}], "index": N, "at"}` — появились/изменились DP (`old = null`, если DP встретился впервые). |
| `monitor.retry` | `{"tried_versions", "next_version"}` — версия протокола не подошла, монитор пробует резервную. |

## Методы

### `ping`

Параметры: `{}`.

Результат:

```json
{
  "bridge_version": "0.1.0",
  "python_version": "3.12.10",
  "python_executable": "...\\runtime\\python.exe",
  "tinytuya_version": "1.22.0",
  "tinytuya_file": "...\\pylib\\tinytuya\\__init__.py",
  "tinytuya_overlay": true,
  "pylib": "...\\pylib",
  "runtime_dir": "...\\runtime",
  "import_error": null
}
```

Если tinytuya не импортируется, `ping` возвращает `ok:false` с `code: "tinytuya_import"` (или `bridge_exception`) — Rust по этому признаку откатывает повреждённый overlay.

### `shutdown`

Параметры: `{}`. Результат: `{"bye": true}`; процесс завершается.

### `cloud.sync`

Параметры:

```json
{
  "credentials": {"region": "eu", "api_key": "...", "api_secret": "...", "api_device_id": ""},
  "options": {"functions": true, "properties": true, "status": true, "online": true, "delay_ms": 0}
}
```

События:

| event | data |
| --- | --- |
| `sync.started` | `{"total": N}` |
| `sync.device.progress` | `{"index": i, "total": N, "device_id": "...", "name": "..."}` |
| `sync.device` | `{"index": i, "total": N, "device": DeviceRecord}` |

Результат:

```json
{
  "devices": [DeviceRecord, ...],
  "raw": {"getdevices": { ...сырой ответ Cloud.getdevices... }},
  "fetched_at": "2026-12-29T05:10:00Z",
  "total": 3,
  "duration_ms": 4210,
  "options": {"functions": true, "properties": true, "status": true, "online": true}
}
```

`DeviceRecord` (все поля присутствуют, отсутствующие — пустые/`null`):

| Поле | Описание |
| --- | --- |
| `id`, `name`, `local_key`, `mac`, `uuid`, `sn`, `category`, `product_name`, `product_id`, `biz_type`, `model`, `icon`, `version`, `last_ip`, `ip`, `node_id`, `gateway_id`, `uid` | строки. `local_key` берётся из `key` (Cloud.getdevices) или `local_key` (сырая запись). `ip` — из сырой записи облака. |
| `sub` | bool. |
| `online_cloud` | `true/false/null`. |
| `cloud_status` | сырой ответ `getstatus` или `null`. |
| `cloud_dps` | `{"code": value, ...}`. |
| `functions`, `properties`, `spec` | сырые ответы соответствующих вызовов или `null`. |
| `schema` | массив `SchemaItem`. |
| `raw_schema` | mapping `{"dp": {"code", "type", "values", "in_status", "in_functions", "codes", ...}}`. |
| `errors` | `[{"field", "code", "message", "hint"}]` — нефатальные ошибки. |
| `raw_device` | сырая запись устройства из облака или `null`. |
| `fetched_at` | UTC ISO. |

`SchemaItem`:

```json
{
  "dp": "20",
  "dp_id": 20,
  "code": "switch_led",
  "codes": ["switch_led"],
  "type": "Boolean",
  "values": {},
  "values_raw": "{}",
  "in_status": true,
  "in_functions": true,
  "raw": [{"code": "switch_led", "dp_id": 20, "type": "Boolean", "values": "{}"}]
}
```

`dp` — ключ для локальных payload (числовой DP строкой, либо код, если `dp_id` отсутствует). `schema` упорядочен: числовые DP по возрастанию, затем строковые ключи. `values` — декодированный JSON из строки `values`.

### `cloud.refresh_device`

Параметры: `credentials`, `device` (полный `DeviceRecord` или минимально `{id, product_id, ...}`), `options` (как в `cloud.sync`).

Результат: `{"device": DeviceRecord, "fetched_at": "..."}` — устройство с заново заполненными `spec`, `functions`, `properties`, `cloud_status`, `cloud_dps`, `online_cloud`, `errors`.

### `cloud.status`

Параметры: `{"credentials": {...}, "device_id": "..."}`.

Результат: `{"device_id", "cloud_status", "cloud_dps", "online_cloud", "errors", "fetched_at"}`. Ошибки отдельных вызовов попадают в `errors`, RPC остаётся успешным.

### `cloud.command`

Параметры:

```json
{
  "credentials": {...},
  "device_id": "...",
  "payload": {"commands": [{"code": "switch_led", "value": true}]}
}
```

Результат: `{"response": {сырой ответ sendcommand}, "sent": payload}`. Если облако вернуло `success:false` или tinytuya-ошибку — RPC-ошибка `cloud_error` с `details`.

### `cloud.logs`

Параметры: `{"credentials": {...}, "device_id": "...", "days": 1, "size": 100}` (`days` 1..7, `size` 0..500).

Результат: `{"response": {сырой ответ getdevicelog}, "logs": [...], "days": 1, "fetched_at": "..."}`.

### `local.discover`

Параметры: `{"scantime": 5.0, "want_ids": ["id1", ...]}` (необязательные).

Использует `tinytuya.scanner.devices(verbose=False, poll=False, byID=True, scantime=..., color=False, discover=True, forcescan=False, assume_yes=True, wantids=..., show_timer=False)`; stdout сканера перехватывается.

Результат:

```json
{
  "devices": [{"id", "ip", "version", "product_key", "name", "mac", "has_key"}],
  "raw": {"id": {"ip", "gwId", "version", "productKey", "name", "mac"}},
  "duration_ms": 5012,
  "scantime": 5.0
}
```

Ключи (если присутствуют в широковещательных данных) в ответ не включаются.

### `local.find`

Параметры: `{"device_id": "...", "scantime": 5.0}`. Обёртка над `local.discover` с `want_ids=[device_id]` и выбором устройства.

Результат: `{"found": <запись или null>, "result": <результат discover>}`.

### `local.status`

Синоним `local.command` с `action: "status"`.

### `local.command`

Параметры:

```json
{
  "action": "status | set_value | set_multiple | updatedps | heartbeat | detect_dps | product",
  "device": {"id": "...", "local_key": "...", "version": "3.3", "ip": "192.168.1.50"},
  "settings": {
    "address": "192.168.1.50",
    "version": "3.3",
    "timeout": 2.5,
    "retries": 1,
    "port": 6668,
    "preserve_spaces": false
  },
  "dp": "20",
  "value": true,
  "type": "Boolean",
  "data": {"1": true, "2": 100},
  "index": [1, 2],
  "fallback_versions": ["3.5", "3.4", "3.1"],
  "auto_version": true
}
```

- `settings.version` имеет приоритет над `device.version`; если пусто — `device.version`, иначе `3.3`.
- `auto_version` (по умолчанию `true`) и `fallback_versions`: для действий только на чтение (`status`, `updatedps`, `heartbeat`, `detect_dps`, `product`, `monitor`) при ответе устройства с ошибкой протокола `Err 904`, `914` или `908` мост автоматически повторяет операцию с другими версиями протокола. Сначала запрошенная версия, затем версии из `fallback_versions` (Rust передаёт туда версию из LAN-обнаружения, облачную версию и стандартный набор `3.4, 3.3, 3.5, 3.1`), всего не более 4 попыток. Для `set_value`/`set_multiple` автоповтор не выполняется (чтобы не отправить команду дважды).
- `settings.address` имеет приоритет над `device.ip`; без адреса — ошибка `no_ip`.
- **Zigbee через шлюз:** если присутствует объект `gateway` (`{"id", "local_key", "version", "ip"}`), мост не использует `device.local_key`/`device.ip` напрямую, а создаёт родительский `tinytuya.Device(dev_id=gateway.id, address=gateway.ip, local_key=gateway.local_key, version=gateway.version)` и дочерний `tinytuya.Device(dev_id=device.id, cid=device.cid, parent=gateway)`. Параметр `device.cid` (он же `node_id`) обязателен; ошибки — `gateway_missing`, `gateway_no_key`, `gateway_no_ip`, `no_cid`. В `effective` для такого вызова: `dev_type: "zigbee"`, `address`/`version` — шлюза, `via_gateway` — id шлюза, `cid` — node_id суб-устройства. Закрываются оба сокета (дочерний и родительский).
- `set_value`: `dp`, `value` (типизированное JSON-значение). Если передана только `value_text` и `type`, мост попробует преобразовать строку.
- `set_multiple`: `data` — объект `{dp: value}`.
- `updatedps`: `index` — массив чисел (по умолчанию `[1]`).
- `detect_dps` возвращает словарь доступных DP, `product` — ответ AP_CONFIG.

Результат (RPC всегда `ok:true`, если не было ошибки параметров; ошибка устройства — в `ok`):

```json
{
  "action": "status",
  "ok": true,
  "response": {"dps": {"20": true}, "t": 1798517861},
  "error": null,
  "warning": null,
  "dps": {"20": true},
  "exchange": {
    "frames": [
      {"t": "...", "dir": "tx", "frame_hex": "000055aa...", "length_bytes": 84,
       "prefix": "0x000055AA", "seqno": 1, "cmd": 3, "cmd_name": "SESS_KEY_NEG_START",
       "declared_length": 68, "body_hex": "..."},
      {"t": "...", "dir": "rx", "frame_hex": "...", "length_bytes": 140,
       "prefix": "0x000055AA", "seqno": 1, "cmd": 8, "cmd_name": "STATUS",
       "declared_length": 124, "body_hex": "...", "retcode": 0}
    ],
    "notes": [{"t": "...", "kind": "empty_payload", "message": "...", "args": []}]
  },
  "effective": {"address": "127.0.0.1", "version": 3.4, "dev_type": "default",
                "requested_version": "3.4", "cmd_retcode": 0,
                "via_gateway": null, "cid": null},
  "duration_ms": 15,
  "finished_at": "2026-12-29T08:17:41+0400",
  "tried_versions": ["3.3", "3.5"],
  "version_switched": true
}
```

- `tried_versions` — версии протокола, которые были реально проверены (в порядке попыток).
- `version_switched = true` — запрошенная версия не подошла, но операция успешно выполнена на резервной версии (UI запоминает её для устройства). Если все попытки неудачны, возвращается ошибка первой попытки, а `tried_versions` содержит весь список проверенных версий.

Поля ошибок:

- `error.type = "tuya"`: `err` — код tinytuya (`901` connect, `902` timeout, `903` range, `904` payload/ключ/версия, `905` offline, `906` state, `907` function, `908` device22, `913` cloud, `914` key_or_ver), `message` — английский текст tinytuya.
- `error.type = "exception"`: `kind` — имя исключения Python, `message` — текст.
- `error.type = "no_response"`: пустой ответ на `status`/`product`.
- `warning = "empty_ack"`: устройство подтвердило команду без полезной нагрузки (нормально для многих устройств).
- При успешном автоподборе версии `exchange` содержит кадры успешной попытки (например, для v3.5 — кадры 6699/AES-GCM), а `effective.version` — фактическую версию.

`exchange.notes[].kind`: `timeout_retry`, `network_retry`, `connect_retry`, `retry_limit`, `empty_payload`, `empty_payload_retry`, `session_negotiation_failed`, `status_error_hint`, `decode_failed`, `device22_detected`, `status_start`. Сообщения заметок не содержат ключей.

### `local.monitor`

Прослушивание локального трафика и отлов изменений/скрытых DP. Принимает те же `device`, `settings`, `gateway`, `fallback_versions`, `auto_version`, что и `local.command`, плюс `duration` (секунды, 5–300, по умолчанию 30) и `token` (строка для отмены). RPC-обработчик передаёт события через callback → `{"event": "monitor.*", "request_id": ..., "data": ...}`.

Логика: собирает устройство (для Zigbee — `child + parent gateway`), включает `set_socketPersistent(True)` на корневом сокете, ставит короткий таймаут чтения, получает базовый `status()`, затем в цикле вызывает `receive()`, каждые ~4 с отправляет `heartbeat(nowait=True)` и каждые ~8 с — `status()`; для Zigbee ответы без `cid` или с чужим `cid` игнорируются. Каждое новое/изменённое значение DP отправляется событием `monitor.dps` (`old`, `new`). По истечении `duration` или после `local.monitor_stop` возвращает обычный `LocalResult` c `action: "monitor"`, `ok: true`, `response: {"dps", "updates", "changes", "listened_ms", "cancelled"}`, `dps` — итоговый снимок, `exchange` — последние ≤80 кадров; при отмене `warning: "monitor_cancelled"`. При ошибке статуса/протокола — стандартный `ok: false` с `error` (с автоперебором версий).

### `local.monitor_stop`

Параметры: `{"token": "..."}`. Устанавливает событие отмены для активного монитора (не блокируя RPC). Результат: `{"stopped": true|false, "token": "..."}`.

## Последовательность запуска (Rust)

1. `ensure_runtime` — распаковка `components.zip` в `runtime/` (если маркер не совпадает или нет ключевых файлов).
2. `bridge::spawn` — создание потока-владельца; первый `Request` запускает `python.exe`.
3. `ping` → при успехе `bridge_ready = true`; при ошибке импорта и наличии overlay — откат и перезапуск; иначе экран проблемы запуска.
4. После `bridge_ready`: авто-синхронизация, если есть ключи и кэш пуст; авто-проверка tinytuya (если прошло >12 часов); авто-проверка приложения (если включена и репозиторий задан).
