<div align="center">

<img src="docs/assets/icon/mothref-icon-256.png" alt="MothRef" width="160" height="160">
&nbsp;&nbsp;&nbsp;
<img src="docs/assets/icon/mothref-icon-engraved-256.png" alt="MothRef (engraved)" width="160" height="160">

# MothRef

**Быстрая доска референсов для художников с восстановлением после сбоя.**<br>
Бросайте картинки на бесконечный холст, раскладывайте их и держите перед глазами, пока работаете.

[![Listed on Remade](https://remade.wiki/badges/listed-on-remade-classic.svg)](https://remade.wiki/projects/mothref/)
[![Latest release](https://img.shields.io/github/v/release/hlophlopgaming/mothRef?include_prereleases&label=release&color=a6c47a)](https://github.com/hlophlopgaming/mothRef/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/hlophlopgaming/mothRef/ci.yml?branch=main&label=CI)](https://github.com/hlophlopgaming/mothRef/actions/workflows/ci.yml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)
[![Pure Rust](https://img.shields.io/badge/pure-Rust-orange?logo=rust)](https://www.rust-lang.org)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-lightgrey)
![Planned](https://img.shields.io/badge/planned-Android%20%C2%B7%20Web-lightgrey)

[**Скачать**](#download) · [В действии](#showcase) · [Возможности](#features) · [Управление](#getting-around) · [Планы](#roadmap) · [CLI](#agent-cli) · [Сборка](#build-from-source) · [Документация](#documentation)

<sub><a href="README.md">English</a> · <b>Русский</b></sub>

<br>

<a id="showcase"></a>
<img src="docs/showcase/color.gif" alt="В MothRef через палитру команд открывают цветовой круг, сравнивают доли цветов и сортируют образцы по светлоте" width="900">

**Разбор цвета.** Выделите изображение, нажмите <kbd>Ctrl</kbd>+<kbd>K</kbd> и найдите «Цветовой охват».

</div>

## MothRef в действии

| Композиция | Рисование поверх референса |
| --- | --- |
| [![Увеличение фрагмента и смена сетки третей на золотую спираль](docs/showcase/guides.gif)](docs/showcase/guides.gif) | [![Выбор цвета пера, обводка детали и удаление штриха ластиком](docs/showcase/ink.gif)](docs/showcase/ink.gif) |
| Нажмите <kbd>Space</kbd>, чтобы приблизить выделенное изображение. Сравните сетку третей и золотую спираль. | Выберите цвет пера, обведите источник света и сотрите штрих. Исходная иллюстрация останется целой. |
| **Связи между объектами** | **Сеанс набросков** |
| [![Стрелка соединяет заметку с фрагментом и следует за ней при перемещении](docs/showcase/connect.gif)](docs/showcase/connect.gif) | [![Добавление и выделение двух поз, настройка таймера и запуск мини-окна рядом с чистым холстом Krita](docs/showcase/session.gif)](docs/showcase/session.gif) |
| Соедините заметку с фрагментом. Когда вы двигаете заметку, стрелка остаётся привязанной к обоим объектам. | Выделите позы и нажмите **Сеанс набросков**. Задайте интервал и выберите **Мини‑окно поверх**. Позы будут сменяться, пока вы рисуете в Krita. |

### Музейные фотографии в MothRef через OpenCode и DeepSeek V4.1 Flash

> Скачай 20 музейных фотографий из catalog.tsv. Собери в MothRef доску с доспехами XI–XIII веков. Подпиши каждую фотографию, сохрани Armour.moth и открой доску.

[![В Konsole выбирают DeepSeek V4.1 Flash, агент загружает снимки и открывает подписанную доску в MothRef](docs/showcase/armour.gif)](docs/showcase/armour.gif)

Для демо мы отобрали на Wikimedia Commons фотографии из десяти музеев. В Konsole запустили `opencode --standalone` и выбрали модель. Агент скачал снимки по ссылкам из [каталога](docs/demos/armour/catalog.tsv), добавил подписи и открыл доску через [CLI MothRef](#agent-cli). Запись объединяет два сеанса с сокращёнными паузами. [Как повторить](docs/demos/armour/README.md#recording)

<a id="why-mothref"></a>

## Зачем MothRef

Соберите референсы для проекта, сравните детали и закрепите доску поверх окна графического редактора. MothRef работает локально в Windows, macOS и Linux.

| Приоритет | Как это работает |
| --- | --- |
| **Восстановление работы** | Изменения доски записываются в журнал восстановления. Сохранение добавляет контрольную точку, а при уплотнении файл заменяется атомарно. |
| **Отзывчивость на больших досках** | У кэшей есть лимиты. По умолчанию изображения остаются в видеопамяти в полном разрешении, пока хватает лимита, определённого для вашей видеокарты. |
| **Работа во время загрузки** | Декодирование, операции с диском и сжатие выполняются в фоне. |

Формат `.moth` хранит исходные байты изображений внутри доски и
объединяет одинаковые файлы. Если включить уменьшение при импорте, в доску
запишется уменьшенная копия, а исходный файл останется цел. См. [спецификацию формата](docs/FORMAT.md).

<a id="features"></a>

## Возможности

**Холст и библиотека**

- Рендеринг на GPU через `wgpu` (Vulkan, Metal или DirectX 12). Там, где это поддерживается, можно выбрать программный адаптер
- Перемещение и масштабирование мышью, клавиатурой, тачпадом или касаниями. Миникарта и поле масштаба в нижней панели
- Вкладки досок. В библиотеке можно искать, сортировать, закреплять доски и раскладывать их по папкам и тегам
- После сбоя при следующем запуске можно открыть отчёт с последними записями журнала
- Компактный режим просмотра и режим поверх других окон с настройками прозрачности и пропуска кликов. Можно закрепить MothRef поверх всех окон или привязать к выбранному окну на поддерживаемых системах
- Сеансы рисования по таймеру во весь экран или в плавающем мини-окне, с фиксированным интервалом или по своему плану

**Изображения, заметки и раскладка**

- Вставка, перетаскивание и открытие PNG, JPEG, AVIF, WebP, GIF и BMP. Перетаскивание файлов работает и в нативном Wayland
- Воспроизведение GIF с покадровым просмотром. Любой кадр можно перетащить на холст как отдельную картинку
- Импорт всех или выбранных страниц PDF на доску
- Надписи, форматированные заметки, списки с галочками и вложенные группы в панели слоёв
- Композиционные сетки, перо, маркер и стрелки для пометок поверх изображений
- Поворот, отражение, кадрирование, масштаб, прозрачность и оттенки серого. Выравнивание, распределение и плотная упаковка изображений разного размера
- Сетка из линий или точек, привязка краёв и центров и направляющие при перемещении
- Переход к исходному файлу, архиву или веб-адресу, если источник известен. Раскладка по пути к файлу. Сохранённые пути видны и тем, кому вы отправляете доску

**Импорт и экспорт**

- Открытие досок BeeRef (`.bee`) и PureRef (`.pur`, 1.10 и 2.x) с поддерживаемыми изображениями, заметками и раскладкой. MothRef сообщает о неподдерживаемых элементах и сохраняет изменения в отдельный файл `.moth`
- Экспорт доски, выделения или области в PNG, SVG и PDF с направляющими или без них. Отредактированные изображения можно сохранить в PNG или JPEG, а оригиналы выгрузить по одному, в папку или в ZIP
- Пипетка с копированием в HEX, RGB или HSV и карточки цветового охвата по видимой области изображения

**Скорость и настройки**

- По умолчанию включено **«Всё в полном разрешении»**. Изображения предварительно загружаются в видеопамять до её лимита, остальные подгружаются по мере необходимости. Тайловый зум позволяет видеть исходные детали крупнее 2048 пикселей
- Другие режимы позволяют хранить уровни детализации в ОЗУ, снизить качество зума, использовать дисковый кэш или отключить кэширование. Кэш в ОЗУ занимает до одной восьмой доступной памяти (не более 1 ГиБ), дисковый — до 8 ГиБ
- Настраиваемые сочетания клавиш и кнопок мыши, пресеты BeeRef и PureRef и поиск действий в палитре команд
- Светлая и тёмная темы, уменьшение анимаций, отдельная строка меню и альтернативная иконка. Интерфейс доступен на русском и английском. См. [локализацию](docs/LOCALIZATION.md)

### Работа с холстом

- Изображения с известной исходной папкой можно собрать в группы через контекстное меню или палитру команд. Автоматическая группировка включается в настройках добавления изображений
- **Привязка к точкам** и её шаг настраиваются в контекстном меню холста или в меню дополнительных действий выделения. Удерживайте <kbd>Shift</kbd> при перетаскивании, чтобы временно отключить привязку
- В режиме просмотра видны группы, заголовки, заметки и выделение. Фильтр **«Только изображения»** перенесён в режим поверх окон. В сеансе рисования длинная сторона мини-окна сохраняет размер при смене изображения
- В меню **«Вставить»** есть **«Надпись»**, **«Заметка»** и **«Список»**. Надпись — это текст прямо на холсте. У заметок и списков есть карточка и панель форматирования. Галочки переключаются прямо на доске
- **Перо**, **Маркер** и **Стрелка** доступны в нижней панели. Цвет и толщина задаются в разделе настроек холста. Штрихи можно перемещать, масштабировать и экспортировать вместе с доской

В редакторе списка <kbd>Enter</kbd> добавляет пункт, а на пустом пункте завершает список.
<kbd>Shift</kbd>+<kbd>Enter</kbd> переносит строку внутри пункта.
<kbd>Tab</kbd> и <kbd>Shift</kbd>+<kbd>Tab</kbd> меняют уровень вложенности.
<kbd>Ctrl</kbd>+<kbd>Enter</kbd> сохраняет черновик (<kbd>Cmd</kbd>+<kbd>Enter</kbd> на macOS).

<details>
<summary><b>Редактор вложенного списка (скриншот)</b></summary>
<br>
<img src="docs/screenshots/list-editor.png" alt="Редактор списка на холсте MothRef с вложенными пунктами и переносом строки внутри пункта" width="900">
</details>

<details>
<summary><b>Библиотека досок (скриншот)</b></summary>
<br>
<img src="docs/screenshots/library.png" alt="Библиотека MothRef с превью досок, папками и тегами" width="900">
</details>

<details>
<summary><b>Цветовой охват (скриншот)</b></summary>
<br>
<img src="docs/screenshots/gamut.png" alt="Иллюстрация Peacock Dragon рядом с карточкой цветового охвата, цветовым кругом и образцами в тёмной теме MothRef" width="900">
</details>

### Новое в alpha.7

- Откройте **Фигуры** на нижней панели, выберите линию, прямоугольник или эллипс и протяните указатель по холсту. Удерживайте Shift, чтобы рисовать линии с шагом 45°, квадраты и круги.
- Выберите **Фигуры › Соединить объекты** и протяните стрелку между изображениями, заметками, карточками цветового охвата или контурами фигур. При перемещении и повороте объектов стрелка следует за ними.
- Скопируйте ссылку на объект через контекстное меню и вставьте её в заметку отдельной строкой. Нажмите на ссылку в сохранённой заметке, чтобы перейти к объекту.
- Перемещайте холст правой кнопкой мыши, стирайте штрихи ластиком и меняйте толщину и цвет пера на нижней панели.

**Совместимость файлов.** Версия [0.3.0-alpha.7](docs/releases/v0.3.0-alpha.7.md) сохраняет доски в схеме 17. Если планируете вернуться к alpha.6, оставьте отдельную копию. См. [журнал изменений](CHANGELOG.md).

<a id="download"></a>

## Скачать

Скачайте [публичную альфу на GitHub Releases](https://github.com/hlophlopgaming/mothRef/releases).
В [релизе 0.3.0-alpha.7](docs/releases/v0.3.0-alpha.7.md#downloads) есть ZIP и установщик для Windows, архивы и DMG для macOS (Apple Silicon и Intel), архивы и AppImage для Linux x86_64 и ARM64, пакеты DEB и RPM для x86_64, пакет и рецепт сборки для Arch Linux. См. [форматы и установку](docs/RELEASING.md#downloads-and-installation).

Сборки Windows не подписаны. Сборки macOS не прошли нотаризацию.

<a id="getting-around"></a>

## Управление

| Действие | Как |
| --- | --- |
| Добавить картинки | Перетащите файлы, нажмите <kbd>Ctrl</kbd>+<kbd>V</kbd> или выберите **Вставить** в нижней панели |
| Перемещать холст | Средняя кнопка мыши, <kbd>Space</kbd>+перетаскивание или <kbd>W</kbd>/<kbd>A</kbd>/<kbd>S</kbd>/<kbd>D</kbd> |
| Масштаб | Колесо мыши, щипок или кнопки <kbd>+</kbd> / <kbd>−</kbd> |
| Показать всё | <kbd>Home</kbd> или нажатие <kbd>Space</kbd> без выделения |
| Показать выделение | Нажатие <kbd>Space</kbd> или двойной щелчок по выделенной картинке (повторный — вернуться) |
| Копировать при перетаскивании | <kbd>Alt</kbd>+перетаскивание |
| Повернуть / отразить | <kbd>R</kbd> / <kbd>Shift</kbd>+<kbd>H</kbd>, <kbd>Shift</kbd>+<kbd>V</kbd> |
| Сгруппировать выделение | <kbd>Ctrl</kbd>+<kbd>G</kbd> |
| Просмотр / сеанс рисования | <kbd>Tab</kbd> / <kbd>F5</kbd> |
| Палитра команд | <kbd>Ctrl</kbd>+<kbd>K</kbd> |
| Настройки / список сочетаний | <kbd>Ctrl</kbd>+<kbd>O</kbd> / <kbd>/</kbd> |
| Разложить, изменить или экспортировать выделение | Панель выделения, контекстное меню или палитра команд |

На macOS вместо <kbd>Ctrl</kbd> используйте <kbd>Cmd</kbd>. Полный список и сравнение с PureRef — в [docs/SHORTCUTS.md](docs/SHORTCUTS.md) (на английском).

<details>
<summary><b>Известные ограничения</b></summary>

- Управление окнами и режимом поверх других приложений зависит от окружения рабочего стола. См. [проверки на целевых системах](ROADMAP.md#qualification).
- Привязка при изменении размера пока в планах. Карточки цветового охвата видны только на холсте.
- Ссылки, форматированные заметки, рисунки и часть кадрирований из PureRef пока не импортируются.

</details>

<a id="roadmap"></a>

## Планы

| Релиз | Что входит | Статус |
| --- | --- | --- |
| **0.3** публичная альфа | Возможности BeeRef, импорт PureRef, зум и режимы памяти | Доступна публичная альфа |
| **0.7** бета | Возможности PureRef 2, в том числе рисование, форматирование заметок и композиционные сетки | В разработке |
| **1.0** | Расширенная библиотека, элементы в стиле Milanote, расширенный импорт и проверки перед релизом | В планах |
| После **1.0** | Веб-версия, совместная работа, инструменты для художников и интеграции для захвата референсов | В планах |
| Версия пока не определена | Android | В планах |

См. [этапы и цели по производительности](ROADMAP.md) и [таблицу возможностей](docs/FEATURES.md).

<a id="agent-cli"></a>

## Командная строка и автоматизация

В сам `mothref` встроены команды для работы с досками без GUI и режим `--agent`
с протоколом JSON Lines. Дополнительная среда выполнения не нужна.

```sh
mothref create references.moth
mothref add references.moth image.jpg
mothref arrange references.moth --mode grid --gap 24
mothref info references.moth --json
mothref export references.moth study.jpg --side 1600
```

Список команд и примеры есть в `mothref --help`, [справочнике CLI](docs/CLI.md)
и [руководстве для агентов](skills/cli-anything-mothref/SKILL.md). Каталог и
руководство также доступны через `mothref commands --json`. Тип текста выбирается через `note --kind label|note|list`, а инструмент для штриха
через `stroke --style pen|marker|arrow|line|rectangle|ellipse`. Команды
`group-origin` и `add --group-origin` группируют изображения по исходным папкам,
а `snap-grid` привязывает элементы к сетке с заданным шагом.

<a id="build-from-source"></a>

## Сборка из исходников

Нужны [Rust](https://rustup.rs) версии 1.98 или новее, CMake, компилятор C/C++ и NASM для сборок x86/x86_64. В Linux также установите заголовки X11/Wayland (`libxkbcommon-dev`, `libdbus-1-dev` и `libwayland-dev` в Debian/Ubuntu).

```sh
git clone https://github.com/hlophlopgaming/mothRef.git
cd mothRef
cargo run -p mothref --release
```

В Arch/EndeavourOS зависимости сборки устанавливаются одной командой:

```sh
sudo pacman -S --needed base-devel rust cmake nasm libxkbcommon libxkbcommon-x11 libx11 libxcursor libxi libxrandr wayland dbus
```

Релизный пайплайн также формирует рецепт сборки Arch и пакет для pacman;
см. [форматы и установку](docs/RELEASING.md#downloads-and-installation).

Для обычной работы используйте `--release`. Оптимизированная сборка быстрее декодирует изображения.

```sh
cargo run -p mothref --release -- image.png reference.jpg   # открыть картинки при запуске
cargo run -p mothref --release -- board.moth                # открыть доску
cargo run -p mothref --release -- --software                # запросить программный графический адаптер
```

<details>
<summary><b>Проверки, бенчмарки и фаззинг</b></summary>

Для быстрой локальной проверки выберите нужный модуль. Первый запуск собирает
тесты приложения в один файл. При смене фильтра без изменений в коде Cargo использует его повторно.

```sh
cargo check -p mothref --tests
cargo test-app app::canvas::tests::
cargo test-app app::groups::
cargo test -p moth-scene --lib
```

Тестовый профиль исключает отладочные символы. Для отладки используйте `cargo test-app --profile dev`.
Перед слиянием веток запустите полный набор тестов проекта.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo xtask corpus
cargo xtask bench --quick
cargo xtask paste
cargo xtask soak 1800
```

`xtask` собирает оптимизированные сборки, чтобы замеры не включали накладные расходы отладки. `bench --quick --enforce` на эталонном железе проверяет бюджет кадра 8 мс (p99), а `bench --quick --software` проверяет программный адаптер.

Для фаззинга декодеров установите `cargo-fuzz` и nightly-тулчейн:

```sh
mkdir -p fuzz/corpus/image_reader
cp corpus/images/* fuzz/corpus/image_reader/
cargo +nightly fuzz run image_reader fuzz/corpus/image_reader -- -max_total_time=300
```

Есть также цели фаззинга `moth_reader`, `bee_reader` и `pur_reader`.

</details>

<details>
<summary><b>Структура проекта</b></summary>

```
crates/
  mothref/        app: event loop, windows, tabs
  moth-scene/     scene graph, commands, undo/redo        (no GPU, no I/O)
  moth-format/    .moth reader/writer, journal, recovery
  moth-io/        декодирование, кэши превью и тайлов
  moth-render/    wgpu renderer
  moth-ui/        egui interface, theme, motion, localization
  moth-platform/  OS-specific code: clipboard, input, settings
  moth-import/    BeeRef .bee and PureRef .pur import
  moth-thumb/     эскизы для файловых менеджеров
third_party/purcore/  attributed fork of LazyRef's .pur reader
xtask/          benchmarks, corpus checks, soak tests
corpus/         test boards and images
docs/           format spec, architecture, decisions
```

</details>

<a id="documentation"></a>

## Документация

- [Архитектура](docs/ARCHITECTURE.md), [архитектурные решения](docs/decisions/)
- [Формат файлов `.moth`](docs/FORMAT.md)
- [Управление и сравнение сочетаний с PureRef](docs/SHORTCUTS.md)
- [CLI и автоматизация через JSON](docs/CLI.md)
- [Заметки об импорте PureRef](docs/PUR-IMPORT.md)
- [Скорость загрузки](docs/LOAD-PERFORMANCE.md)
- [Как добавить язык](docs/LOCALIZATION.md)
- [Процесс выпуска релизов](docs/RELEASING.md), [список изменений](CHANGELOG.md)

Документация пока на английском.

<a id="contributing"></a>

## Участие

Сообщения об ошибках и идеи ждём в [Issues](https://github.com/hlophlopgaming/mothRef/issues). Прежде чем присылать код, прочитайте [AGENTS.md](AGENTS.md): там правила архитектуры, правила сохранности данных и список проверок. Он одинаково относится и к людям, и к ИИ-агентам.

<a id="license-and-credits"></a>

## Лицензия и благодарности

MothRef — свободная программа под лицензией **[GNU GPL v3.0 или новее](LICENSE)**. Сторонние шрифты и код перечислены в [THIRD_PARTY.md](THIRD_PARTY.md).

Импорт PureRef основан на форке [`purcore`](https://github.com/achrllrogia45/LazyRef) из LazyRef (MIT). Названия «BeeRef», «PureRef» и «Milanote» упоминаются только для описания совместимости; MothRef не связан с ними.

В GIF с сеансом набросков использованы [фотография](https://github.com/tensorflow/tfjs-models/blob/master/pose-detection/test_data/pose.jpg) и [кадр из видео](https://github.com/tensorflow/tfjs-models/blob/master/pose-detection/test_data/pose_squats.mp4) из TensorFlow.js Models ([Apache 2.0](docs/showcase/Apache-2.0.txt)). Кадр обрезан. Перетаскивание файлов показано с помощью анимации. Запись мини-окна MothRef наложена на снимок окна Krita.

В [архивном ролике с Codex](docs/showcase/web-ru.gif) использованы гравюры Кацусики Хокусая — [Большая волна в Канагаве](https://commons.wikimedia.org/wiki/File:Great_Wave_off_Kanagawa2.jpg), [Красная Фудзи](https://commons.wikimedia.org/wiki/File:Red_Fuji_southern_wind_clear_morning.jpg), [Гроза под вершиной](https://commons.wikimedia.org/wiki/File:Katsushika_Hokusai%2C_tempesta_sotto_la_vetta%2C_dalla_serie_delle_36_vedute_del_monte_fuji%2C_1831_ca.jpg), [Под мостом Маннэн в Фукагаве](https://commons.wikimedia.org/wiki/File:%E5%86%A8%E5%B6%BD%E4%B8%89%E5%8D%81%E5%85%AD%E6%99%AF_%E6%B7%B1%E5%B7%9D%E4%B8%87%E5%B9%B4%E6%A9%8B%E4%B8%8B-Under_the_Mannen_Bridge_at_Fukagawa_%28Fukagawa_Mannenbashi_shita%29%2C_from_the_series_Thirty-six_Views_of_Mount_Fuji_%28Fugaku_sanj%C5%ABrokkei%29_MET_DP141017.jpg). Фотография «Грозы под вершиной» — [Sailko](https://commons.wikimedia.org/wiki/User:Sailko), [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/). Для GIF уменьшены размер и число цветов.

Остальные иллюстрации в GIF, на скриншотах и в примерах — работы [David Revoy](https://www.davidrevoy.com): [Electron donor](https://www.peppercarrot.com/en/viewer/misc__2010-08-19-electron-donor_by-David-Revoy.html), [Peacock dragon](https://commons.wikimedia.org/wiki/File:2013-04-28_peacock-dragon_by-David-Revoy.jpg) и [Alice in Wonderland](https://www.davidrevoy.com/article36/alice-in-wonderland), лицензия [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). В этюдах использованы уменьшенные копии, крупные планы, чёрно-белая версия, направляющие и пометки.

<div align="center">
<br>
<sub>Сделано на Rust и с большим количеством моли.</sub>
</div>
