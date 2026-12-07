# ClassicPlayer (Rust)

Кроссплатформенный видеоплеер в духе Media Player Classic: Rust + egui (OpenGL), движок — libmpv
(FFmpeg + libass, аппаратное декодирование: VideoToolbox / D3D11VA / VAAPI).
Работает на macOS, Windows и Linux; на Windows/Linux вместо ⌘ используется Ctrl.

## Архитектура

| Файл | Что внутри |
|---|---|
| `src/mpv.rs` | FFI к libmpv: client API + render API (OpenGL), безопасные обёртки |
| `src/player.rs` | Состояние воспроизведения, дорожки, главы, редакции, команды mpv (асинхронные — UI не ждёт mpv) |
| `src/commands.rs` | Команды плеера и таблица клавиш по умолчанию — аналог `wmcmd` из MPC-HC; меню и клавиатура идут через одни и те же команды |
| `src/app.rs` | Состояние приложения и выполнение команд |
| `src/ui.rs` | Меню (как в MPC-HC), полоса перемотки, панель управления, Information / Statistics / Status, плейлист, видео, OSD |
| `src/dialogs.rs` | Go To, Open URL, Properties, Options, Color Controls, Favorites, Save Thumbnails, Shortcuts, About |
| `src/playlist.rs` | Модель плейлиста (перемешивание, сортировки) и файлы m3u/m3u8/pls/mpcpl |
| `src/thumbnails.rs` | «Save Thumbnails»: лист миниатюр, кадры снимает второй, безоконный экземпляр mpv |
| `src/system.rs` | Показ в Finder, Корзина, действия «After Playback» (сон, выключение, блокировка…) |
| `src/visualizer.rs` | Визуализации для музыки (фильтры FFmpeg внутри mpv через `lavfi-complex`), размер под окно |
| `src/feedback.rs` | Шейдеры обратной связи для визуализаций в стиле Windows Media Player |
| `src/cli.rs` | Ключи командной строки в стиле MPC-HC |
| `src/media.rs` | Форматы (по `MediaFormats.cpp` MPC-HC), фильтры диалогов, обход папок, «естественная» сортировка, DVD/BD |
| `src/settings.rs` | Настройки (JSON в каталоге настроек ОС) |
| `src/formats.rs` | Ассоциации файлов: Options → Formats, `--regvid` / `--regaud` / `--regall` |
| `src/macos.rs` | Открытие файлов из Finder (Apple Event `odoc`), обработчик по умолчанию в LaunchServices |

Интерфейс перерисовывается только по событиям (mpv будит его через callback), клик по видео
ставит паузу сразу, без ожидания двойного клика. Что из MPC-HC перенесено, а что нет и почему —
в [FEATURES.md](FEATURES.md).

## Установка

