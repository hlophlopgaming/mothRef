# OpenCode × MothRef

[English](#en) · [Русский](#ru) · [studies.moth](studies.moth) · [studies.jpg](studies.jpg)

<a id="en"></a>

## Reproduce the run

The input was three **local** boards. OpenCode used DeepSeek V4.1 Flash to inspect item names and sizes with `mothref info --json`, export individual views by ID, then add, position and group them on a new board. It used Python to call the CLI. The model received command output. No web image search was needed.

1. [Build MothRef from main](../../../README.md#build-from-source). The connections board uses schema 17. Use an empty working directory with a copy of the `mothref` executable and a `refs/` folder containing [composition.moth](../en/composition.moth), [light.moth](../en/light.moth) and [connections.moth](../en/connections.moth).
2. Save [prompt.txt](prompt.txt) next to the executable and run the [shell command below](#run) in that directory. The model ID is the one used for this run. If it is unavailable, check `opencode models` for a Flash model offered by your provider.
3. The file contains the [original Russian prompt](#prompt). For English labels, replace its contents with the translation below. Review the commands before allowing them to run. Use demo files because the provider can receive file names and board metadata. The exact choices may vary.

> Build studies.moth for an artist. From each of the three boards in refs/, take a full view and a close-up. Arrange them in columns titled Composition, Light and Story. Make each pair a real MothRef group. Add the credit David Revoy · CC BY 4.0, export studies.jpg and verify the image and group counts.
>
> Work only in this directory, without web access. Leave the input files unchanged. Use ./mothref and Python if needed to call the CLI. Read names and sizes with info --json, export individual views with export --id UUID and preserve aspect ratios. Use add, edit --rect and group --id ... --title for the new board. Keep the images out of the model input. Report briefly.

<a id="run"></a>

### OpenCode

```sh
opencode run --standalone -m opencode/deepseek-v4.1-flash-free "$(cat prompt.txt)"
```

<a id="ru"></a>

## Как повторить

1. [Соберите MothRef из main](../../../README.ru.md#build-from-source). Создайте пустую рабочую папку, поместите в неё исполняемый файл `mothref` и создайте подпапку `refs/`. Скопируйте туда три исходные доски с английскими названиями кадров — [composition.moth](../en/composition.moth), [light.moth](../en/light.moth) и [connections.moth](../en/connections.moth).
2. Сохраните [prompt.txt](prompt.txt) рядом с исполняемым файлом и выполните [команду запуска OpenCode](#run) из рабочей папки в Bash. Если этот идентификатор модели недоступен, посмотрите список моделей Flash у своего провайдера через `opencode models`.
3. Команда передаст модели запрос из файла. Проверяйте команды перед выполнением. Провайдеру доступны названия файлов и метаданные из ответов CLI, поэтому для повтора лучше взять демодоски. Поиск изображений в интернете не требуется. При повторном запуске модель может выбрать другие детали.

<a id="prompt"></a>

### Исходный запрос

> Собери доску studies.moth для художника. Из каждой из трёх досок в refs/ возьми общий план и один крупный план. Разложи их в три колонки «Композиция», «Свет», «Сюжет». В каждой колонке сделай настоящую группу MothRef из двух картинок. Добавь подпись David Revoy · CC BY 4.0 и экспортируй studies.jpg. Проверь число картинок и групп.
>
> Работай только в текущем каталоге, без сети, не меняй исходные файлы. Используй ./mothref и при необходимости Python для вызова CLI. Смотри имена и размеры через info --json, экспортируй отдельные кадры через export --id UUID, сохраняй пропорции. Для новой доски используй add, edit --rect и group --id ... --title. Изображения не отправляй в модель. Кратко отчитайся.

### Результат / Result

| Группа / Group | Общий план / Full view | Деталь / Detail |
| --- | --- | --- |
| Композиция / Composition | The whole frame | The rider |
| Свет / Light | Warm and cool | Reflected light |
| Сюжет / Story | Alice in Wonderland | Above |

[![Three groups of two images in the exported board](studies.jpg)](studies.jpg)

JPEG экспортирован в ходе запуска. В копии `.moth` для скачивания кадры уменьшены и сохранены в JPEG, а локальные пути удалены. Раскладка и группы сохранены. GIF в README — реконструкция этапов по журналу запуска.

OpenCode produced the JPEG during the run. The downloadable board uses smaller JPEGs with local paths removed. It retains the layout and group membership. The README animations reconstruct the steps from the run log.

### Иллюстрации / Artwork

[Peacock Dragon](https://commons.wikimedia.org/wiki/File:2013-04-28_peacock-dragon_by-David-Revoy.jpg), [Electron Donor](https://www.peppercarrot.com/en/viewer/misc__2010-08-19-electron-donor_by-David-Revoy.html) and [Alice in Wonderland](https://www.davidrevoy.com/article36/alice-in-wonderland) by [David Revoy](https://www.davidrevoy.com), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Scaled and cropped for this study.
