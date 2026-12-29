<p align="center"><a href="../../README.md">English</a> · <strong>Русский</strong> · <a href="./README.zh-CN.md">简体中文</a><br>
<a href="./README.pl.md">Polski</a> · <a href="./README.uk.md">Українська</a> · <a href="./README.de.md">Deutsch</a> · <a href="./README.es.md">Español</a> · <a href="./README.fr.md">Français</a></p>

<p align="center"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/hero-ru-dark.webp">
  <source media="(prefers-color-scheme: light)" srcset="../assets/readme/hero-ru-light.webp">
<img src="../assets/readme/hero-ru-dark.webp" width="100%" alt="WaveBar · Тексты песен, перевод и управление музыкой на панели задач Windows.">
</picture></p>

<p align="center"><strong>Тексты песен, перевод и управление музыкой на панели задач Windows.</strong></p>

<p align="center"><a href="https://github.com/lawerudge/WaveBar/releases/latest"><img src="../assets/readme/get-ru.svg" alt="Скачать WaveBar для Windows"></a><br>
<sub>Windows 10 / 11 x64 · Горизонтальная панель задач · ZIP без установки · Бесплатно · Открытый код</sub></p>

<p align="center"><a href="#wavebar-start">Установка</a> · <a href="#wb-demo">Демо</a> · <a href="#wb-players">Плееры</a> · <a href="#wb-gallery">Галерея</a> · <a href="#wb-help">Помощь</a> · <a href="https://github.com/lawerudge/WaveBar/releases">Все релизы</a></p>

<a name="get-started"></a>

<a name="wavebar-start"></a>

## Установка

