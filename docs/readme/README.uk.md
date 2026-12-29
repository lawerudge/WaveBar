<p align="center"><a href="../../README.md">English</a> · <a href="./README.ru.md">Русский</a> · <a href="./README.zh-CN.md">简体中文</a><br>
<a href="./README.pl.md">Polski</a> · <strong>Українська</strong> · <a href="./README.de.md">Deutsch</a> · <a href="./README.es.md">Español</a> · <a href="./README.fr.md">Français</a></p>

<p align="center"><img src="../assets/readme/hero-uk.webp" width="100%" alt="WaveBar · Синхронізовані тексти пісень, переклад і керування музикою на панелі завдань Windows."></p>

<p align="center"><strong>Синхронізовані тексти пісень, переклад і керування музикою на панелі завдань Windows.</strong></p>

<p align="center"><a href="https://github.com/lawerudge/WaveBar/releases/latest"><img src="../assets/readme/get-uk.svg" alt="Завантажити WaveBar для Windows"></a><br>
<sub>Windows 10 / 11 x64 · Горизонтальна панель завдань · Портативний ZIP · Безплатно · Відкритий код</sub></p>

<p align="center"><a href="#wavebar-start">Установлення</a> · <a href="#wb-demo">Демо</a> · <a href="#wb-players">Програвачі</a> · <a href="#wb-gallery">Галерея</a> · <a href="#wb-help">Довідка</a> · <a href="https://github.com/lawerudge/WaveBar/releases">Усі випуски</a></p>

<a name="get-started"></a>

<a name="wavebar-start"></a>

## Установлення

