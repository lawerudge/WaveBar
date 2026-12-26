# WaveBar: происхождение офлайн-моделей, 22.12.2026

Для девяти языков достаточно шестнадцати направлений: по одной модели на каждое направление между английским и остальными восемью языками. Для непересекающейся с английским пары нужны две модели; например, французский → китайский требует FR→EN и EN→ZH. Весь каталог занимает 1 521 316 605 байт архивов без движка. Загрузка всех моделей заранее не нужна.

| Направление | Версия пакета | Байт | Первичный источник | Проверочное значение |
|:--|:--|--:|:--|:--|
| en→ru | 1.0 | 88386622 | [архив](https://raw.githubusercontent.com/LibreTranslate/LibreTranslate-Models/3d5ca0a2c3c302287339b2944329f767ac1673f4/en_ru.argosmodel) | `sha256:ceae1c379597aa16f1b4d60d8e44563ee26ce8f6338d9288d3e8225c30ba84ba` |
| ru→en | 1.0 | 83506747 | [архив](https://raw.githubusercontent.com/LibreTranslate/LibreTranslate-Models/3d5ca0a2c3c302287339b2944329f767ac1673f4/ru_en.argosmodel) | `sha256:cfda9fc0b2164a525a9db96d8bfd8f20c15c366fef971462ac5abb29f3feba45` |
| en→ja | 1.1 | 120470284 | [архив](https://argos-net.com/v1/translate-en_ja-1_1.argosmodel) | `sha256:16300cc4eaa85320520cabcf433b63d01be40ef6966251de72043a083408f716` |
| ja→en | 1.1 | 117155716 | [архив](https://argos-net.com/v1/translate-ja_en-1_1.argosmodel) | `sha256:623e3477959a815eb0a5ef53e09079ae8f1f9d3bbcd230473baf28c03fb83335` |
| en→uk | 1.4 | 119889246 | [архив](https://argos-net.com/v1/translate-en_uk-1_4.argosmodel) | `sha256:037ebc690c0f7287bff01b09006f76707d7089134205a91ef3d823a3c73811e3` |
| uk→en | 1.4 | 98942484 | [архив](https://data.argosopentech.com/argospm/v1/translate-uk_en-1_4.argosmodel) | `sha256:3254424c4196f13a7bd97e13cda008d04d5901cbe20739611e426bbacc131156` |
| en→pl | 1.1 | 99337861 | [архив](https://argos-net.com/v1/translate-en_pl-1_1.argosmodel) | `sha256:6a6c8c561e5bc4bc66752646b28b89884a0f76bd7b0cf77f71c2334851cc9115` |
| pl→en | 1.1 | 99577612 | [архив](https://argos-net.com/v1/translate-pl_en-1_1.argosmodel) | `sha256:f29d30ae98efce045f0d901a844db335c58d474cd4ec2134f4aea1757fb7d9f3` |
| en→de | 1.0 | 87106499 | [архив](https://raw.githubusercontent.com/LibreTranslate/LibreTranslate-Models/3d5ca0a2c3c302287339b2944329f767ac1673f4/en_de.argosmodel) | `sha256:8d9cd82aedd55a37c3ad98668c7e6d6d806e353435a6d288ab541aa660d11473` |
| de→en | 1.0 | 86704510 | [архив](https://raw.githubusercontent.com/LibreTranslate/LibreTranslate-Models/3d5ca0a2c3c302287339b2944329f767ac1673f4/de_en.argosmodel) | `sha256:bc8b6dab53deda59a1d0c314f43127f20679b009aefef290bd6e9229e14fcc39` |
| en→zh | 1.0 | 88906802 | [архив](https://raw.githubusercontent.com/LibreTranslate/LibreTranslate-Models/3d5ca0a2c3c302287339b2944329f767ac1673f4/en_zh.argosmodel) | `sha256:1de527e91480d242b5e399ec8ee36b0573e83524bf57febf6edc543527128355` |
| zh→en | 1.0 | 81917366 | [архив](https://raw.githubusercontent.com/LibreTranslate/LibreTranslate-Models/3d5ca0a2c3c302287339b2944329f767ac1673f4/zh_en.argosmodel) | `sha256:0278ab6c3207ce302a3aba3d3cdfac94cc47f20068c382826f1d110e65602174` |
| en→es | 1.0 | 87503191 | [архив](https://raw.githubusercontent.com/LibreTranslate/LibreTranslate-Models/3d5ca0a2c3c302287339b2944329f767ac1673f4/en_es.argosmodel) | `sha256:d698d0ef87ad70d5d184b7fa6965905bf4368f09a2bb9ffb165a79bac96af0c4` |
| es→en | 1.0 | 87381097 | [архив](https://raw.githubusercontent.com/LibreTranslate/LibreTranslate-Models/3d5ca0a2c3c302287339b2944329f767ac1673f4/es_en.argosmodel) | `sha256:1b963aa0e0cb6e5ce874f0aa1a1949a19bc4d762e833532239a8834340f6b378` |
| en→fr | 1.0 | 87359317 | [архив](https://raw.githubusercontent.com/LibreTranslate/LibreTranslate-Models/3d5ca0a2c3c302287339b2944329f767ac1673f4/en_fr.argosmodel) | `sha256:c1a69b39280b85aa2a84a35e433c08cbe9bf773997909f3a92e562789be1c3cb` |
| fr→en | 1.0 | 87171251 | [архив](https://raw.githubusercontent.com/LibreTranslate/LibreTranslate-Models/3d5ca0a2c3c302287339b2944329f767ac1673f4/fr_en.argosmodel) | `sha256:4119c11587ce1d6b53d87c6c5a6277a815243a1d52699f28ed0ec9cd44efd997` |

У всех 16 архивов зафиксирован SHA-256 исходных байтов. Для исторических моделей из LibreTranslate дополнительно сверены полный размер и исходные Git blob ID закреплённого коммита с [Git деревом издателя](https://api.github.com/repos/LibreTranslate/LibreTranslate-Models/git/trees/3d5ca0a2c3c302287339b2944329f767ac1673f4). SHA-256 измерен по байтам с первичного источника или сверены с ранее проверенной поставкой; это **не** подписи издателей.

### Происхождение и условия

- Архивы версии 1.0 выпущены в [официальном репозитории LibreTranslate](https://raw.githubusercontent.com/LibreTranslate/LibreTranslate-Models/3d5ca0a2c3c302287339b2944329f767ac1673f4/README.md), [лицензия MIT, © 2020 UAV4GEO](https://raw.githubusercontent.com/LibreTranslate/LibreTranslate-Models/3d5ca0a2c3c302287339b2944329f767ac1673f4/LICENSE). Это лицензия сопровождающего эти файлы репозитория; отдельного файла LICENSE внутри большинства ранних ZIP нет. Сохраняйте полный текст лицензии и исходный README каждого выбранного пакета. В EN↔ZH README называет только [UNPC](https://www.un.org/dgacm/en/content/uncorpus), в EN↔RU также OpenSubtitles, в EN↔FR/ES ещё и ParaCrawl. В EN↔DE README указывает OPUS, без полного перечня корпусов. Лицензия весов не выдаёт права на тексты исходных корпусов; не поставляйте сами корпуса.
- Исторические выпуски [японской](https://github.com/argosopentech/argospm-index/commit/85c15764b3316d311a46045e47670c09b11bf907), [польской](https://github.com/argosopentech/argospm-index/commit/6d8c8f978f7d29206e7ccbe4687d50bc24e651e9) и [украинской](https://github.com/argosopentech/argospm-index/commit/3b75dae97099e44887eb8e7067adf6564bcfdefe) пар опубликованы П. Дж. Финли / Argos Open Tech. [Разъяснение автора](https://community.libretranslate.com/t/model-licenses-for-argos-translate/2442) описывает его собственную работу по обучению/упаковке как разрешительную, CC0, с исключением некоммерческих корпусов, в частности QED. В архиве сохраните оригинальные README и авторство. Японские и польские README упоминают CCAligned, WikiMatrix, Wiktionary/Wiktextract; японские также OpenSubtitles, польские ParaCrawl. Украинские называют OPUS, Wiktionary/Wiktextract, WikiMatrix и CCAligned. Указание на Stanza в README не значит, что её веса нужны для перевода строк.
- Не подменяйте закреплённые версии актуальными автоматически: [EN→RU 1.7](https://community.libretranslate.com/t/new-argos-model-en-ru-for-add-argospm-index/311) и EN↔RU 1.9 связаны с тренировочными корпусами QED/TED. Новые EN→PL и UK→EN 1.9 используют BPE вместо SentencePiece. Полнота юридической истории каждой исходной обучающей строки не утверждается.

### Проверка

Для всех 16 архивов прочитаны каталог ZIP, метаданные направления и версии, исходный README и имена файлов токенизатора/модели. Каталог выбирает только `<src>_<dst>/sentencepiece.model`, `model/model.bin` и `model/shared_vocabulary.txt` (включайте требуемые данной версией неизменённые файлы конфигурации модели). Это данные CTranslate2 + SentencePiece; Python-скрипты, DLL и модели Stanza из архивов не нужны и недопустимы в установщике данных. Синтетические проверки перевода и сборки на Windows учитываются отдельно: проверенный формат и происхождение не равнозначны тестам качества всех 72 путей. Архивы Chinese 1.0 записывают код `zh`, а не отдельную гарантию `zh-Hans`.

Проверка выполнялась выборочными HTTP Range-запросами к опубликованным метаданным и README. Для недостающих SHA-256 полностью прочитаны выбранные официальные объекты в облаке, без исполнения, установки и передачи пользовательских текстов.


## Проверенные качественные варианты v5

Базовые 16 архивов остаются резервом. Для v5 проверены два дополнительных варианта; они находятся в отдельной папке `translator-v2/quality-v1` рядом с базовыми моделями, без изменения ранее готовых пакетов. Первый подходящий поиск может автоматически загрузить более качественный вариант. При его отсутствии/ошибке доступен базовый маршрут; проверка качества выполнялась на синтетических фразах, без текстов песен.

| Направление | Источник и версия | Размер архива | SHA-256 |
|:--|:--|--:|:--|
| JA→RU | [Helsinki-NLP Tatoeba-MT 2021-02-18](https://object.pouta.csc.fi/Tatoeba-MT-models/jpn-rus/opus-2021-02-18.zip) | 288 618 087 | `ad601d0959cb408cf02e8c755c02b1dc0e67971ebac88c3b0c9645850617d0f3` |
| EN→ZH | [Argos 1.9](https://argos-net.com/v1/translate-en_zh-1_9.argosmodel) | 70 743 021 | `433e7c4f034d87fbe2353161e05f18646d7999452f801a4e1f0378522b9850ab` |

- JA→RU: [Helsinki-NLP Tatoeba-Challenge](https://github.com/Helsinki-NLP/Tatoeba-Challenge/tree/master/models/jpn-rus). Исходный Marian-архив содержит собственный LICENSE CC BY 4.0; авторство Helsinki-NLP / Jörg Tiedemann и участники проекта. WaveBar преобразует данные в CTranslate2 INT8 локально; исходные README и LICENSE сохраняются. Модель сравнивалась с JA→EN→RU: прямой перевод лучше сохранил субъект и метафору в некоторых примерах, но допускал ошибки места и образности. Не гарантирует литературного качества.
- EN→ZH: [закреплённый индекс Argos 1.9](https://github.com/argosopentech/argospm-index/blob/ff90de60728f7c1338ff6b75974e4c89b2442d22/index.json#L234-L243). README модели указывает [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), Jörg Tiedemann и Santhosh Thottingal (EAMT 2020); конфигурация выбирает упрощённый китайский. В сравнении 16 синтетических строк × 3 повторения новый вариант выдавал китайский без оставшихся английских слов и сохранял ряд проверенных отрицаний, которые прежний вариант терял; ошибки метафор ещё возможны.
- ZH→RU: отдельная прямая модель Tatoeba 2021-05-16 была проверена, но добавляла или теряла отрицание. Не включена в автоматический выбор. Для этих пар остаётся английский промежуточный маршрут. Не включены непроверенные или неподходящие по лицензии модели.

Для данных моделей сохраняются первичная атрибуция, исходные лицензии и контрольные суммы. Адаптации модели не предоставляют права на сторонние тексты песен. Исходные архивы и исполняемые сторонние компоненты не вложены в публичную поставку.