1. Откройте [последний релиз](https://github.com/lawerudge/WaveBar/releases/latest). В разделе **Assets** скачайте файл, название которого заканчивается на `Portable.zip`.
2. Щёлкните правой кнопкой мыши по ZIP-архиву, выберите **Извлечь все…** и укажите новую папку.
3. Откройте распакованную папку, дважды щёлкните по `WaveBar.exe` и включите музыку.

![Три шага до запуска · Скачайте Portable.zip · Распакуйте архив · Запустите WaveBar.exe](../assets/readme/install-ru.webp)

Слушаете музыку на сайте? Сначала [подключите браузер](../browser-extension.md). Чтобы открыть настройки, нажмите на значок WaveBar в области уведомлений.

<details>
<summary>Windows показывает предупреждение или WaveBar не запускается?</summary>

Windows может предупредить о неизвестном издателе, поскольку исполняемые файлы не подписаны. Скачивайте файлы из официального релиза, оставьте защиту Windows включённой и [проверьте архив](../installation.md#check-the-download). Храните все распакованные файлы вместе и запускайте приложение из папки.

[Подробная инструкция](../installation.md) · [Решение проблем](../troubleshooting.md)

</details>

<a name="wb-demo"></a>

## WaveBar в действии

[![WaveBar в действии](../assets/readme/guided-preview.webp)](../assets/readme/guided-preview.mp4)

[Посмотреть демо (20 секунд)](../assets/readme/guided-preview.mp4) · Ролик без звука с вымышленными треками и оригинальными обложками.

<a name="wb-players"></a>

## Поддерживаемые плееры

- **Приложения для ПК** — Включите песню в Spotify, Apple Music или другом плеере, который передаёт сведения о воспроизведении в Windows.
- **Музыка в браузере** — Для YouTube Music и других поддерживаемых сайтов откройте «Подключения» в WaveBar, [настройте расширение](../browser-extension.md) и обновите вкладку с музыкой.
- **Экспериментально** — QQ Music и NetEase Cloud Music поддерживаются только в браузере.

## От обложки до текста

<table>
<tr><td width="44%"><img src="../assets/readme/track-2.webp" width="100%" alt="Подсветка по словам"></td><td width="56%"><strong>Подсветка по словам</strong><p>Word Sync выделяет слово, которое звучит сейчас. Если есть только метки строк, WaveBar может подсвечивать строки целиком или оценивать время каждого слова.</p></td></tr>
<tr><td width="44%"><img src="../assets/readme/track-3.webp" width="100%" alt="Перевод рядом с оригиналом"></td><td width="56%"><strong>Перевод рядом с оригиналом</strong><p>Читайте перевод вместе с оригиналом. Для локального перевода скачайте языковую модель и установите Microsoft Visual C++ Runtime x64.</p><a href="../translation.md">Настроить перевод</a></td></tr>
<tr><td width="44%"><img src="../assets/readme/track-5.webp" width="100%" alt="Управление музыкой"></td><td width="56%"><strong>Управление музыкой</strong><p>Наведите курсор на виджет, чтобы поставить трек на паузу, переключить песню или изменить громкость. Доступные кнопки зависят от плеера.</p></td></tr>
</table>

<details>
<summary>Цвета обложек, профили и трансляции</summary>

<table>
<tr><td width="44%"><img src="../assets/readme/track-1.webp" width="100%" alt="Цвета обложки"></td><td width="56%"><strong>Цвета обложки</strong><p>Включите подбор цвета по обложке или задайте один цвет для всех песен.</p></td></tr>
<tr><td width="44%"><img src="../assets/readme/track-4.webp" width="100%" alt="Профили"></td><td width="56%"><strong>Профили</strong><p>Сохраните шрифт, форму обложки и ширину виджета в одном профиле. Можно выбрать встроенный шрифт или импортировать свой.</p></td></tr>
<tr><td width="44%"><img src="../assets/readme/track-6.webp" width="100%" alt="Игры и OBS"></td><td width="56%"><strong>Игры и OBS</strong><p>Для игр используйте оконный режим без рамки. OBS получает изображение виджета без звука. Показывайте в эфире только те тексты, на трансляцию которых у вас есть права.</p><a href="../obs.md">Руководство по OBS</a></td></tr>
</table>

</details>

<a name="wb-gallery"></a>

## Галерея виджетов

<table>
<tr><td width="50%"><img src="../assets/readme/look-1.webp" width="100%" alt="Снег"><br><strong>Снег</strong><br><sub>Круг · Lora</sub></td><td width="50%"><img src="../assets/readme/look-2.webp" width="100%" alt="Пиксельный шрифт"><br><strong>Пиксельный шрифт</strong><br><sub>Квадрат · Pixelify Sans · Эквалайзер</sub></td></tr>
<tr><td width="50%"><img src="../assets/readme/look-3.webp" width="100%" alt="Хэллоуин"><br><strong>Хэллоуин</strong><br><sub>Квадрат · Russo One</sub></td><td width="50%"><img src="../assets/readme/look-4.webp" width="100%" alt="Караоке"><br><strong>Караоке</strong><br><sub>Скруглённый квадрат · Rubik · Эквалайзер</sub></td></tr>
<tr><td width="50%"><img src="../assets/readme/look-5.webp" width="100%" alt="Северное сияние"><br><strong>Северное сияние</strong><br><sub>Круг · Cuprum</sub></td><td width="50%"><img src="../assets/readme/look-6.webp" width="100%" alt="Одно слово · Светлый"><br><strong>Одно слово · Светлый</strong><br><sub>Скруглённый квадрат · Rubik</sub></td></tr>
</table>

### Положение на панели задач

<table>
<tr><td width="50%"><img src="../assets/readme/edge-1.webp" width="100%" alt="Слева"><br><strong>Слева</strong></td><td width="50%"><img src="../assets/readme/edge-2.webp" width="100%" alt="Справа"><br><strong>Справа</strong></td></tr>
</table>

[Настроить WaveBar](../configuration.md)

<a name="wb-help"></a>

## Частые вопросы

<details>
<summary>Почему текст не появился?</summary>

Проверьте исполнителя и название песни в карточке плеера и повторите поиск. Не у всех треков есть синхронизированный текст. Можно импортировать файл LRC или SRT с метками времени.

[Решение проблем](../troubleshooting.md)

</details>

<details>
<summary>Какие данные уходят с компьютера?</summary>

При поиске в интернете сервисы могут получить название трека, исполнителя, альбом и длительность. Локальные модели работают на компьютере. Если включить резервный перевод через MyMemory, сервис может получить непереведённые фрагменты найденных в сети текстов и коды языков. Тексты из импортированных файлов в MyMemory не отправляются.

[Конфиденциальность](../privacy.md)

</details>

<details>
<summary>Можно ли показывать текст в OBS?</summary>

По умолчанию текст отключён. В каждом сеансе нужно подтвердить уведомление и убедиться, что у вас есть права на показ. Сначала используется подходящий локальный файл LRC или SRT. Если такого файла нет, активный источник OBS может обратиться к LRCLIB, когда включены и показ текста, и поиск в сети. Другие онлайн-источники и онлайн-переводы в OBS не используются.

[Руководство по OBS](../obs.md)

</details>

<details>
<summary>Как обновить или удалить WaveBar?</summary>

WaveBar проверяет обновления при запуске. Для ручной проверки нажмите на номер версии над пунктом «Обратная связь». Если для официальной копии доступно встроенное обновление, WaveBar проверит подпись и запросит подтверждение.

Чтобы установить отдельную копию, дождитесь окончания загрузок, закройте WaveBar и распакуйте весь архив в новую папку. Сохраните прежнюю папку, пока не проверите профили и модели. При смене пути заново настройте браузер и автозапуск.

Закройте WaveBar и запустите `Uninstall.exe` из папки приложения. По умолчанию локальные модели и настройки пользователя, общие для всех копий WaveBar сохраняются.

[Обновление и удаление](../installation.md#update-or-move)

</details>

[Другие вопросы](../faq.md) · [Сообщить о проблеме](https://github.com/lawerudge/WaveBar/issues) · [История изменений](../CHANGELOG.md)

## Исходный код и обратная связь

[Сборка из исходников](../BUILD.md) · [Как помочь проекту](../../.github/CONTRIBUTING.md) · [Безопасность](../../.github/SECURITY.md) · [GPL-3.0-or-later](../../LICENSE) · [Сторонние компоненты](../../legal/English/README.md)

Укажите версии Windows и WaveBar, название плеера и шаги для воспроизведения ошибки. Сначала удалите личные данные и закрытые ссылки OBS.

<details>
<summary>Структура репозитория</summary>

- [`src/App/`](../../src/App/) — Приложение и исходный код на Rust
- [`src/Updater/`](../../src/Updater/) — Обновление приложения
- [`src/Uninstaller/`](../../src/Uninstaller/) — Удаление приложения
- [`tools/ReleaseTools/`](../../tools/ReleaseTools/) — Подготовка релизов
- [`docs/`](../) — Инструкции и история изменений
- [`legal/`](../../legal/) — Лицензии и уведомления
- [`.github/`](../../.github/) — Шаблоны обращений и правила проекта

</details>

<details>
<summary>Архивы исходников, лицензия и благодарности</summary>

В папке `Source` внутри ZIP находятся исходники WaveBar, программы обновления и деинсталлятора. В том же релизе бесплатно доступны отдельные архивы с окончаниями `-Source.zip` и `-Windows-Crate-Sources.zip`. Второй содержит точные версии пакетов Cargo для Windows. Для запуска достаточно архива Portable.

WaveBar распространяется по GPL-3.0-or-later. При разработке механизма размещения виджета и его оформления автор опирался на проект [BatteryHub](https://github.com/ferloom/Wireless-Device-Battery-Monitor) от ferloom. Для шрифтов, библиотек и моделей действуют собственные условия. Товарные знаки плееров принадлежат правообладателям и не входят в лицензию WaveBar. Они обозначают совместимость и не подразумевают партнёрства или одобрения. Доступ к текстам не даёт права на их трансляцию.

[Руководство по OBS](../obs.md)

</details>