Готовые сборки — на странице [Releases](https://github.com/a-tsurkan/classicplayer/releases):

| ОС | Файл | Что нужно |
|---|---|---|
| Windows x64 | `ClassicPlayer-windows-x86_64.zip` | ничего, libmpv внутри |
| Linux x86_64 | `ClassicPlayer-linux-x86_64.tar.gz` | libmpv (`apt install libmpv2` / `dnf install mpv-libs` / `pacman -S mpv`), затем `./install.sh` |
| macOS (Apple silicon) | `ClassicPlayer-macos-arm64.zip` | `brew install mpv`; приложение не нотаризовано: `xattr -dr com.apple.quarantine /Applications/ClassicPlayer.app` |

Сделать плеером по умолчанию: Options → Formats или `classicplayer --regvid` (`--regaud`, `--regall`).
На macOS это меняет обработчик типов в LaunchServices, на Linux — `xdg-mime`; Windows позволяет выбрать
приложение по умолчанию только самому пользователю, поэтому открываются «Параметры → Приложения по умолчанию».

Сборки создаёт GitHub Actions при пуше тега `v*`.

## Сборка

### macOS

```bash
brew install mpv
./build_macos_app.sh      # → build/ClassicPlayer.app
```

### Linux

```bash
sudo apt install libmpv-dev pkg-config   # Fedora: mpv-libs-devel; Arch: mpv
cargo build --release                    # → target/release/classicplayer
```

### Windows

Скачайте `mpv-dev-x86_64-*.7z` ([сборки shinchiro](https://github.com/shinchiro/mpv-winbuild-cmake/releases)),
распакуйте в `C:\mpv` и в «Developer PowerShell for VS» создайте `mpv.lib` из DLL:

```powershell
$names = dumpbin /exports C:\mpv\libmpv-2.dll | Select-String '^\s+\d+\s+[0-9A-F]+\s+[0-9A-F]{8}\s+(\S+)' |
  ForEach-Object { $_.Matches[0].Groups[1].Value }
Set-Content C:\mpv\mpv.def (@("EXPORTS") + $names)
lib /def:C:\mpv\mpv.def /name:libmpv-2.dll /machine:x64 /out:C:\mpv\mpv.lib
$env:MPV_LIB_DIR = "C:\mpv"
cargo build --release
copy C:\mpv\libmpv-2.dll target\release\
```

Так же собирает CI: [.github/workflows/release.yml](.github/workflows/release.yml).

Путь к библиотеке всегда можно задать через `MPV_LIB_DIR`.

Иконка рисуется кодом: `packaging/icon/draw_icon.swift` (хлопушка в духе MPC); `packaging/icon/make_icons.sh`
пересобирает `macos/AppIcon.icns` (во весь квадрат — углы скругляет macOS), PNG для Linux и ICO для Windows.

## Запуск

```bash
classicplayer [ключи] [файлы, папки или URL…]
classicplayer --help
```

Папки раскрываются рекурсивно, плейлисты (m3u, pls, mpcpl) читаются, в том числе IPTV-плейлисты по ссылке
(названия каналов, группы, поиск, программа передач XMLTV, просмотр прошедших передач из архива провайдера,
избранные каналы). На macOS файлы открываются
и через Finder («Открыть в программе», двойной клик, перетаскивание на иконку в Dock).

Ключи как в MPC-HC: `--open` (без автозапуска), `--fullscreen`, `--minimized`, `--start 1:30`
(`--startms`), `--sub файл`, `--dub файл`, `--randomize`, `--viewpreset 1|2|3`,
`--close`, `--playnext`, `--monitoroff`, `--lock`, `--standby`, `--logoff`, `--shutdown`,
`--regvid`, `--regaud`, `--regall` (ассоциации файлов).

## Возможности

- Любые форматы FFmpeg; диалог Open разрешает выбрать только поддерживаемые медиафайлы и плейлисты.
- Меню File / View / Play / Navigate / Favorites / Help в раскладке MPC-HC, то же меню по правому клику.
- Субтитры: встроенные и внешние, вторые субтитры, задержка, размер, положение, переход к предыдущей/следующей реплике,
  стиль (шрифт, цвет, обводка) и его применение к ASS.
- Аудио: выбор и внешние дорожки, задержка ±10 мс, усиление громкости до +300 %, нормализация.
- Video Frame: Half / Normal / Double / Stretch / Inside / Zoom 1 / Zoom 2 / Outside, пропорции (в т. ч. SAR),
  Pan & Scan (масштаб, ширина, высота, сдвиг), поворот, отражение, цветокоррекция, деинтерлейс.
- Перемотка тремя шагами (настраиваются), по ключевым кадрам, покадрово, Go To по времени или номеру кадра,
  скорость 0.25–8×, «воспроизвести как 23.976/24/25/59.94 fps», A-B повтор (метки на полосе перемотки).
- Главы и редакции (Matroska editions), Page Up/Down — глава, затем файл.
- Плейлист: сортировка по имени/пути, Randomize, перемешивание, порядок вручную, сохранение/загрузка.
- Избранное с позицией, недавние файлы, продолжение с места остановки.
- Сохранение кадра (диалог или автоматически), лист миниатюр, копия файла, показ в Finder, перемещение в Корзину.
- Панели Information и Statistics, строка состояния, пресеты вида Minimal/Compact/Normal, скрытие заголовка,
  Zoom 25/50/100/200 %/Auto Fit, авторазмер окна при открытии, запоминание окна, «поверх окон» (4 режима).
- After Playback: ничего, следующий файл в папке, перемотать, закрыть, выйти, выключить монитор, блокировка, сон, выход из системы, выключение.
- Визуализация музыки в духе Winamp / WMP (для файлов без видео): сегментный спектроанализатор,
  «Bars and Waves» (CQT-спектр с сонограммой), осциллограф, спектрограмма, векторскоп; «Off» — обложка альбома.
  стильные режимы с неоновым свечением и радужной подсветкой: Neon Mirror (зеркальные бары),
  Sunburst (спектр по кругу со шлейфом), Ambience (вращающийся векторскоп), Kaleidoscope,
  Afterglow (волна со шлейфом), Aurora (зеркальная спектрограмма), VU Meter.
  В стиле Windows Media Player: Swirl (как Ambience), Tunnel (как Battery: калейдоскопный тоннель),
  Alchemy, Fire Storm и Ocean Mist (как Bars and Waves) — mpv рисует звуковую «затравку», а
  шейдер с обратной связью (`src/feedback.rs`) крутит, приближает и перекрашивает предыдущий кадр.
  View → Visualization (группы Classic, Stylish, Windows Media Player Style) или клавиша V, выбор запоминается.
  Картинка строится под форму окна и всегда заполняет его; после изменения размера граф
  пересобирается, когда окно перестаёт меняться. Разрешение ограничено бюджетом пикселей
  (классические — до 1280×720, стильные — до 640×360, WMP — до 480×270 плюс шейдер на GPU).
- Always on Top: кнопка-булавка на панели управления, ⌘A или View → On Top. На macOS окно
  при этом видно на всех рабочих столах и поверх полноэкранных приложений.
- Панель управления подстраивается под ширину окна: группы кнопок прячутся по приоритету,
  ползунок громкости укорачивается и не наезжает на кнопки.
- Options: окно, воспроизведение, аудио/субтитры (предпочитаемые языки), скриншоты.

## Клавиши

Полный список — Help → Keyboard Shortcuts (⌘?). Раскладка как в MPC-HC, Ctrl → ⌘ на macOS.

| Действие | Клавиша |
|---|---|
| Play/Pause, Stop | Space, клик по видео / . |
| Полный экран | ⌘F, Enter, ⌥Enter, двойной клик; выход — Esc |
| Перемотка средняя / малая / большая / по ключевым кадрам | ← → / ⌥⇧← → / ⌥← → / ⇧← → |
| Кадр вперёд / назад | ⌘→ / ⌘← |
| Глава/файл, только файл | Page Down / Page Up, ⌘ или ⇧ + Page Down/Up |
| Громкость / Mute | ↑ ↓, колесо мыши / M, средняя кнопка |
| Скорость больше / меньше / сброс | ⌘↑ / ⌘↓ / ⌘R |
| Задержка звука | + / - |
| A-B повтор: A / B / цикл | [ / ] / L |
| Аудиодорожка, субтитры (след./пред.) | A, ⇧A / S, ⇧S |
| Субтитры вкл/выкл, задержка, реплики | W / F1 F2, Z X / Y U |
| Размер / положение субтитров | ⌘= ⌘- / ⌘⇧↑ ⌘⇧↓ |
| Pan & Scan: масштаб, сдвиг, сброс | ⌥= ⌥- / ⌘⌥стрелки / ⌥0 |
| Пресеты вида | 1 2 3; панели — ⌘0…⌘5, плейлист ⌘7 |
| Zoom 25/50/100/200 %/Auto Fit | ⌥` ⌥1 ⌥2 ⌥3 ⌥4 ⌥5 |
| Go To, Properties, Options | ⌘G, ⌘I, O или ⌘, |
| Сохранить кадр / авто / с субтитрами | ⌥I / F5, ⇧⌘S / ⌥⇧⌘S |
| Открыть / папку / URL / DVD-BD, закрыть | ⌘O / ⌥⌘O / ⌘U / ⌘D, ⌘W |
| В избранное, Boss key, поверх окон | ⇧Q, B, ⌘A |
| Следующая визуализация (музыка) | V |
| В Корзину, показать в Finder | ⌘⌫, ⇧⌘R |

## Лицензия

GPL-3.0-or-later, как у MPC-HC (сборка для Windows включает libmpv под GPL). См. [LICENSE](LICENSE).
