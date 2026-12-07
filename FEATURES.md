# Функции MPC-HC и их перенос

Сверка шла по исходникам MPC-HC (`mpc-hc.rc` — меню и диалоги, `AppSettings.cpp` — таблица
команд `wmcmd` и настройки, `MediaFormats.cpp` — форматы). Движок здесь — libmpv вместо
DirectShow, поэтому часть возможностей реализована средствами mpv, а часть не имеет смысла.

## Перенесено

| MPC-HC | Здесь |
|---|---|
| File: Quick Open, Open File, Open Directory, Open URL, Recent Files, Close | File → Open File / Folder / URL / Recent Files / Close |
| Open DVD/BD | File → Open DVD/BD: Blu-ray через libbluray, DVD — VOB главного титула (без меню) |
| Save a Copy, Save Image, Save Image (auto), Save Thumbnails | File → то же; миниатюры — лист с заголовком и метками времени |
| Load Subtitle, Load external audio | File / Play → Subtitles / Audio |
| Properties | File → Properties (контейнер, кодеки, параметры, дорожки) |
| Open file location, Delete (в Корзину) | File → Show in Finder, Move to Trash (с подтверждением) |
| View: Caption&Menu, Seek Bar, Controls, Information, Statistics, Status, Playlist | View → те же переключатели, ⌘0…⌘5, ⌘7 |
| Presets Minimal / Compact / Normal | View → Presets, клавиши 1 2 3 |
| Zoom 25/50/100/200 %, Auto Fit, Auto Fit (Larger Only) | View → Zoom, ⌥` ⌥1…⌥5 |
| Video Frame: Half/Normal/Double/Stretch/Inside/Zoom1/Zoom2/Outside | View → Video Frame (mpv `video-unscaled`, `panscan`, `keepaspect`) |
| Override Aspect Ratio, Correct Pixel Aspect Ratio | Video Frame → Override Aspect Ratio (включая «квадратные пиксели») |
| Pan & Scan (размер, ширина, высота, сдвиг, центр, сброс) | Video Frame → Pan & Scan, те же клавиши на ⌥ / ⌘⌥ |
| Rotate, Flip, Mirror | Video Frame → Rotate & Flip |
| Color Controls (яркость, контраст, оттенок, насыщенность) | View → Color Controls (+ гамма) |
| On Top: Default / Always / While Playing / While Playing Video | View → On Top, ⌘A, кнопка-булавка на панели; на macOS — на всех рабочих столах и поверх полноэкранных приложений |
| Options | Options: Player, Playback, Audio & Subtitles, Screenshots |
| Play/Pause/Stop, Frame Step (вперёд/назад) | Play |
| Jump: small/medium/large, keyframe, Go To (время и кадр) | Play → Jump, Go To; шаги настраиваются |
| Playback rate +/−/reset, «как 23.976/24/25 fps» | Play → Playback Rate |
| Audio delay +10/−10 ms, Audio time shift | Play → Audio |
| A-B repeat | Play → A-B Repeat, `[` `]` `L`, область на полосе перемотки |
| Loop, Shuffle, Randomize | Play → Repeat, плейлист → Randomize |
| Volume up/down/mute, Volume boost, Normalize | Play → Volume |
| Audio / Subtitle / Video stream selection | Play → Audio / Subtitles / Video Track |
| Secondary subtitles | Subtitles → Secondary Subtitles |
| Subtitle delay, prev/next line, size, position, override styles | Subtitles |
| After Playback (Exit, Standby, Hibernate, Shutdown, Log Off, Lock, Monitor Off, Play next in folder, Do nothing, Rewind, Close) | Play → After Playback (на сессию), Options → Playback (по умолчанию) |
| Navigate: Previous/Next (глава→файл), Previous/Next file, Chapters, Titles | Navigate, включая Editions (Matroska) |
| Favorites: Add, Organize, список с позицией | Favorites |
| Playlist: сортировка, сохранение/открытие m3u/pls/mpcpl, порядок | Панель плейлиста |
| IPTV-плейлисты m3u | Файл или ссылка (File → Open URL, ⌘U): названия каналов из `#EXTINF`, группы (`group-title`, `#EXTGRP`) с фильтром и поиском, заголовки `#EXTVLCOPT:http-user-agent/http-referrer` и `url\|User-Agent=…`; при выбранной группе «следующий/предыдущий» переключают каналы внутри неё; HLS-адрес `.m3u8` играет как поток |
| Программа передач (EPG) | XMLTV из `url-tvg`/`x-tvg-url` плейлиста или свой адрес в панели (`.xml`/`.xml.gz`, кэш 6 ч); каналы сопоставляются по `tvg-id`, затем по названию. View → Program Guide (⌘8): передачи по дням, текущая с прогрессом, описание в подсказке; «сейчас в эфире» в подсказке плейлиста, в Information и в OSD при переключении |
| Архив (catch-up) | `catchup="default/append/shift/flussonic/xc"`, `catchup-source`, `catchup-days` (у канала или в `#EXTM3U`): клик по прошедшей передаче играет её из архива, правый клик по текущей — с начала; перемотка внутри передачи (для неперематываемых потоков архив переоткрывается с нужной минуты), по окончании — следующая передача, затем эфир; кнопка «● Live». Без атрибутов в плейлисте режим угадывается по адресу (Flussonic `…/video.m3u8` → `archive-<начало>-<длительность>.m3u8`, Xtream Codes) или выбирается в панели (⚙, по серверу провайдера). В эфире полоса перемотки — текущая передача: перемотка назад (полосой или ←) включает архив, вперёд до «сейчас» — эфир |
| Плейлист в полном экране | Подводите указатель к правому краю — плейлист (и программа передач IPTV) выезжает поверх картинки и прячется, когда указатель уходит; ⌘7 в полном экране закрепляет его сбоку (это же «Hide the playlist in full screen» в Options) |
| Избранные каналы | ☆ в панели программы или контекстное меню канала; фильтр «★ Favorites» в плейлисте (следующий/предыдущий листают избранное), Favorites → Channels |
| Remember position, Remember window, Title bar style, Auto-zoom, Exit fullscreen at end | Options → Player |
| Preferred audio/subtitle language, autoload subtitles, subtitle style | Options → Audio & Subtitles |
| Boss key | B — пауза и свернуть |
| OSD | OSD-сообщения, I — время, N — имя файла |
| Ключи командной строки | `--open --fullscreen --minimized --start --startms --sub --dub --randomize --viewpreset --close --playnext --monitoroff --lock --standby --hibernate --logoff --shutdown` |
| Keyboard Shortcuts, Command Line Switches, About | Help |
| Визуализации (нет в MPC-HC; по образцу Winamp / WMP) | View → Visualization, V: спектроанализатор, Bars and Waves, осциллограф, спектрограмма, векторскоп, обложка; стильные: Neon Mirror, Sunburst, Ambience, Kaleidoscope, Afterglow, Aurora, VU Meter; в стиле WMP: Swirl, Tunnel, Alchemy, Fire Storm, Ocean Mist (шейдер с обратной связью). Размер — под окно |
| Options → Formats, ключи `/regvid` `/regaud` `/regall` | Options → Formats и `--regvid` `--regaud` `--regall`: macOS — LaunchServices, Linux — xdg-mime, Windows — открывает «Приложения по умолчанию» |
| Фильтр форматов в диалоге открытия | Разрешены только медиа и плейлисты (список по `MediaFormats.cpp`) |

## Не перенесено

| MPC-HC | Почему |
|---|---|
| DVD-меню, углы, навигация по меню DVD | В используемой сборке mpv нет libdvdnav |
| Capture / TV-тюнер, Open Device | DirectShow-устройства, на macOS нет аналога в mpv |
| Выбор рендерера (EVR, madVR, MPC-VR), VSync, color management, D3D fullscreen | Рендерит libmpv через OpenGL; аналогов этих настроек нет |
| Пиксельные шейдеры | Возможны через `glsl-shaders` mpv, но без редактора — не включено |
| Внешние/внутренние DirectShow-фильтры | Декодирование делает FFmpeg внутри mpv |
| Поиск и загрузка субтитров (OpenSubtitles) | Требует API-ключа и учётной записи |
| Subresync, редактор EDL, сохранение субтитров | Редакторы субтитров, вне задачи плеера |
| Обновления, пожертвования | Вне задачи порта |
| Скины панели управления, Windows taskbar/jump lists, медиа-клавиши Windows, Web UI | Специфичны для Windows |
| Переназначение клавиш в Options | Таблица клавиш есть (Help → Keyboard Shortcuts), редактор не сделан |
