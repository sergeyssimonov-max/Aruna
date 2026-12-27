# Выпуск Aruna для macOS

[Документация](../../docs/README.md) · [Приемка](../../docs/TESTING.md) ·
[Опорные образы](../releases/README.md) · [Workflow](../../.github/workflows/release-dmg.yml)

## Что запускает GitHub

| Событие | Проверки | Образ | Публикация |
| --- | --- | --- | --- |
| Push в `main` или PR в `main` | Четыре задания | Нет | Нет |
| Ручной запуск на `main` | Те же четыре задания | Артефакт CI | Нет |
| Push тега `v*` | Те же проверки и проверка версии | Universal DMG | GitHub Release после успешной сборки |

На Ubuntu 24.04 задание `check` проверяет опорные теги, ядро и политику
зависимостей, `frontend` – интерфейс, строгий аудит и сборку, `corpus` –
полный разбор Beta 0.3 и отдельную опись Beta 0.4 с проверкой SHA-256 архива.
На macOS 15 задание `desktop` проверяет ядро и оболочку. Это не полная
приемка на Ventura. Задание `macos` ждет все четыре результата и работает на
выделенном Mac владельца (self-hosted, ARM64). Проверка на полном архиве уже обнаруживала ошибку
на границе многобайтного клинописного знака. Проверка оболочки на Mac охватывает
нативное окно без подмены WKWebView на WebKitGTK. Только `publish` получает
`contents: write` для выпуска.

## Локальная сборка

Для воспроизводимости нужны Xcode 15.2 (15C500b), SDK 14.2, Node из
[.node-version](../../.node-version), pnpm из [package.json](../../package.json)
и обе цели из [rust-toolchain.toml](../../rust-toolchain.toml). Выберите Xcode
через `DEVELOPER_DIR` или `xcode-select`. На целевой системе macOS 13 это
отдельное ограничение от версии образа GitHub для тестов.

В чистом каталоге из корня выполните команды ниже. Уберите из среды
`RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS`, `TAURI_CONFIG` и `VITE_E2E`.
Оставьте `CARGO_PROFILE_RELEASE_TRIM_PATHS` незаданной. Если окружение
задает эту переменную, скрипт допускает только значение `all`.
Для исходников из `git archive` передайте `SOURCE_DATE_EPOCH` из
`git show -s --format=%ct <коммит>` исходной копии.

```sh
pnpm install --frozen-lockfile
pnpm --dir frontend install --frozen-lockfile
pnpm build --locked
```

[Профиль Cargo](../../Cargo.toml) задает `trim-paths = "all"` для `release`.
Cargo переназначает пути к исходникам в библиотеках, исполняемых файлах
и диагностике компилятора. Это не распространяется на произвольные строки,
которые код встраивает через `env!`, например `CARGO_MANIFEST_DIR`.

[Скрипт выпуска](../../scripts/build-release.sh) передает только один
дополнительный флаг Rust – `-Clink-arg=-Wl,-S`. Так Apple ld исключает
карту отладки с локальными путями до вычисления `LC_UUID`. Последующее
удаление символов через `strip` уже не меняет этот идентификатор.

Скрипт вызывает локальный Tauri CLI для `universal-apple-darwin`.
Tauri создает и подписывает ad hoc
`Aruna.app`. [Упаковщик](../../scripts/build-repro-dmg.py) использует время
коммита и [оформление Finder](../../scripts/dmg-finder-layout.bin), монтирует
образ и проверяет приложение. Повторная подпись после сборки не требуется.
Иконки приложения находятся в [src-tauri/icons](../../src-tauri/icons/).
В готовой копии проверьте `CFBundleShortVersionString` – он должен совпасть с
версией манифеста и тегом без префикса `v`. Подпись Developer ID и
нотариальное заверение через `notarytool` потребовали бы отдельного решения.

| Где | Путь относительно `target/universal-apple-darwin/release/bundle/` |
| --- | --- |
| Установленное содержимое образа | `macos/Aruna.app` |
| Локальный образ | `dmg/Aruna_<version>_universal.dmg` |

`pnpm build:host` собирает под текущую архитектуру. Старые консольные скрипты
`cli/build_app.sh` и `cli/scripts/make_release.sh` в выпуске не участвуют.

## Приемка до тега

1. Сверьте версию обоих Cargo-пакетов, записи в общем lock-файле, README и
   [заметки выпуска](../../.github/release-notes/). Выполните
   [проверки выпуска](../../AGENTS.md#приемка-выпуска) и требования
   [§ 6.2 и 6.8 спецификации](../../docs/PROJECT-SPEC.ru.md#6-проверки-и-приемка).
2. Дважды соберите один SHA с раздельными каталогами исходников и `target`.
   Сравните оба DMG побайтно и по SHA-256. Смонтируйте образ только для чтения,
   проверьте подпись и обе архитектуры. Установите приложение, извлеките DMG
   и пройдите [путь читателя](../../docs/READING.md) из установленной копии.
3. Запустите пробную сборку в GitHub Actions. Убедитесь, что ее `headSha`
   совпадает с принятым локально коммитом. Артефакт `aruna-macos-universal`
   хранится один день.

```sh
gh workflow run release-dmg.yml --ref main
gh run list --workflow release-dmg.yml --event workflow_dispatch --branch main
```

После выбора `run_id` скачайте артефакт в отдельную папку. Задайте `image_a`
и `image_b` как абсолютные пути к двум локальным образам.

```sh
gh run view "$run_id" --json headSha,conclusion,url
trial=$(mktemp -d) || exit 1
gh run download "$run_id" -n aruna-macos-universal -D "$trial"
(cd "$trial/releases" && shasum -a 256 -c SHA256SUMS)
cmp "$image_a" "$image_b" && cmp "$image_a" "$trial/releases/Aruna-macos-universal.dmg"
shasum -a 256 "$image_a" "$image_b" "$trial/releases/Aruna-macos-universal.dmg"
```

При любом расхождении остановите выпуск. Совпадение одной только программы
внутри образа не доказывает совпадение DMG.

## Публикация после решения владельца

Используйте новый аннотированный тег на проверенном коммите. В сообщении тега
запишите `DMG-SHA256: <64 строчные шестнадцатеричные цифры>` отдельным абзацем.
Workflow сверяет значение, когда оно присутствует. Легковесный тег или отсутствие
этой строки оставят сборку без сравнения с принятой суммой.

```sh
# Только после приемки. tag – vX.Y.Z, sha – полный принятый SHA, digest – сумма DMG.
git tag -a "$tag" "$sha" -m "Aruna ${tag#v}" -m "DMG-SHA256: $digest"
git push origin "refs/tags/$tag"
```

Дождитесь успешной публикации, проверьте страницу и скачайте обратно
`Aruna-macos-universal.dmg` и `SHA256SUMS`. Сверьте образ с принятой сборкой.
Согласуйте текст страницы с файлом в `.github/release-notes/`. Workflow создает
заметки автоматически, загруженный текст проверяется отдельно.

Если выпуск назначен опорным, **следующим коммитом** внесите тег, коммит
и сумму DMG в [реестр](../../.github/reference-release.json), сохраните
[опубликованную пару](../releases/README.md) и проверьте таблицу.
Не перемещайте старый тег и не заменяйте образ под прежним номером.