1. Відкрийте [останній випуск](https://github.com/lawerudge/WaveBar/releases/latest). У розділі **Assets** завантажте файл, назва якого закінчується на `Portable.zip`.
2. Клацніть ZIP правою кнопкою миші, виберіть **Видобути все…** та вкажіть нову папку.
3. Відкрийте розпаковану папку, двічі клацніть `WaveBar.exe` та увімкніть музику.

![Запуск за три кроки · Завантажте Portable.zip · Розпакуйте архів · Запустіть WaveBar.exe](../assets/readme/install-uk.webp)

Слухаєте музику на сайті? Спочатку [підключіть браузер](../browser-extension.md). Щоб відкрити налаштування, натисніть піктограму WaveBar в області сповіщень.

<details>
<summary>Windows показує попередження або WaveBar не запускається?</summary>

Виконувані файли не підписані, тому Windows може попередити про невідомого видавця. Завантажуйте офіційний випуск, залиште захист Windows увімкненим і [перевірте архів](../installation.md#check-the-download). Зберігайте всі розпаковані файли разом і запускайте програму з папки.

[Посібник зі встановлення](../installation.md) · [Усунення проблем](../troubleshooting.md)

</details>

<a name="wb-demo"></a>

## WaveBar у дії

[![WaveBar у дії](../assets/readme/guided-preview.webp)](../assets/readme/guided-preview.mp4)

[Переглянути 20-секундне демо](../assets/readme/guided-preview.mp4) · Відео без звуку з вигаданими треками та оригінальними обкладинками.

<a name="wb-players"></a>

## Підтримувані програвачі

- **Програми для ПК** — Увімкніть пісню в Spotify, Apple Music або іншому програвачі, який передає інформацію про відтворення в Windows.
- **Вебпрогравачі** — Щоб слухати музику на YouTube Music та інших підтримуваних сайтах, відкрийте розділ «Підключення» у WaveBar, [налаштуйте розширення](../browser-extension.md) й оновіть вкладку з музикою.
- **Експериментальна підтримка** — QQ Music і NetEase Cloud Music підтримуються лише в браузері.

## Від обкладинки до тексту

<table>
<tr><td width="44%"><img src="../assets/readme/track-2.webp" width="100%" alt="Підсвічування слів"></td><td width="56%"><strong>Підсвічування слів</strong><p>Word Sync підсвічує слово, яке зараз звучить. Якщо часові мітки є лише для рядків, можна підсвічувати цілий рядок або приблизно визначати час кожного слова.</p></td></tr>
<tr><td width="44%"><img src="../assets/readme/track-3.webp" width="100%" alt="Переклад поруч з оригіналом"></td><td width="56%"><strong>Переклад поруч з оригіналом</strong><p>Читайте переклад разом з оригіналом. Для локального перекладу потрібні модель і Microsoft Visual C++ Runtime x64.</p><a href="../translation.md">Налаштувати переклад</a></td></tr>
<tr><td width="44%"><img src="../assets/readme/track-5.webp" width="100%" alt="Керування музикою"></td><td width="56%"><strong>Керування музикою</strong><p>Наведіть курсор на віджет, щоб призупинити відтворення, перемкнути трек або змінити гучність. Набір кнопок залежить від програвача.</p></td></tr>
</table>

<details>
<summary>Кольори обкладинок, профілі й трансляції</summary>

<table>
<tr><td width="44%"><img src="../assets/readme/track-1.webp" width="100%" alt="Кольори обкладинки"></td><td width="56%"><strong>Кольори обкладинки</strong><p>Добирайте колір підсвічування за обкладинкою або виберіть сталий колір.</p></td></tr>
<tr><td width="44%"><img src="../assets/readme/track-4.webp" width="100%" alt="Збереження профілю"></td><td width="56%"><strong>Збереження профілю</strong><p>Збережіть шрифт, форму обкладинки й ширину віджета в одному профілі. Виберіть вбудований шрифт або імпортуйте власний.</p></td></tr>
<tr><td width="44%"><img src="../assets/readme/track-6.webp" width="100%" alt="Ігри й OBS"></td><td width="56%"><strong>Ігри й OBS</strong><p>В іграх використовуйте віконний режим без рамки. OBS отримує зображення віджета без звуку. Показуйте лише ті тексти, на трансляцію яких маєте права.</p><a href="../obs.md">Посібник з OBS</a></td></tr>
</table>

</details>

<a name="wb-gallery"></a>

## Галерея віджетів

<table>
<tr><td width="50%"><img src="../assets/readme/look-1.webp" width="100%" alt="Сніг"><br><strong>Сніг</strong><br><sub>Коло · Lora</sub></td><td width="50%"><img src="../assets/readme/look-2.webp" width="100%" alt="Піксельний шрифт"><br><strong>Піксельний шрифт</strong><br><sub>Квадрат · Pixelify Sans · Еквалайзер</sub></td></tr>
<tr><td width="50%"><img src="../assets/readme/look-3.webp" width="100%" alt="Гелловін"><br><strong>Гелловін</strong><br><sub>Квадрат · Russo One</sub></td><td width="50%"><img src="../assets/readme/look-4.webp" width="100%" alt="Караоке"><br><strong>Караоке</strong><br><sub>Заокруглений квадрат · Rubik · Еквалайзер</sub></td></tr>
<tr><td width="50%"><img src="../assets/readme/look-5.webp" width="100%" alt="Північне сяйво"><br><strong>Північне сяйво</strong><br><sub>Коло · Cuprum</sub></td><td width="50%"><img src="../assets/readme/look-6.webp" width="100%" alt="Одне слово · Світлий"><br><strong>Одне слово · Світлий</strong><br><sub>Заокруглений квадрат · Rubik</sub></td></tr>
</table>

### Розташування на панелі завдань

<table>
<tr><td width="50%"><img src="../assets/readme/edge-1.webp" width="100%" alt="Ліворуч"><br><strong>Ліворуч</strong></td><td width="50%"><img src="../assets/readme/edge-2.webp" width="100%" alt="Праворуч"><br><strong>Праворуч</strong></td></tr>
</table>

[Налаштувати WaveBar](../configuration.md)

<a name="wb-help"></a>

## Поширені запитання

<details>
<summary>Чому текст не з’явився?</summary>

Перевірте виконавця та назву пісні на картці програвача й повторіть пошук. Не для всіх пісень є синхронізований текст. Можна імпортувати файл LRC або SRT із часовими мітками.

[Усунення проблем](../troubleshooting.md)

</details>

<details>
<summary>Які дані надсилаються з комп’ютера?</summary>

Під час пошуку в інтернеті сервіси можуть отримувати назву треку, виконавця, альбом і тривалість. Локальні моделі працюють на комп’ютері. Якщо ввімкнути резервний переклад через MyMemory, сервіс може отримувати неперекладені уривки текстів із мережі й коди мов. Тексти з імпортованих файлів до MyMemory не надсилаються.

[Конфіденційність](../privacy.md)

</details>

<details>
<summary>Чи можна показувати текст в OBS?</summary>

За замовчуванням тексти вимкнено. На початку кожного сеансу підтвердьте повідомлення та перевіряйте, чи маєте право на трансляцію. Пріоритет має відповідний локальний файл LRC або SRT. Якщо такого файлу немає, активне джерело OBS може звернутися до LRCLIB за умови, що ввімкнено і показ тексту, і пошук у мережі. Інші онлайн-джерела та онлайн-переклади не використовуються.

[Посібник з OBS](../obs.md)

</details>

<details>
<summary>Як оновити або видалити WaveBar?</summary>

WaveBar перевіряє наявність оновлень під час запуску. Для ручної перевірки натисніть номер версії над розділом «Зворотний зв’язок». Якщо офіційна копія підтримує вбудоване оновлення, програма перевірить підпис і попросить підтвердження.

Щоб створити нову копію, дочекайтеся завершення завантажень, закрийте WaveBar і розпакуйте весь ZIP у нову папку. Збережіть стару папку, доки не перевірите профілі та моделі. Якщо шлях змінився, повторно налаштуйте браузер і автозапуск.

Закрийте WaveBar і запустіть `Uninstall.exe` з папки програми. Локальні моделі та налаштування користувача, спільні для всіх копій WaveBar за замовчуванням зберігаються.

[Оновлення й видалення](../installation.md#update-or-move)

</details>

[Інші запитання](../faq.md) · [Повідомити про проблему](https://github.com/lawerudge/WaveBar/issues) · [Історія змін](../CHANGELOG.md)

## Вихідний код і відгуки

[Збирання з вихідного коду](../BUILD.md) · [Як допомогти](../../.github/CONTRIBUTING.md) · [Безпека](../../.github/SECURITY.md) · [GPL-3.0-or-later](../../LICENSE) · [Сторонні компоненти](../../legal/English/README.md)

Укажіть версії Windows і WaveBar, назву програвача та кроки для відтворення помилки. Видаліть особисті дані та приватні посилання OBS.

<details>
<summary>Структура репозиторію</summary>

- [`src/App/`](../../src/App/) — Програма та вихідний код на Rust
- [`src/Updater/`](../../src/Updater/) — Оновлення програми
- [`src/Uninstaller/`](../../src/Uninstaller/) — Видалення програми
- [`tools/ReleaseTools/`](../../tools/ReleaseTools/) — Підготовка випусків
- [`docs/`](../) — Посібники й історія змін
- [`legal/`](../../legal/) — Ліцензії та повідомлення
- [`.github/`](../../.github/) — Шаблони звернень і правила проєкту

</details>

<details>
<summary>Архіви вихідного коду, ліцензія та подяки</summary>

У папці `Source` портативного архіву є вихідний код програми, засобів оновлення й видалення. У тому самому випуску безплатно доступні архіви із закінченнями `-Source.zip` і `-Windows-Crate-Sources.zip`. Другий містить точні версії пакетів Cargo для Windows. Для запуску достатньо архіву Portable.

WaveBar поширюється за ліцензією GPL-3.0-or-later. На розташування віджета та частину оформлення вплинув проєкт [BatteryHub](https://github.com/ferloom/Wireless-Device-Battery-Monitor) від ferloom. Для шрифтів, бібліотек і моделей діють окремі умови. Знаки програвачів належать їхнім власникам і не входять до ліцензії WaveBar. Вони позначають сумісність і не свідчать про партнерство чи схвалення. Доступ до текстів не дає права на їх трансляцію.

[Посібник з OBS](../obs.md)

</details>
