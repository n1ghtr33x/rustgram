# Вид и анимации

> Строки, зависевшие от lib_ui, сверены с подмодулем (коммит 606f5420) 2026-12-26.

Эталон: Telegram Desktop, коммит ee5819bf (пути от `Telegram/SourceFiles`). Rustgram: worktree parity-dd0b88 (пути от `src`).
Группа приоритета у всех строк: «вид».

Про подмодуль: `Telegram/lib_ui` скачан (коммит 606f5420), пути вида `lib_ui/ui/…` считаются от `Telegram`. По `ui/basic.style`, `ui/widgets/widgets.style`, `ui/layers/layers.style`, `ui/colors.palette` и коду меню, слоёв, тостов, ripple и спойлеров (`spoiler_mess`) сверены все значения, раньше записанные по памяти. Подтвердились (lib_ui/ui/basic.style): `fsize 13` (:53), `boxFontSize 14` (:56), `lineWidth 1` (:62), `slideDuration 240` (:96), `slideShift 100` (:97), `slideWrapDuration 150` (:100), `fadeWrapDuration 200` (:101), `roundRadiusLarge 6` (:107), `roundRadiusSmall 3` (:108), `activeFadeInDuration 500` (:116), `activeFadeOutDuration 3000` (:117), `radialDuration 350` (:124), `shakeDuration 300` (:133), `universalDuration 120` (:135); `boxDuration 200` (lib_ui/ui/layers/layers.style:37); ripple `showDuration 650 / hideDuration 200` (lib_ui/ui/widgets/widgets.style:706-707). Память подвела в четырёх местах: `radialPeriod` равен 3000, а не 1500 (basic.style:125); заголовок окна-диалога набран шрифтом 16, а не 17 (layers.style:73); кнопки окна-диалога высотой 34, а не 36 (layers.style:46); переключатель занимает 34×20, а не 30×16 (widgets.style:863-878).

Общее про анимации Rustgram (`kit/anim.rs`): две длительности, `QUICK = 150` (kit/anim.rs:22) и `USUAL = 220` (kit/anim.rs:24); одна кривая `ease` = кубический ease-out `1-(1-t)^3` (kit/anim.rs:58-60); уход элементов всегда линейный за 150 мс (`Ghost`, kit/anim.rs:105-133); пружина `spring` жёсткость 900, затухание 60, садится примерно за 200 мс (kit/anim.rs:161-164). `RUSTGRAM_SLOW` замедляет всё (kit/anim.rs:34-38), настройка «Анимации интерфейса» выключает (kit/anim.rs:41-48). В эталоне основная кривая смены секций `easeOutCirc`, длительности разные по местам.

## Темы и цвета (какая тема по умолчанию, какие есть, чего нет; расхождения цветов по именам палитры)

**Эталон.** Четыре встроенные схемы (window/themes/window_themes_embedded.cpp:345-396): Classic (`EmbeddedType::Default`, чистая `colors.palette`, светлая, акцент `40a7e3`), Day (`day-blue.tdesktop-theme`, светлая), Tinted (`night.tdesktop-theme`, тёмная синяя, акцент `5288c1`), Night (`night-green.tdesktop-theme`, тёмная, акцент `3fc1b0`). Палитра по умолчанию: Classic; для тёмного режима берётся Night-схема `night.tdesktop-theme` (window/themes/window_themes_embedded.cpp:453-461). Тёмный режим включается переключателем в главном меню или «Auto-night mode: System» (lang.strings:17, 1095-1097).

**Rustgram.** Пять схем (kit/theme.rs:29-80): четыре эталона и Claude (`night.tdesktop-theme` + `claude.tdesktop-theme`). Как в эталоне, у темы есть место, день или ночь (`Themes`, kit/theme.rs:94-130): переключатель в главном меню меняет день и ночь, авто-ночной режим следит за Windows. Новая установка (нет `layout.txt` или он пуст): авто-режим, днём Classic, ночью Tinted; файл без ключей темы оставляет Claude (app/layout.rs:163-167). Вместо обоев пока однотонный `chatBg` (kit/theme.rs:70-78): `background.png` темы, для Classic среднее четырёх цветов обычного узора. Чего нет в теме, берёт цвет после `|` в палитре, если тема его задаёт, как `palette::compute` (kit/theme.rs:166-185). Тест `nothing_blue_is_left` остаётся на наборе Claude.

Сверено: `assets/themes/night.tdesktop-theme` совпадает построчно с `colors.tdesktop-theme` внутри `Resources/night.tdesktop-theme` эталона (467 строк, распаковано и сравнено). Фон чата ночной темы эталона, `background.png` 1×1, имеет цвет `#0e1621`: тот же, что `chatBg` темы Tinted в `Theme::colors` (kit/theme.rs).

| Функция | Эталон | Rustgram | Статус | Что поправить | Объём |
|---|---|---|---|---|---|
| Тема по умолчанию | Classic (светлая); в тёмном режиме `night.tdesktop-theme`; window/themes/window_themes_embedded.cpp:353-363, 453-461 | новая установка: авто-ночной режим, днём Classic, ночью Tinted; существующая остаётся на Claude; kit/theme.rs:101-111; app/layout.rs:163-167 | есть | – | – |
| Светлая Classic | window/themes/window_themes_embedded.cpp:353-363 | kit/theme.rs:74 | частично | днём темы чатов и цвета профилей берут тёмные варианты (chats/wall.rs:139, 386; people/tints.rs:26; в эталоне window/section_widget.cpp:201); Day просмотрена только на главном окне, настройках чатов и звонке | S |
| Светлая Day | `day-blue.tdesktop-theme` (палитра в архиве: 394 строки); window/themes/window_themes_embedded.cpp:364-374 | kit/theme.rs:75; assets/themes/day-blue.tdesktop-theme | частично | днём темы чатов и цвета профилей берут тёмные варианты (chats/wall.rs:139, 386; people/tints.rs:26; в эталоне window/section_widget.cpp:201); Day просмотрена только на главном окне, настройках чатов и звонке | S |
| Тёмная Tinted | `night.tdesktop-theme`; window/themes/window_themes_embedded.cpp:375-385 | kit/theme.rs:76; settings/window/themes.rs:37 | есть | – | – |
| Тёмная Night (зелёная) | `night-green.tdesktop-theme`; window/themes/window_themes_embedded.cpp:386-396 | kit/theme.rs:77; assets/themes/night-green.tdesktop-theme | есть | – | – |
| Авто-ночной режим по теме Windows | lang.strings:1095-1099; window/themes/window_theme.cpp:620 | kit/theme.rs:86, 125; main.rs:107, 126; settings/window/themes.rs:96 | есть | – | – |
| Переключатель «Ночной режим» в главном меню | lang.strings:17; window/window_main_menu.cpp:364-366 | people/profile.rs:1248; settings/window/themes.rs:138 | есть | – | – |
| Акцентный цвет темы | lang.strings:930-931; window/themes/window_themes_embedded.cpp:229, 519 | отсутствует | нет | перекраска палитры по оттенку | M |
| Своя тема из файла `.tdesktop-theme` | window/themes/window_theme.cpp:263 | разбор текста палитры есть (kit/theme.rs:37-59), открыть свой файл нельзя | частично | выбор файла, распаковка zip, фон из темы | M |
| Облачные темы, «Показать все темы», редактор тем | lang.strings:817-820, 1150-1159; window/window.style:151-155 | отсутствует | нет | список и применение облачных тем, редактор | L |
| Темы отдельных чатов | ui/chat/chat_theme.cpp:391-410 | цвета есть, узора нет; chats/wall.rs:24-25, 192, 198 | частично | узор, 3–4 цвета градиента | M |
| Обои: галерея Telegram, файл, плитка, размытие, затемнение | lang.strings:814-816, 821, 1149, 1166, 1174 | 5 своих градиентов и своё фото; kit/backdrop.rs:17-35, 118-163 | частично | галерея обоев Telegram, плитка, размытие, ползунок затемнения | M |
| Шрифт интерфейса на выбор | lang.strings:1100 | только Open Sans; ui/mod.rs:58 | нет | выбор семейства | S |
| Масштаб интерфейса | lang.strings:841-842; settings/settings.style:97-109 | только размер текста сообщений 12…20; settings/window/mod.rs:32; settings/window/main_page.rs:220-262 | частично | общий масштаб всех размеров | M |

Расхождения цветов по именам палитры (Classic и Night взяты из `assets/themes/base.palette` и `night.tdesktop-theme`, которые совпадают с эталоном; столбец Rustgram: схема Claude из `assets/themes/claude.tdesktop-theme`, до пачки 1 она была умолчанием):

| Имя | Эталон Classic | Эталон Night (Tinted) | Rustgram по умолчанию |
|---|---|---|---|
| windowBg | #ffffff | #17212b | #262624 |
| windowFg | #000000 | #f5f5f5 | #faf9f5 |
| windowSubTextFg | #999999 | #708499 | #a6a49b |
| windowBgActive | #40a7e3 | #5288c1 | #c6613f |
| windowActiveTextFg | #168acd | #6ab3f3 | #e08a6d |
| activeButtonBg | windowBgActive | #2f6ea5 | #c6613f |
| shadowFg | #00000018 | #04080e56 | #dedcd11a |
| menuIconFg | #999999 | #6c7883 | #a6a49b |
| titleBg | windowBgOver | #1f2936 | #1a1918 |
| sideBarBg | #293a4c | #0e1621 | #1a1918 |
| dialogsBg | windowBg | windowBg | #1f1e1d |
| dialogsBgActive | #419fd9 | #2b5278 | #3a3a37 |
| dialogsUnreadBg | windowBgActive | #4082bc | #c6613f |
| topBarBg | windowBg | #17212b | #1f1e1d |
| msgInBg | windowBg | #182533 | #353532 |
| msgOutBg | #effdde | #2b5278 | #141413 |
| msgOutServiceFg | #45a32d | #90caff | #e08a6d |
| historyOutIconFg | #57b84c | #6bbfff | #d97757 |
| historyLinkInFg | windowActiveTextFg | #70baf5 | #e8a089 |
| msgServiceBg | #517c417f | #213040d5 | #141413cc |
| historyComposeAreaBg | msgInBg | #17212b | #30302e |
| boxBg | windowBg | #17212b | #30302e |
| chatBg (не имя эталона) | обои с узором | #0e1621 (background.png) | #262624 |

Что в Claude-схеме устроено иначе, чем в любой теме эталона: свои сообщения темнее чужих (`msgOutBg` темнее `msgInBg`), список чатов темнее фона чата, акцент оранжевый вместо синего, имена и аватары людей перекрашены (`historyPeer1…8`, claude.tdesktop-theme:162-185).

## Размеры и отступы

### Окно и колонки

| Элемент | Параметр | Эталон (значение, файл:строка) | Rustgram (значение, файл:строка) | Статус | Что поправить | Объём |
|---|---|---|---|---|---|---|
| Окно | минимальный размер | 380×480; window/window.style:13-14 | 380×480; main.rs:96; app/layout.rs:18 | есть | – | – |
| Окно | размер по умолчанию | 800×600, на больших экранах 1024×768; window/window.style:15-18 | всегда 1024×768; main.rs:93 | частично | на малых экранах 800×600 | S |
| Заголовок окна | высота | 24 (`windowTitleHeight`, lib_ui/ui/widgets/widgets.style:1571, 1582-1583; тот же `defaultWindowTitle` в calls/calls.style:561) | 24; ui/mod.rs:59; ui/frame.rs:399 | есть | – | – |
| Кнопки заголовка | ширина, значки, красная «закрыть» | 36×24 (`windowTitleButtonWidth`, lib_ui/ui/widgets/widgets.style:1570-1581); значки title_button_* и красная «закрыть» (`titleButtonCloseBg…`): widgets.style:1593-1662; calls/calls.style:524-554 | 36×24; ui/frame.rs:381-405 | есть | – | – |
| Колонка папок | ширина | 72; window/window.style:237 | 72; ui/mod.rs:60 | есть | – | – |
| Кнопка папки | высота, подпись, шрифт | 62, подпись с 40, 11 semibold; window/window.style:238-245 | 62, 40, 11 semibold; ui/chat_list.rs:60-75 | есть | – | – |
| Кнопка папки | счётчик | высота 17, обводка 2, 12 semibold, позиция (3, 7); window/window.style:246-252 | 17, обводка 2, 12 semibold, top 5; ui/chat_list.rs:79-92 | частично | позицию считать как `badgePosition` | S |
| Кнопка главного меню в колонке папок | высота | 54; window/window.style:264-268 | 54; ui/chat_list.rs:146-159 | есть | – | – |
| Кнопка главного меню | точка непрочитанного в других аккаунтах | значок dialogs_menu_unread; window/window.style:269-276 | значок всегда один; ui/chat_list.rs:155 | нет | второй значок с точкой | S |
| Низ колонки папок | кнопки | только «Edit» папок; window/window_filters_menu.cpp:214-217 | «Создать» и своя кнопка «Настройки» 62; ui/chat_list.rs:110-138, 172-195 | частично | решить, оставлять ли «Настройки» в колонке: в эталоне её нет | S |
| Колонка чатов | мин. и макс. ширина | 260 и 540; window/window.style:42-43 | 260 и 540; app/layout.rs:14-15 | есть | – | – |
| Колонка чата | мин. ширина | 380; window/window.style:44 | 380; app/layout.rs:16 | есть | – | – |
| Третья колонка (профиль) | ширина | 292…392; window/window.style:45-46 | 324…392; people/profile.rs:20-21; ui/frame.rs:44 | частично | нижняя граница 292 | S |
| Свёрнутый список чатов | ширина | 10+46+10 = 66; dialogs/dialogs.style:97-98 | 66; app/layout.rs:12 | есть | – | – |
| Режим одной колонки | порог ширины окна | 260+380 = 640; window/window_session_controller.cpp:2913-2924 | 72+260+380 = 712; app/layout.rs:78-80 | частично | порог 640 | S |
| Широкий чат | все пузыри слева при ширине чата от 880 | window/window.style:48; lang.strings:822 | исходящие всегда справа; ui/bubble.rs:272-274 | нет | настройка и выравнивание | M |
| Граница колонок | линия | 1px shadowFg (`lineWidth: 1px`, lib_ui/ui/basic.style:62); mainwidget.cpp:3024 | 1px shadowFg; ui/conversation.rs:33-34 | есть | – | – |
| Ручка ширины списка | ширина захвата | 6; ui/chat/chat.style:203; mainwidget.cpp:3095 | 8; app/layout.rs:401-410 | есть | – | – |
| Полосы прокрутки | вид | `defaultScrollArea` (lib_ui/ui/widgets/widgets.style:808-828): полоса 10, бегунок 4 (отступ 3 с боков) со скруглением 2, отступы 3 сверху и снизу, мин. длина бегунка 20 (`minHeight`), а в `ElasticScroll` (список чатов, история) 40 (`scrollBarMin`, :829; lib_ui/ui/widgets/elastic_scroll.cpp:114), цвета scrollBarBg и scrollBg (lib_ui/ui/colors.palette:62-65), проявляется при прокрутке и наведении за 150 мс, гаснет через 1000 мс; в истории своя: полоса 12, бегунок 6, скругление 3 (ui/chat/chat.style:187-201); dialogs/dialogs.style:875 | свой элемент, kit/scroll.rs:25-160: полоса 10, бегунок 4 со скруглением 2, отступы 3, мин. длина 20, в списке чатов и истории 40; в истории 12 и 6 с цветами historyScroll…; в окошках `defaultSolidScroll` (14, не прячется); в панели эмодзи `emojiScroll` (7, бегунок 3 с круглыми концами, отступы 3, не прячется; chat_helpers/chat_helpers.style:825-832); проявляется при прокрутке, при входе мыши в список и под мышью за 150 мс, гаснет через 1000 мс, бегунок тянется, клик по полосе переносит его (kit/scroll.rs:185-378); при первом показе вспыхивает только там, где в эталоне `ElasticScroll` (список чатов, история). Подключена: ui/chat_list.rs:691, ui/conversation.rs:404, settings/window/main_page.rs:121, stickers/panel.rs:264, messages/forward.rs:152, people/contacts.rs:183, kit/boxes.rs:854, 1021, chats/tidy.rs:151, groups/journal.rs:789, groups/manage/joining.rs:209, groups/manage/pages.rs:538, messages/seen.rs:143, people/looks.rs:127, search/filters.rs:444, settings/tunes.rs:120 | частично | остальные прокручиваемые места (профиль, окошки отдельных функций, списки звонков и статей: около 50 мест с `overflow_y_scroll`, записанных не в одну строку) без полосы; подключаются `kit::scroll::scrolled(id, div, \|bar\| bar.solid())`. В длинной истории бегунок длиннее настоящего, пока строки выше не измерены (GPUI `ListState` знает высоту только нарисованных строк) | S |

### Список чатов

| Элемент | Параметр | Эталон (значение, файл:строка) | Rustgram (значение, файл:строка) | Статус | Что поправить | Объём |
|---|---|---|---|---|---|---|
| Строка чата | высота | 62; dialogs/dialogs.style:91, 96 | 62; ui/mod.rs:61; ui/chat_list.rs:652 | есть | – | – |
| Фото в строке | размер и место | 46 в (10, 8); dialogs/dialogs.style:97-98 | 46 в (10, 8); ui/chat_list.rs:664-668 | есть | – | – |
| Имя | место, шрифт | слева 68, сверху 10, semibold; dialogs/dialogs.style:99-100 | 68, 10, semibold; ui/chat_list.rs:706-708, 732 | есть | – | – |
| Текст последнего сообщения | место | слева 68, сверху 34; dialogs/dialogs.style:101-102 | 68, 34; ui/chat_list.rs:780-782 | есть | – | – |
| Дата | шрифт, отступ | 13, отступ 5; dialogs/dialogs.style:88-89 | 13, 5; ui/chat_list.rs:769-775 | есть | – | – |
| Счётчик непрочитанных | размеры | высота 19, 12 bold, поля 5; dialogs/dialogs.style:78-80 | 19, 12 semibold, 5; ui/widgets.rs:41-56; ui/chat_list.rs:828-829 | есть | – | – |
| Значок типа чата | отступ и сдвиг | отступ 3, сдвиги (1, 4) и (3, 4); dialogs/dialogs.style:388-398 | 3, (1, 4), (3, 4); ui/chat_list.rs:617-621, 711-718 | есть | – | – |
| Галочки в списке | место и сдвиг | место 20, сдвиги (10, 4) и (5, 4); dialogs/dialogs.style:405-415 | 20, (10, 4), (5, 4); ui/chat_list.rs:757-767 | есть | – | – |
| Точка «в сети» | размер | 10 с обводкой 2, сдвиг (0, 2); dialogs/dialogs.style:185-187 | 14 с отступом 2; chats/rows.rs:155-174 | есть | – | – |
| Поле поиска | размеры | высота 35, радиус 18, поля (7, 7), текст (12, 8, 30, 5); dialogs/dialogs.style:92, 315-340 | высота 35 в полосе 54, радиус 18, поля 11 (54 рядом с кнопкой меню), текст (12, 8, 30, 5); ui/chat_list.rs:404-452 | есть | – | – |
| Поле поиска в фокусе | фон и рамка | фон filterInputActiveBg, рамка 2 windowBgRipple; dialogs/dialogs.style:316-333 | фон filterInputActiveBg, рамка 2 windowBgRipple; ui/chat_list.rs:389-393, 449-452 | есть | – | – |
| Кнопка меню в одной колонке | размер | 40×40, ripple 40; dialogs/dialogs.style:288-299 | 40×40 в (7, 7), круглая волна 20; ui/chat_list.rs:419-438 | есть | – | – |
| Строка с метками папок | высота | 72, текст с 30, метка с 52, шрифт 10; dialogs/dialogs.style:114-118, 158-161 | 72, текст с 30, метка с 52, шрифт 10; ui/chat_list.rs:679-684; chats/labels.rs:130-172 | есть | – | – |
| Строка группы с темами | высота | 80, строка тем 21; dialogs/dialogs.style:119-125 | 80 (96 с метками), строка тем 21 с 32, текст с 53; ui/chat_list.rs:679-684, 970-988; chats/forum.rs:238-286 | есть | – | – |
| Мини-картинки в превью | размер | 16, радиус 2, шаг 2; dialogs/dialogs.style:497-501 | 16, радиус 2, шаг 2, справа 3, сверху 1, до трёх; chats/rows.rs:338-382 | есть | – | – |
| Строка архива | вид | значок archive_userpic на круге; dialogs/dialogs.style:399 | круг 46 со значком; ui/chat_list.rs:267-329 | есть | – | – |
| Лента историй, развёрнутая | размеры | высота 77, фото 42 в (10, 9), имя с 56, 11; dialogs/dialogs.style:810-824 | 77, кольцо 50 вокруг 42, имя 11; stories/story.rs:452-519 | есть | – | – |
| Лента историй, свёрнутая | размеры | высота 35, фото 21, шаг 16; dialogs/dialogs.style:795-808 | до трёх фото 21 с шагом 16 в конце поля поиска, нажатие раскрывает ленту 77; stories/story.rs:451-510; ui/chat_list.rs:394-396, 521 | частично | переход между свёрнутой и развёрнутой лентой без превращения фото (раскрывается высота); раскрытия протяжкой списка вниз нет | S |
| Вкладки папок в узком окне | размеры | высота 33, поля 9, подпись semibold; dialogs/dialogs.style:878-900 | 33, 9, semibold, полоса 3; ui/chat_list.rs:199-264 | есть | – | – |
| «Подключение…» | вид | плашка в левом нижнем углу с кольцом 20, линия 2; window/window.style:157-175 | плашка 34 в левом нижнем углу с кольцом 20, линия 2; ui/chat_list.rs:612-639; chats/list.rs:359-384 | частично | дуга кольца постоянной длины (в эталоне она растёт и сжимается); нет значка прокси и ссылки «повторить» | S |
| Кнопка «вверх» в списке чатов | вид | круглая, как «вниз» в чате; dialogs/dialogs_widget.cpp:1523-1527 | круг 42 в (17, 7) от правого нижнего угла, появляется после 240; chats/list.rs:176-213 | есть | – | – |
| Пустой список | подпись | высота блока 160, windowSubTextFg; dialogs/dialogs.style:269-275 | блок 160, windowSubTextFg; chats/list.rs:215-242 | есть | – | – |

### Шапка чата

| Элемент | Параметр | Эталон (значение, файл:строка) | Rustgram (значение, файл:строка) | Статус | Что поправить | Объём |
|---|---|---|---|---|---|---|
| Шапка | высота | 54; info/info.style:900 | 54; ui/mod.rs:63 | есть | – | – |
| Имя и статус | место | слева 17, имя с 8, статус с 28; info/info.style:904-905 | 17, 8, 28; ui/conversation.rs:239-259 | есть | – | – |
| Кнопки поиска, звонка, профиля | размер | 40×54, значок в (4, 11), ripple 40; info/info.style:909-921, 939-951 | 40, (4, 11), ripple радиус 19; ui/conversation.rs:153-162 | есть | – | – |
| Кнопка меню «⋮» | размер | 44, значок в (16, 17), сдвиг −5; info/info.style:928-938 | 44, (16, 17), −5, без ripple; ui/conversation.rs:282-295 | частично | ripple | S |
| Кнопка «назад» | ширина | 52; info/info.style:897-899 | 52; ui/conversation.rs:190-200 | есть | – | – |
| Фото в шапке (одна колонка) | размер | 42 в области 52×54; info/info.style:956-958 | 42; ui/conversation.rs:188, 222 | есть | – | – |
| Полоса закреплённого | размеры | высота 49, черта 2×36, отступ 10; chat_helpers/chat_helpers.style:1197; ui/chat/chat.style:92-94 | 49, 2×36, 10; messages/pinned.rs:17, 158-180 | есть | – | – |
| Панель выбранных сообщений | кнопки | `defaultActiveButton`: высота 34, текст с 8, semibold (lib_ui/ui/widgets/widgets.style:719-742), отступ 10; info/info.style:953 | 34, радиус 6; messages/batch.rs:185-199 | есть | – | – |
| Полоса звонка над чатом | высота | 38; calls/calls.style:377 | 38; calls/call.rs:1089; calls/group_view.rs:154 | есть | – | – |
| Плеер над чатом | высота | 35; media/player/media_player.style:84 | 35; ui/frame.rs:88-93 | есть | – | – |

### Пузырь и текст

| Элемент | Параметр | Эталон (значение, файл:строка) | Rustgram (значение, файл:строка) | Статус | Что поправить | Объём |
|---|---|---|---|---|---|---|
| Пузырь | макс. ширина | 430; ui/chat/chat.style:14 | 430; ui/mod.rs:64 | есть | – | – |
| Пузырь | мин. ширина | 160; ui/chat/chat.style:22 | не задана, только по содержимому; ui/bubble.rs:321, 373 | частично | нижняя граница 160 | S |
| Пузырь | поля | 11 по бокам, 8 сверху и снизу; ui/chat/chat.style:25 | 11 и 8; ui/bubble.rs:448-449 | есть | – | – |
| Строка сообщения | отступы | слева 16, справа 56, сверху 6 (слитные 0), снизу 2; ui/chat/chat.style:52-53 | 16, 56, 6 или 0, 2; ui/bubble.rs:177, 248-249, 274, 276 | есть | – | – |
| Пузырь | скругления | большое 16, малое 6 (`roundRadiusLarge: 6px`, lib_ui/ui/basic.style:107); ui/chat/chat.style:326-327 | 16 и 6; ui/mod.rs:65-66; ui/bubble.rs:327-340 | есть | – | – |
| Пузырь | тень снизу | 2px, цвет msgInShadow или msgOutShadow; ui/chat/chat.style:54; ui/chat/message_bubble.cpp:189-206 | тени нет; ui/bubble.rs:445-455 | нет | полоса 2px под пузырём | S |
| Фото автора в группе | размер и место | 33, место 40, слева 14; ui/chat/chat.style:23-24, 329 | 33, 40, слева 16; ui/bubble.rs:276-281; ui/mod.rs:67 | частично | фото на 14 от края | S |
| Имя автора | шрифт, цвет | semibold, historyPeerNNameFg; ui/chat/chat.style:16-17 | semibold, peer_name; ui/bubble.rs:464-475 | есть | – | – |
| Время в пузыре | шрифт и место | 13; место 12, сдвиг (2, 5); ui/chat/chat.style:21, 99-100 | 13; right 9, bottom 3; ui/bubble.rs:57-58, 603-611 | есть | – | – |
| Галочки | место | 24, позиция (−17, −19); ui/chat/chat.style:238-239 | 24, (−15, −15) с учётом сдвига значка; ui/mod.rs:72; ui/bubble.rs:614-627 | есть | – | – |
| Цитата ответа в пузыре | поля и черта | поля (10, 2, 4, 2), черта 3, радиус 5, отступы 2; chat_helpers/chat_helpers.style:1333-1339; ui/chat/chat.style:63-64 | высота 40, pl 11, pr 6, черта 3, радиус 5; ui/bubble.rs:71-83, 521-523 | есть | – | – |
| Сервисное сообщение | поля и шрифт | поля (12, 3, 12, 4), отступы (10, 10, 10, 2), semibold; ui/chat/chat.style:18, 95-96 | те же; ui/widgets.rs:63-72; ui/conversation.rs:358-359 | есть | – | – |
| Полоса «Непрочитанные» | размеры | высота 32, отступ 8, semibold; ui/chat/chat.style:353-355 | 32, 8, semibold; messages/unread.rs:55-66 | есть | – | – |
| Время поверх фото | поля | отступ 4, поля (8, 2); ui/chat/chat.style:102-103 | 4, (8, 2), радиус 11; ui/pictures.rs:60-75; ui/bubble.rs:343-344 | есть | – | – |
| Медиа | предельные размеры | 430, стикер 224, GIF 320, мин. фото 100, кружок 240; ui/chat/chat.style:168-173 | те же; ui/mod.rs:68-71; media/playback.rs:23 | есть | – | – |
| Альбом | зазор | 4; ui/chat/chat.style:512 | 4; media/album.rs:9-10 | есть | – | – |
| Файл | раскладка | круг 44, поля (12, 8, 10, 8), имя с 12, статус с 34, мин. ширина 268; ui/chat/chat.style:381-387, 424 | 44, текст с 1+44+11, мин. 268−22; media/playback.rs:25-26, 558, 633 | есть | – | – |
| Волна голосового | столбики | ширина 2, шаг 1, высота 3…17; ui/chat/chat.style:430-433 | 2, шаг 3, 3…17; media/playback.rs:690-708 | есть | – | – |
| Крупные эмодзи | размер | 36, шаг 4; ui/chat/chat.style:596-599 | 36 и 4; ui/pictures.rs:316 | есть | – | – |
| Реакции под сообщением | размер плашки | значок 18, поля (5, 2, 7, 2), высота 22, между 4; ui/chat/chat.style:678-692 | высота 26, pl 7, между 4; messages/interact.rs:27-28, 651-657 | частично | высота 22 и поля | S |
| Кнопки бота под сообщением | размеры | высота 36, зазор 2+2, поля 10; ui/chat/chat.style:281-287 | 36, зазор 4, поля 10, радиус 8; messages/interact.rs:24-25, 536-538 | есть | – | – |
| Кнопка комментариев | высота | 40; ui/chat/chat.style:559-562 | 38; messages/interact.rs:30 | частично | 40 | S |
| Опрос | полоса результата | высота 4, радиус 2, мин. 4; boxes/polls.style:35-37 | 4, 2, 4; messages/interact.rs:776-781 | есть | – | – |
| Превью ссылки | поля и черта | поля (10, 5, 7, 7), черта 3, радиус 5; ui/chat/chat.style:107-109; chat_helpers/chat_helpers.style:1333-1339 | pl 10, pr 8, py 5, черта 3, радиус 5; messages/previews.rs:191-198 | есть | – | – |
| Блок кода | заголовок | 20 с языком и кнопкой копирования; chat_helpers/chat_helpers.style:1350-1355 | радиус 5, черта 3; messages/rich.rs:554-560 | есть | – | – |
| Текст сообщений | размер и шрифт | 13 (`msgFont: font(fsize)`, `fsize: 13px` в lib_ui/ui/basic.style:53), Open Sans (файлы в lib_ui/fonts: Regular, Italic, SemiBold, SemiBoldItalic; семейство задано в lib_ui/ui/style/style_core_font.cpp:199); ui/chat/chat.style:15 | 13, Open Sans, строка 18; ui/mod.rs:58, 62; ui/frame.rs:237-239 | есть | – | – |

### Поле ввода

| Элемент | Параметр | Эталон (значение, файл:строка) | Rustgram (значение, файл:строка) | Статус | Что поправить | Объём |
|---|---|---|---|---|---|---|
| Панель ввода | высота | мин. 46, поле до 224; chat_helpers/chat_helpers.style:1378, 1384-1386 | 46 и 224; ui/conversation.rs:450, 492 | есть | – | – |
| Кнопка скрепки | размер | 44×46, ripple 40; chat_helpers/chat_helpers.style:1384-1394 | 44×46, ripple радиус 20; ui/conversation.rs:140-152, 484 | есть | – | – |
| Кнопка отправки | размер | 44×46, справа 2; chat_helpers/chat_helpers.style:1380, 1483 | 44×46, 2; ui/conversation.rs:587-590 | есть | – | – |
| Кнопка эмодзи | круг | линия 1.5; chat_helpers/chat_helpers.style:1425 | круг 20, линия 1.5; ui/conversation.rs:568-578 | есть | – | – |
| Панель ответа и правки | размеры | высота 49, значок в (7, 7), текст с 53, крестик 49; chat_helpers/chat_helpers.style:1195-1215 | те же; ui/composer.rs:169-209 | есть | – | – |
| Панель ответа | миниатюра фото | 32 с полями (7, 4, 4, 4); ui/chat/chat.style:65-66 | миниатюры нет; ui/composer.rs:185-201 | нет | миниатюра слева от текста | S |
| Клавиатура бота вместо ввода | кнопки | высота 38, зазор 10, шрифт 15 semibold; ui/chat/chat.style:286-300 | мин. 36, зазор 8, 13, радиус 6; messages/interact.rs:274-283 | частично | 38, 10, шрифт 15 semibold | S |
| Панель записи голосового | состав | точка радиус 5, время 13, замок 75×133, блобы 23…37, 40…47, 43…50; history/view/controls/history_view_voice_record_bar.style:14-31; chat_helpers/chat_helpers.style:1517-1522 | точка 10, один круг 23…37, замка и волны нет; media/record_bar.rs:279-335 | частично | замок, полоса отмены, волна после остановки | M |
| Панель эмодзи | размеры | ширина 345, высота 0.75 доступной в пределах 278…640, радиус 8; chat_helpers/chat_helpers.style:542-545, 551 | 345, 0.75, 278…640, 8; stickers/panel.rs:20, 376; ui/conversation.rs:406-409 | есть | – | – |
| Ячейка эмодзи | размер | 37, по вертикали минус 1; chat_helpers/chat_helpers.style:837-838 | 8 в ряд, высота 36; stickers/panel.rs:22, 197-198 | есть | – | – |
| Ячейка стикера | размер | мин. 64, поле 11; chat_helpers/chat_helpers.style:639-642 | 5 в ряд; stickers/panel.rs:23, 241 | есть | – | – |
| Подсказки @, # и команд | строка | высота 40, фото 33; chat_helpers/chat_helpers.style:938-944 | 40, фото 28; messages/hints.rs:17, 322 | частично | фото 33 | S |

### Панели и меню

| Элемент | Параметр | Эталон (значение, файл:строка) | Rustgram (значение, файл:строка) | Статус | Что поправить | Объём |
|---|---|---|---|---|---|---|
| Всплывающее меню | пункт | `menuWithIcons` (lib_ui/ui/widgets/widgets.style:1696-1701): поля (54, 8, 17, 8), значок в (15, 5); ширина 156…300 (`defaultMenu`, :981-982), радиус 8 (`defaultPopupMenu`, :996), поля списка сверху и снизу 5 (:1711); производное с теми же 54 и 8 в window/window.style:20-23 | pl 54, pr 17, py 8, значок (15, 5), мин. 156, радиус 8; ui/widgets.rs:75-118 | есть | – | – |
| Главное меню | ширина | 274; window/window_main_menu.style:10 | 274; people/profile.rs:1143 | есть | – | – |
| Шапка главного меню | раскладка | высота 134, фото 48 в (24, 20), имя с 84, статус с 103; window/window_main_menu.style:11-13, 29-32; window/window.style:116-119 | фото 48 в (24, 24), имя с 84; people/profile.rs:1152-1165 | частично | фото на 20 сверху | S |
| Пункты главного меню | поля | (61, 11, 20, 9), значок слева 21, semibold; window/window.style:120-125 | высота 40, pl 61, pt 11, значок 21; people/profile.rs:1115-1122 | есть | – | – |
| Тост | размеры и место | поля (19, 13, 19, 12), радиус 8, отступ от краёв 13, макс. 480 (`defaultToast`, lib_ui/ui/widgets/widgets.style:1551-1561); обычный текстовый тост берёт `defaultMultilineToast`: ширина 160…360 (:1563-1566; lib_ui/ui/toast/toast.h:76); место: по центру окна по обеим осям (lib_ui/ui/toast/toast_widget.cpp:460-462, 470-471), прижатый к краю вариант выезжает от верха или низа с отступом 13 (:476-491); производные ui/chat/chat.style:314-323 | поля (19, 13, 19, 12), радиус 8, ширина 160…360, по центру окна под заголовком по обеим осям, поверх меню; ui/frame.rs:225-253 | есть | – | – |
| Подсказка при наведении | tooltip | `Ui::Tooltip` (lib_ui/ui/widgets/tooltip.cpp:210-220), задержка 1000 мс (tooltip.cpp:592; calls/calls_emoji_fingerprint.cpp:27, 209); вид `defaultTooltip` (lib_ui/ui/widgets/widgets.style:1277-1289): фон tooltipBg, рамка 1px tooltipBorderFg, радиус 3, поля (5, 2, 5, 2), шрифт 13, не шире 800 и не длиннее 12 строк, сдвиг от курсора (−20, 20); появляется и исчезает без анимации, пропадает при движении мыши (tooltip.cpp:66-77) | kit/tooltip.rs:16-190: появляется через 1000 мс, вид `defaultTooltip` (фон tooltipBg, рамка 1 tooltipBorderFg, радиус 3, поля (5, 2, 5, 2), шрифт 13, не шире 800 и не длиннее 12 строк), левый край в 20 левее курсора и 20 ниже его, с переносом у краёв окна, без анимации, пропадает, когда мышь сдвинулась дальше 10 или нажата. У кнопок (`tip`) приходит раз после входа мыши, как `InstallTooltip`; в сообщениях (`tip_at_rest`) возвращается после каждой секунды покоя, как у `HistoryInner` (history/history_inner_widget.cpp:5773-5781). Подключена: время сообщения (ui/bubble.rs:604), кнопка новой истории (stories/story.rs:585), сокращённые счётчики реакций (messages/interact.rs:669) | частично | текст подсказки времени числовой, `27.12.2026 02:21:44`: эталон пишет дату словами по `QLocale::LongFormat` (history/view/history_view_element.cpp:733-736), а в строках языка месяцы есть только в именительном падеже (`lng_month1`…) и дни недели только краткие; дат правки и исходного сообщения нет (в `Message` только `edited: bool`: telegram/model.rs:308-311); нет подсказок у времени на картинках (ui/pictures.rs:61), у «переслано от», у ссылок, у эмодзи панели и у кнопок клавиатуры бота; подсказка рисуется внутри окна, а не отдельным окном | S |
| Окно уведомления | размеры | 320×80 мин., фото 62 в (9, 9), отступы 6 и 7, крестик 30; window/window.style:53-78 | те же; app/notify.rs:51-57, 721, 812 | есть | – | – |

### Окна-диалоги

| Элемент | Параметр | Эталон (значение, файл:строка) | Rustgram (значение, файл:строка) | Статус | Что поправить | Объём |
|---|---|---|---|---|---|---|
| Окно-диалог | ширина | 320, широкое 364 (`boxWidth`, `boxWideWidth`, lib_ui/ui/layers/layers.style:121-122); boxes/add_contact_box.cpp:1603; api/api_chat_filters.cpp:284 | 320 и 364; kit/boxes.rs:1044; media/attach.rs:447 | есть | – | – |
| Окно-диалог | радиус | 8 (`boxRadius`, lib_ui/ui/layers/layers.style:38); boxes/edit_privacy_box.cpp:1198 | 8; kit/boxes.rs:1045 | есть | – | – |
| Заголовок окна-диалога | высота и шрифт | высота 48, позиция (24, 13), шрифт 16 semibold (`boxTitleHeight`, `boxTitlePosition`, `boxTitleFont`, lib_ui/ui/layers/layers.style:73, 85-86); boxes/send_files_box.cpp:740 | 48, (24, 13), 16 semibold; kit/boxes.rs:1051-1057 | есть | – | – |
| Текст окна-диалога | шрифт | 14, строка 22 (`boxFontSize`, lib_ui/ui/basic.style:56; `boxLabelStyle`, lib_ui/ui/layers/layers.style:51-53), поля (24, 14, 24, 8) (`boxPadding`, layers.style:123); dialogs/dialogs.style:281 | 13; kit/boxes.rs:1059 | частично | 14, высота строки 22 | S |
| Кнопки окна-диалога | размеры | высота 34, ширина по тексту плюс 30, шрифт 14 semibold (`defaultBoxButton`, lib_ui/ui/layers/layers.style:40-49), радиус 4 (`buttonRadius`, lib_ui/ui/widgets/widgets.style:717), поля ряда кнопок (6, 10, 10, 10) (`defaultBox`, layers.style:128-131); boxes/delete_messages_box.cpp:88 | 36, поля 14, радиус 6, шрифт 13 semibold; kit/boxes.rs:188-203, 1063-1067 | частично | высота 34, поля 15, радиус 4, шрифт 14 | S |
| Флажок | размер | `defaultBoxCheckbox` (lib_ui/ui/layers/layers.style:65-69) на `defaultCheck` (lib_ui/ui/widgets/widgets.style:842-851): квадрат 22, линия 2, радиус 3 (lib_ui/ui/widgets/checkbox.cpp:252), подпись шрифтом 14 в 12 от флажка; settings/settings.style:203 | 18, радиус 4, рамка 2; kit/toggles.rs:13-22 | частично | квадрат 22, радиус 3, подпись 14 | S |
| Переключатель | размер | `defaultToggle` (lib_ui/ui/widgets/widgets.style:863-878): всего 34×20, дорожка 28×14, бегунок 16 с обводкой 2 и заливкой windowBg, шире дорожки (lib_ui/ui/widgets/checkbox.cpp:78-80, 86-108); info/info.style:592 | всего 34×20, дорожка 28×14, бегунок 16 с обводкой 2 цветом дорожки и заливкой windowBg, шире дорожки; kit/toggles.rs:45-55 | есть | – | – |
| Радио-кнопка | размер | `defaultRadio` (lib_ui/ui/widgets/widgets.style:852-862): место 22, кольцо 20 линией 2, точка 10 (lib_ui/ui/widgets/checkbox.cpp:389-391, 413-427); boxes/polls.style:42 | место 22, кольцо 20 линией 2, точка 10; kit/toggles.rs:25-36 (строки настроек и окошек через settings/window/rows.rs:63-65, список прокси settings/proxies.rs:266, 304, 338) | есть | – | – |
| Окно отправки файлов | размеры | превью 308, поля (28, 28, 28, 18); boxes/boxes.style:30, 188 | ширина 364, поля 28, превью 308; media/attach.rs:352, 447-466 | есть | – | – |
| Строка человека в списке контактов | раскладка | высота 56, фото 42 в (16, 7), имя (74, 9), статус (74, 30); boxes/boxes.style:45-46, 73-78 | высота 54, фото 42, слева 24, текст с 78; people/contacts.rs:146-155 | частично | высота 56, фото с 16, текст с 74 | S |
| QR входа | размеры | макс. 180, поле 12, радиус 8, центр 44, подписи 292; intro/intro.style:172-175 | те же; app/login.rs:59-94, 158 | есть | – | – |
| Шаг входа | ширина | 380, высота 384, обложка 208; intro/intro.style:13, 70, 73 | колонка 300 по центру; app/login.rs:177-219 | частично | раскладка шага с обложкой | S |
| Ввод кода | вид | отдельные клетки высотой 50, шрифт 20; intro/intro.style:121-124 | одно поле 300, шрифт 16; app/login.rs:177-182 | частично | клетки по цифрам | S |

### Профиль

| Элемент | Параметр | Эталон (значение, файл:строка) | Rustgram (значение, файл:строка) | Статус | Что поправить | Объём |
|---|---|---|---|---|---|---|
| Профиль | ширина | 324…392; info/info.style:409-410 | 324…392; people/profile.rs:20-21 | есть | – | – |
| Верхняя панель раздела | высота | 54; info/info.style:138 | 54; people/profile.rs:324 | есть | – | – |
| Обложка | фото, имя, статус | фото 80 с 24, имя с 113, статус с 134; info/profile/info_profile_top_bar.style:51-56 | 80, 24, 113, 134; people/profile.rs:419-453 | есть | – | – |
| Кнопки действий | размеры | высота 52, значок 23 с 6, подпись 11 обычным, поля (18, 0, 18, 16), зазор 10; info/info.style:370-381; info/profile/info_profile_top_bar.style:70 | 52, радиус 8, подпись 11 semibold, поля 19 и 16; people/profile.rs:375-403, 419-421 | частично | подпись не полужирная, поля 18 | S |
| Поля с подписью (телефон, имя) | поля | (23, 9, 20, 7); info/profile/info_profile_actions.style:10 | слева 23; people/profile.rs:528 | есть | – | – |
| Кнопки разделов (медиа, файлы) | поля | (79, 10, 8, 8), значок в (20, 3); info/info.style:563, 597-606 | высота 38, текст с 79, значок в (20, 3); people/profile.rs:567-582 | есть | – | – |
| Строка файла в разделах «Файлы» и «Музыка» | раскладка | файл: значок 70, имя с 7, статус с 24, дата с 49; музыка: круг 36, поля (17, 7, 10, 6); overview/overview.style:91-94, 118-119 | любая строка 60, круг 44 в (18, 8), текст с 74; people/profile.rs:1015-1029 | частично | свои раскладки для файлов и музыки | S |
| Сетка медиа | отступы | слева 3, шаг 2; info/info.style:688-689 | 3 и 2; people/profile.rs:860 | есть | – | – |
| Участники | раскладка | фото в (18, 6), имя (79, 11), статус (79, 31); info/info.style:631-635 | высота 54, текст с 79; people/profile.rs:818-824 | есть | – | – |

### Настройки

| Элемент | Параметр | Эталон (значение, файл:строка) | Rustgram (значение, файл:строка) | Статус | Что поправить | Объём |
|---|---|---|---|---|---|---|
| Окно настроек | ширина слоя | 392; info/info_layer_widget.cpp:267-278; info/info.style:410 | 392, макс. высота 680, радиус 8; settings/window/mod.rs:28; settings/window/main_page.rs:79 | есть | – | – |
| Верхняя панель слоя | высота | 56; info/info.style:262 | 54, заголовок 16 semibold; settings/window/main_page.rs:88-108 | частично | 56 | S |
| Строка со значком | поля | (60, 10, 22, 10), значок слева 20; settings/settings.style:13-17 | pl 60, 22, 10, значок (20, 8); settings/window/rows.rs:42-76 | есть | – | – |
| Строка без значка | поля | (22, 10, 22, 8); settings/settings.style:25-27 | 22 и 10; settings/window/rows.rs:42-55 | есть | – | – |
| Шапка настроек | фото | 100, блок 162; settings/settings.style:249-250 | фото 64, имя 15; settings/window/main_page.rs:161-168 | частично | фото 100 по центру | S |
| Заголовок секции и разделитель | вид | semibold windowActiveTextFg, разделитель boxDividerBg (`defaultSubsectionTitle`, calls/calls.style:15) | semibold windowActiveTextFg, разделитель 10; settings/window/rows.rs:92-115 | есть | – | – |

### Медиа-просмотр

| Элемент | Параметр | Эталон (значение, файл:строка) | Rustgram (значение, файл:строка) | Статус | Что поправить | Объём |
|---|---|---|---|---|---|---|
| Панель управления видео | размер | 480×72, радиус 9; media/view/media_view.style:45, 95 | 480×72, радиус 9; media/viewer.rs:59; media/viewer_film.rs:570 | частично | кнопка «во весь экран» стоит в 44 от правого края, на месте кнопки «картинка в картинке», которой пока нет; в эталоне она в 80 (media/view/media_view_playback_controls.cpp:496-503) | S |
| Зоны «вперёд» и «назад» | размер | ширина 90, круг под значком 36 (mediaviewIconOver), угловые кнопки 46×54; media/view/media_view.style:273-275 | 90, круг 36, угловые кнопки 46×54; media/viewer.rs:1329, :1525, :1533 | есть | – | – |
| Подпись под фото | поля | (11, 6), радиус 6; media/view/media_view.style:288-290 | (11, 6), 6; media/viewer.rs:1472 | есть | – | – |
| Имя и дата внизу | место | слева 14; media/view/media_view.style:267-271 | слева 14, заголовок на 47 и имя на 26 от низа; media/viewer.rs:1809 | есть | – | – |
| Полоса перемотки | место | media/view/media_view.style:33-35, 56-57 | линия 3, метка 12; media/viewer_film.rs:177, :625 | есть | – | – |
| Лента миниатюр альбома | размеры | высота 80, ширина 56…160; media/view/media_view.style:292-297 | высота 80, ширина 56…160, зазоры 3 и 12; media/viewer_thumbs.rs:13-18 | есть | – | – |
| Окно просмотра | вид | отдельное окно со своим заголовком, мин. 480×360; media/view/media_view.style:299-304 | слой внутри главного окна; ui/frame.rs:206-208; kit/anim.rs:94-97 | частично | отдельное окно во весь экран | M |
| Плашка «Сохранено» | поля | (55, 19, 29, 20); media/view/media_view.style:221-222 | (55, 19, 29, 20), галочка (23, 21), радиус 9; media/viewer.rs:1542 | есть | – | – |

### Истории

| Элемент | Параметр | Эталон (значение, файл:строка) | Rustgram (значение, файл:строка) | Статус | Что поправить | Объём |
|---|---|---|---|---|---|---|
| Окно истории | размер | макс. 540×960, радиус 8; media/view/media_view.style:479, 482 | те же; stories/story.rs:532, 618 | есть | – | – |
| Полоски прогресса | размеры | толщина 2, поля (8, 7, 8, 6), шаг 4; media/view/media_view.style:486-488 | 2, 8, 7, 4; stories/story.rs:571-585 | есть | – | – |
| Шапка истории | место | поля (12, 4, 12, 8), имя (50, 0), дата (50, 17); media/view/media_view.style:490-510 | слева 12, сверху 17, зазор 10; stories/story.rs:653-661 | есть | – | – |
| Поле ответа | радиус | 21; media/view/media_view.style:785 | 21, высота 42; stories/story.rs:757-758 | есть | – | – |
| Кнопки листания | размер | 64; media/view/media_view.style:483 | 48; stories/story.rs:600, 791-801 | частично | 64 | S |
| Соседние истории по бокам | вид | уменьшенные карточки 0.448…0.72; media/stories/media_stories_controller.cpp:74-77 | отсутствуют | нет | карточки соседних авторов | M |

### Звонки

| Элемент | Параметр | Эталон (значение, файл:строка) | Rustgram (значение, файл:строка) | Статус | Что поправить | Объём |
|---|---|---|---|---|---|---|
| Окно звонка | размер | отдельное окно 720×540, мин. 380×520; calls/calls.style:40-43 | карточка 320×440 внутри главного окна, радиус 12; calls/call_view.rs:501-503 | частично | отдельное окно своего размера | M |
| Фото, имя, статус | раскладка | фото 160 с 21, имя 21 semibold с 221, статус 14 с 254; calls/calls.style:59-65, 350-366 | имя 18/26, статус обычным; calls/call_view.rs:434-441, 509-513 | частично | размеры и места как в `callBodyLayout` | S |
| Кнопки звонка | размер | 68×79, круг 44, подпись 11; calls/calls.style:104-131 | ширина 74, круг 50, подпись 12; calls/call_view.rs:268-285 | частично | 68×79, круг 44, подпись 11 | S |
| Окно группового звонка | размер | 380×520; calls/calls.style:630-631 | ширина 380; calls/group_view.rs:562 | есть | – | – |

## Анимации

| Анимация | Что запускает | Длительность | Кривая | Что меняется | Эталон | Rustgram | Статус | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|---|---|
| Смена чата (слайд секции) | открытие чата | 240 (`slideDuration`, lib_ui/ui/basic.style:96) | easeOutCirc (window/window_slide_animation.h:44-46; формула: lib_ui/ui/effects/animation_value.cpp:75-85) | старое уезжает с затуханием, новое въезжает; в варианте без затухания старое сдвигается на 100 (`slideShift`, basic.style:97) | window/window_slide_animation.cpp:24, 116-119, 200-210 | 220 мс, ease-out cubic, проявление и сдвиг сообщений с 24px, старое не уезжает; ui/opening.rs:54; ui/conversation.rs:349-403 | частично | уход старой секции, сдвиг 100px, участие шапки и поля ввода, 240 мс и easeOutCirc | M |
| Возврат назад | Esc, «назад» | slideDuration | easeOutCirc | слайд в обратную сторону | window/window_slide_animation.cpp:18-22 | тот же сдвиг вправо, направление не меняется; ui/opening.rs:54; ui/frame.rs:104-106 | частично | обратное направление | S |
| Ширина списка чатов | переход в узкий вид | 120 (`universalDuration`, lib_ui/ui/basic.style:135) | easeOutCirc | ширина колонки | mainwidget.cpp:3194-3199; dialogs/dialogs.style:218 | 120 мс, easeOutCirc; ui/frame.rs:40-42; kit/anim.rs:383-401 | есть | – | – |
| Смена папки | клик по папке | 200, при свайпе 140 | слайд по порядку папок | старый список уезжает, новый въезжает | dialogs/dialogs.style:219-220; dialogs/dialogs_widget.cpp:2586-2634 | 220 мс, проявление и сдвиг с −18px; ui/chat_list.rs:583-593 | частично | уход старого списка и направление | S |
| Главное меню | кнопка меню | 200 (`boxDuration`, lib_ui/ui/layers/layers.style:37) | easeOutCirc на показ и на уход | меню выезжает слева на свою ширину, фон темнеет до layerBg | lib_ui/ui/layers/layer_widget.cpp:171-186, 214-224, 248-249; использование: window/window_history_hider.cpp:30 | 220 мс, сдвиг с −274 и затемнение, уход 150; ui/frame.rs:183-196 | есть | – | – |
| Окно-диалог | любое окно | 200 (`boxDuration`, lib_ui/ui/layers/layers.style:37) | окно линейно; затемнение easeOutCirc на показ, линейно на уход | фон темнеет до layerBg, окно проявляется на месте: без сдвига и без масштаба | lib_ui/ui/layers/layer_widget.cpp:201-224, 335-343; использование: boxes/share_box.cpp:2061 | 150 мс, проявление и сдвиг сверху на 30px; ui/frame.rs:212-216 | частично | убрать сдвиг, 200 мс, линейно | S |
| Окно настроек: показ | открытие настроек | 200 (`boxDuration`, lib_ui/ui/layers/layers.style:37) | линейно | слой проявляется на месте | lib_ui/ui/layers/layer_widget.cpp:188-199, 314-324; info/info_layer_widget.cpp:130-132 | 150 мс, прозрачность; ui/frame.rs:200-204 | есть | – | – |
| Настройки: переход между страницами | клик по разделу | slideDuration, высота слоя тоже slideDuration | easeOutCirc | слайд страниц, плавная высота окна | info/info_layer_widget.cpp:130-132; window/window_slide_animation.cpp:200-210 | мгновенно; settings/window/main_page.rs:113-121 | нет | слайд страниц и высоты | M |
| Профиль: переход в раздел | «Медиа», «Файлы», «назад» | slideDuration, панель 150 | easeOutCirc | слайд секций | info/info.style:258; info/info_wrap_widget.cpp:912 | мгновенно; people/profile.rs:317-357 | нет | слайд разделов | S |
| Профиль: сворачивание обложки | прокрутка профиля | по прокрутке | линейно | фото уменьшается, имя уезжает в панель | info/info.style:385-387; info/profile/info_profile_top_bar.style:51-56 | отсутствует; people/profile.rs:358-453 | нет | сворачивание обложки | M |
| Ripple на строках и кнопках | нажатие | показ 650, скрытие 200 (`defaultRippleAnimation`, lib_ui/ui/widgets/widgets.style:704-708) | рост easeOutQuint, затухание линейно | непрозрачный круг цвета windowBgRipple растёт от точки нажатия до дальнего угла, после отпускания гаснет; обрезается по форме элемента (прямоугольник, скруглённая кнопка, круг) | lib_ui/ui/effects/ripple_animation.cpp:73-86, 102-156; lib_ui/ui/widgets/buttons.cpp:214, 607-609, 722; dialogs/dialogs.style:82-84 | рост 650 мс по easeOutQuint от нуля до дальнего угла, уход 200 мс линейно, непрозрачный круг цвета своего места (windowBgRipple, dialogsRippleBg и dialogsRippleBgActive, sideBarBgRipple, windowBgOver у кнопок-значков, lightButtonBgRipple, botKbDownBg, msgBotKbRippleBg); у круглых кнопок и кнопок со скруглением остаётся внутри формы; kit/anim.rs:555-712 | есть | – | – |
| Точка «в сети» | человек вошёл или вышел | 150 | линейно | точка растёт и исчезает | dialogs/dialogs.style:188 | мгновенно; ui/chat_list.rs:670-682 | нет | рост и исчезновение | S |
| «Печатает» в списке и шапке | чужой набор | цикл 800 (`historySendActionTypingDuration`, lib_ui/ui/widgets/widgets.style:1338), полупериод точки 320, сдвиг между точками 150 (:1339-1340) | своя | три точки меняют размер | ui/effects/send_action_animations.cpp:21, 92 | цикл 1100 мс, меняется прозрачность, 20 кадров в секунду; kit/anim.rs:185-194; ui/chat_list.rs:808; ui/conversation.rs:264 | частично | изменение размера точек, период | S |
| «Записывает голос», «отправляет файл», «выбирает стикер» | действия собеседника | свои периоды, kRoundPeriod 800 | свои | дуги, стрелки, «говорит» | ui/effects/send_action_animations.cpp:22-26, 167, 300, 434 | всегда те же три точки; kit/anim.rs:185-194 | нет | отдельный рисунок на каждое действие | S |
| Перетаскивание закреплённых чатов | перетаскивание | stickersRowDuration 200 | sineInOut | строки плавно раздвигаются | dialogs/dialogs_inner_widget.cpp:3143, 3344-3356; chat_helpers/chat_helpers.style:517 | плавает копия строки с тенью, остальные не сдвигаются; chats/order.rs:29-34 | частично | сдвиг соседних строк | S |
| Исчезновение строки чата | удаление, архив | по коду слайда строки | своя | строка схлопывается | dialogs/dialogs_inner_widget.cpp:458, 868 | мгновенно; ui/chat_list.rs:353-380 | нет | схлопывание строки | S |
| Кнопка «вверх» в списке чатов | прокрутка списка | historyToDownDuration 150 | линейно | кнопка выезжает | dialogs/dialogs_widget.cpp:1513-1538 | выезжает снизу на свою высоту за 150 мс линейно, без затухания; chats/list.rs:202-210; kit/anim.rs:404-441 | есть | – | – |
| Лента историй | прокрутка списка | 200 | своя | лента раскрывается из строки | dialogs/dialogs_widget.cpp:121, 1799-1801 | отсутствует; ui/chat_list.rs:479-481 | нет | раскрытие и сворачивание | M |
| Прокрутка списка к чату | переход клавишами | slideDuration | своя | плавная прокрутка | dialogs/dialogs_widget.cpp:2800-2804 | без плавной прокрутки; app/keys.rs:1 | нет | плавная прокрутка списка | S |
| Крестик поиска | ввод в поиск | 150 | линейно | крестик рисуется с масштабом от 0.3 | dialogs/dialogs.style:348-365 | появляется сразу; ui/chat_list.rs:434-454 | нет | рост крестика | S |
| «Подключение…» | потеря сети | 150 и кольцо | линейно | плашка выезжает, кольцо крутится | window/window.style:165-175 | плашка выезжает снизу за 150 мс линейно (ui/chat_list.rs:742-745), кольцо крутится (chats/list.rs:356-382) | частично | уходит сразу, без обратного выезда; дуга кольца постоянной длины (в эталоне `InfiniteRadialAnimation` растёт и сжимается) | S |
| Новое сообщение | приход или отправка | itemRevealDuration 150 | easeOutCirc | сообщение раздвигает историю | ui/chat/chat.style:58; history/history_widget.cpp:9452-9457 | 220 мс, ease-out cubic, высота и прозрачность; kit/anim.rs:269-292; ui/conversation.rs:390-392; ui/mod.rs:780-801 | частично | 150 мс и easeOutCirc | S |
| Отправка текста | Enter | 280 (слайд 160, проявление 110) | своя | текст перелетает из поля в пузырь | ui/effects/message_sending_text_flight.cpp:39-41 | отсутствует, только рост строки; ui/composer.rs:139-157 | нет | полёт текста | M |
| Отправка стикера или эмодзи | клик в панели | itemRevealDuration 150 | easeOutQuint | стикер летит из панели в чат | ui/effects/message_sending_animation_controller.cpp:152, 202-203 | отсутствует; ui/composer.rs:26-35 | нет | полёт стикера | M |
| Удаление сообщения | удаление | 400…600 | своя | сообщение рассыпается частицами | ui/effects/thanos_effect_controller.cpp:23-25, 362-364 | 220 мс, строка схлопывается и гаснет; kit/anim.rs:294-304; ui/mod.rs:804-833 | частично | частицы | L |
| Прыжок к сообщению | клик по цитате, поиск | slideDuration | sineInOut, при дальнем прыжке easeOutCubic | прокрутка не дальше высоты экрана | history/history_widget.cpp:1993-2023 | прокрутки нет: список переставляется и проявляется со сдвигом 40px за 220 мс; messages/history.rs:488-499 | частично | настоящая прокрутка | M |
| Подсветка сообщения | после прыжка | появление 500, затухание 3000 (`activeFadeInDuration`, `activeFadeOutDuration`, lib_ui/ui/basic.style:116-117) | линейно | подложка сообщения, отдельно часть текста | history/history_view_highlight_manager.cpp:242-312 | сразу полная, держится около 0.56 с, гаснет к 1.4 с; kit/anim.rs:26, 68-70; ui/bubble.rs:237-241 | частично | длительности, плавное появление, подсветка цитаты | S |
| Кнопка «вниз» | прокрутка выше 480px | 150 | линейно | кнопка выезжает снизу | chat_helpers/chat_helpers.style:1277-1278; history/view/history_view_corner_buttons.cpp:458-462 | пружина около 200 мс, прозрачность и сдвиг 30px, сразу как ушли от конца; messages/history.rs:551-558 | частично | порог 480px, без пружины | S |
| Кнопки упоминаний и реакций | появились непрочитанные | 150 | линейно | кнопки выезжают над «вниз» | history/view/history_view_corner_buttons.cpp:458-462 | появляются сразу; messages/unread.rs:196-230 | нет | выезд кнопок | S |
| Плавающая дата | прокрутка истории | проявление 200, скрытие через 1000 | линейно | дата висит сверху и гаснет | ui/chat/chat.style:312-313 | плавающей даты нет, даты только строками; ui/conversation.rs:354-377 | нет | плавающая плашка даты | M |
| Полоса закреплённого | появилось или снято | 150 (`slideWrapDuration`, lib_ui/ui/basic.style:100) | линейно (lib_ui/ui/wrap/slide_wrap.cpp:42, 63-68) | полоса выезжает | ui/chat/pinned_bar.cpp:95-101 | пружина около 200 мс, высота 0…49; ui/conversation.rs:312-317; kit/anim.rs:167-182 | есть | – | – |
| Смена закреплённого в полосе | прокрутка, клик | 160 | своя | текст сдвигается вверх или вниз, миниатюра | chat_helpers/chat_helpers.style:1074-1080; ui/chat/message_bar.cpp:177-205 | текст меняется сразу; messages/pinned.rs:154-180 | нет | сдвиг текста | S |
| Полосы звонка, заявок, «незнакомец» | появление | 150 (`slideWrapDuration`, lib_ui/ui/basic.style:100) | линейно (lib_ui/ui/wrap/slide_wrap.cpp:63-68) | полоса выезжает | ui/chat/group_call_bar.cpp:152-156; ui/chat/requests_bar.cpp:90-94 | пружина, высота; ui/conversation.rs:318-335 | есть | – | – |
| Шапка в режиме выбора | выбор сообщений | slideWrapDuration | easeOutCirc | кнопки выезжают сверху | history/view/history_view_top_bar_widget.cpp:1621-1622 | 150 мс, прозрачность; ui/conversation.rs:167-174 | частично | выезд сверху | S |
| Галочка выбора сообщения | клик при выборе | своя, шаг 7 мс | своя | круглая галочка «надувается» | ui/effects/round_checkbox.cpp:25-26 | подложка строки меняется сразу, галочки нет; messages/batch.rs:260-261 | нет | круглая галочка с анимацией | S |
| Отправить ↔ микрофон ↔ сохранить | появление текста в поле | universalDuration (120) | линейно | значки масштабируются навстречу | ui/controls/send_button.cpp:149-153, 218-240 | 150 мс, новая кнопка проявляется и поднимается на 8px, старая исчезает сразу; ui/conversation.rs:582-614 | частично | масштаб обеих кнопок | S |
| Панель эмодзи: показ | клик или наведение | 200 | PanelAnimation | раскрытие из угла с проявлением | chat_helpers/chat_helpers.style:539-546; chat_helpers/tabbed_panel.cpp:399 | 150 мс, прозрачность и подъём 14px; ui/conversation.rs:410-415 | частично | раскрытие из угла, показ по наведению | S |
| Панель эмодзи: скрытие | уход курсора, клик мимо | 200, задержка 300 | линейно | панель гаснет | chat_helpers/tabbed_panel.cpp:26, 283, 367-371 | 150 мс, линейно; ui/frame.rs:67-71; kit/anim.rs:105-133 | есть | – | – |
| Панель эмодзи: вкладки | эмодзи, стикеры, GIF | 200 | своя | слайд содержимого | chat_helpers/chat_helpers.style:549; chat_helpers/tabbed_selector.cpp:925-951 | мгновенно; stickers/panel.rs:284-300 | нет | слайд вкладок | S |
| Подсказки @, # и команд | ввод символа | emojiPanDuration 200 | линейно | список проявляется | chat_helpers/field_autocomplete.cpp:966-970, 993-997 | появляется сразу; messages/hints.rs:310-333 | нет | проявление | S |
| Плейсхолдер поля ввода | фокус, ввод | 100 | линейно | текст уезжает на 50px и гаснет | chat_helpers/chat_helpers.style:1367-1376 | уезжает на 50px и гаснет за 100 мс линейно, одинаково во всех полях; kit/input.rs:1091-1117 | есть | – | – |
| Курсор ввода | фокус в поле | мигание Qt | – | курсор мигает | поле `InputField` построено на `QTextEdit` (lib_ui/ui/widgets/fields/input_field.cpp:1651-1654), мигание курсора lib_ui не переопределяет: оно стандартное для Qt, с системным периодом; chat_helpers/chat_helpers.style:1358 | мигает с периодом Windows (`GetCaretBlinkTime`), только в активном окне; kit/input.rs:101-109, 851-868, 1124-1129 | есть | – | – |
| Запись голосового: панель | зажатие микрофона | universalDuration (120) | линейно | панель проявляется | history/view/controls/history_view_voice_record_bar.cpp:656 | заменяет поле сразу; ui/conversation.rs:444-445 | нет | проявление панели | S |
| Запись: блобы вокруг кнопки | громкость голоса | непрерывно | своя | три слоя мягких пятен 23…50 | chat_helpers/chat_helpers.style:1517-1522 | один круг 23…37, шаг 33 мс; media/record_bar.rs:99, 279-280, 325-332 | частично | три слоя с плавной формой | M |
| Запись: красная точка | идёт запись | непрерывно | плавно | точка мигает | history/view/controls/history_view_voice_record_bar.style:14 | скачок 1 ↔ 0.4 каждые 0.5 с; media/record_bar.rs:281, 313-321 | частично | плавное мигание | S |
| Запись: замок | движение вверх | 150 | линейно | замок выезжает и защёлкивается | history/view/controls/history_view_voice_record_bar.style:23-31 | замка нет, только подпись; media/record_bar.rs:300-302 | нет | замок с анимацией | M |
| Запись: отмена сдвигом | движение влево | 150 | линейно | подпись и точка уезжают | history/view/controls/history_view_voice_record_bar.cpp:91 | отмена без движения; media/record_bar.rs:22-24 | нет | сдвиг при отмене | S |
| Перетаскивание файлов в чат | файл над окном | boxDuration (200) | линейно | области «как фото» и «как файл» проявляются и подсвечиваются | history/history_drag_area.cpp:607-611, 729-757 | областей нет, файл сразу в окне отправки; ui/frame.rs:328-331 | нет | области сброса | M |
| Реакции: полоса выбора | правая кнопка по сообщению | 300 + 120, задержка 40 | своя | полоса раскрывается, значки проявляются | history/view/reactions/history_view_reactions_selector.cpp:48-51 | полоса без анимации; messages/interact.rs:839-882 | нет | раскрытие полосы | M |
| Реакции: значок под курсором | наведение | 200 | линейно | значок растёт в 1.24 раза | history/view/reactions/history_view_reactions_strip.cpp:26-27, 291 | только фон при наведении; messages/interact.rs:854-861 | нет | увеличение значка | S |
| Реакции: кнопка у сообщения | наведение на сообщение | 120, раскрытие 300, сворачивание 250, задержка 300 | своя | кнопка-сердечко появляется и раскрывается | history/view/reactions/history_view_reactions_button.cpp:35-42 | кнопки нет | нет | кнопка быстрой реакции | M |
| Реакция поставлена | выбор реакции | полёт 300, мини-копии 700…1400 | своя | значок летит в плашку, эффект вокруг | ui/effects/reaction_fly_animation.cpp:24-31, 143 | 7 копий 900 мс или эффект вокруг 100px, без полёта; messages/interact.rs:389-449 | частично | полёт значка из меню | M |
| Эффект сообщения | сообщение с эффектом | длина Lottie | – | большая анимация у пузыря | lang.strings:1012; history/view/history_view_message.cpp:615-617, 1341-1343 | есть; messages/effects.rs:94-112, 216-218 | есть | – | – |
| Нажатие на крупный эмодзи | клик по эмодзи | задержки 200…2000 | – | эффект поверх чата | chat_helpers/emoji_interactions.cpp:32-36 | есть; messages/taps.rs:157, 251-259 | есть | – | – |
| Раскрытие спойлера | клик по спойлеру | 200 (`fadeWrapDuration`, lib_ui/ui/basic.style:101; для текста: lib_ui/ui/text/text.cpp:594-598) | линейно | частицы гаснут, текст проявляется | history/view/media/history_view_media.cpp:560-562; history/view/media/history_view_media_spoiler.h:19-27 | открывается сразу; messages/rich.rs:769-772; ui/pictures.rs:176-181 | нет | плавное раскрытие | S |
| Загрузка и отправка файла | ход передачи | дуга догоняет прогресс за 350 (`radialDuration`), оборот за 3000 (`radialPeriod`; lib_ui/ui/basic.style:124-125; lib_ui/ui/effects/radial_animation.cpp:52-69), наведение 200 | своя | дуга по кругу, линия 3 | ui/chat/chat.style:427-428, 513-514; ui/effects/upload_progress_overlay.cpp:49-128 | значок отмены и текст «сколько из скольких», дуги нет; media/playback.rs:439-468 | нет | круговой индикатор | M |
| Голосовое: воспроизведение | игра | непрерывно | – | волна заполняется, блобы вокруг кнопки | ui/chat/chat.style:435-438 | волна по прогрессу, блобов нет; media/playback.rs:678-708 | частично | блобы | S |
| Кружок: кольцо прогресса | игра | непрерывно | – | дуга по краю, прозрачность 0.72 | ui/chat/chat.style:458 | есть; media/playback.rs:530-549 | есть | – | – |
| Опрос: результаты | голос | 400 и historyPollDuration | своя | проценты «докручиваются», полосы растут | history/view/media/history_view_poll.cpp:94, 3017, 4318 | сразу; messages/interact.rs:776-781 | нет | рост полос и счёт процентов | S |
| Кнопка бота: ожидание | нажатие | пока бот не ответил | линейно | блик бежит по кнопке, без анимаций значок часов в углу | history/view/history_view_element.cpp:334-372; ui/effects/glare.cpp:15 | дуга у правого края, оборот 900 мс; messages/interact.rs:483-495 | частично | блик по всей кнопке вместо дуги | S |
| Скелет-мерцание загрузки | перевод, загрузка списков | пауза 1000, проход 1000 | линейно | блик бежит по заглушкам | ui/effects/skeleton_glare.cpp:15-16 | блик цвета фона (до 0.5) идёт по заглушке списка чатов: пауза 1000, проход 1000, линейно; kit/anim.rs:779-797; chats/list.rs:269; в примере виден сценой `--demo --loading` (ui/demo.rs:123-129) | частично | других заглушек (перевод сообщения, списки профиля) в Rustgram нет | S |
| Анимированные стикеры и эмодзи | показ | 30 или 60 кадров в секунду | – | Lottie и WEBM | lang.strings:1001-1008 | шаг 33 мс, то есть 30 кадров; media/motion.rs:25-26 | частично | 60 кадров для таких стикеров | S |
| Фон чата: поворот градиента | отправка сообщения | проявление 200 | линейно | градиент поворачивается на 45° | ui/chat/chat_theme.cpp:31, 747, 854-858 | отсутствует; kit/backdrop.rs:55-59 | нет | поворот, нужен градиент из 3–4 цветов | M |
| Всплывающее меню: показ | правая кнопка, кнопка меню | 200 (`showDuration`, lib_ui/ui/widgets/widgets.style:998) | PanelAnimation: части по easeOutCirc | раскрытие из угла у курсора: ширина с 0.5 до полной за 0.6 времени, высота с 0.3 за 0.9, прозрачность с 0.2 за 0.3 | lib_ui/ui/widgets/widgets.style:932-944; lib_ui/ui/effects/panel_animation.cpp:327-348; lib_ui/ui/widgets/popup_menu.cpp:980-993; использование: history/view/history_view_top_bar_widget.cpp:457 | 200 мс: раскрытие из угла у курсора (ширина с 0.5 за 0.6 времени, высота с 0.3 за 0.9, прозрачность с нуля за 0.3, части по easeOutCirc), содержимое открывается из-под цвета меню с мягким краем; меню без места встаёт по другую сторону курсора; тень `defaultBoxShadow`; ui/widgets.rs:163-225; kit/anim.rs:198-333; меню текстового поля и его список форматирования так же: kit/input_menu.rs:280-293, 347, 356. `startOpacity 0.2` стиля в эталоне не используется: `_startAlpha` только записывается (lib_ui/ui/effects/panel_animation.cpp:245-247), прозрачность идёт с нуля (:329-331) | есть | – | – |
| Всплывающее меню: скрытие | выбор, клик мимо | 150 (`duration`, lib_ui/ui/widgets/widgets.style:997) | линейно | меню гаснет | lib_ui/ui/widgets/popup_menu.cpp:850-859, 917-921; использование: boxes/connection_box.cpp:2382 | 150 мс, линейно; ui/frame.rs:141-161; kit/anim.rs:105-133 | есть | – | – |
| Тост | сообщение программы | проявление 200, затухание 1000 (`durationFadeIn`, `durationFadeOut`, lib_ui/ui/widgets/widgets.style:1558-1559), от появления до начала ухода 1500 (`kDefaultDuration`, lib_ui/ui/toast/toast.h:46); прижатый к краю выезжает за 160 (`durationSlide`, :1560) | линейно | в центре окна меняется только прозрачность, сдвига нет; прижатый к краю выезжает из-за края без затухания | lib_ui/ui/toast/toast.cpp:32-45, 107-114; lib_ui/ui/toast/toast_widget.cpp:574-576; производные: ui/chat/chat.style:314-318 | проявление 200 мс, уход начинается через 1500 мс от появления и длится 1000 мс, линейно, без сдвига; у каждого тоста свой номер, он отсчитывает время сам; ui/frame.rs:240-252; ui/mod.rs:852-858 | есть | – | – |
| Переключатель | клик | universalDuration (120) | линейно | бегунок едет, цвет меняется | boxes/peers/edit_peer_members.style:18-26 | 120 мс линейно: бегунок едет, цвет дорожки и обводки смешивается; kit/toggles.rs:45-55 | есть | – | – |
| Флажок | клик | universalDuration (120) | линейно | галочка рисуется, фон заливается | boxes/add_contact_box.cpp:1010; boxes/polls.style:49 | 120 мс линейно: рамка и заливка меняют цвет, галочка стоит сразу; kit/toggles.rs:13-22; kit/boxes.rs:215 | есть | – | – |
| Радио-кнопка | клик | universalDuration (120) | линейно | точка растёт | boxes/polls.style:42-50 | 120 мс линейно: точка растёт до 10, кольцо меняет цвет; kit/toggles.rs:25-36 | есть | – | – |
| Подчёркивание вкладок | смена вкладки | 150 (`defaultSettingsSlider`, lib_ui/ui/widgets/widgets.style:1190) | линейно | полоса едет к новой вкладке и меняет ширину | ui/widgets/discrete_sliders.cpp:239-242, 314-316; dialogs/dialogs.style:878-895 | полоса едет к новой вкладке и меняет ширину за 150 мс линейно; ведётся от своей вкладки, поэтому едет и тогда, когда вся лента сдвигается при смене папки; kit/anim.rs:714-777; вкладки папок в узком окне ui/chat_list.rs:321-327; вкладки панели эмодзи stickers/panel.rs:299-305 | есть | – | – |
| Просмотр медиа: открытие и закрытие | клик по фото | показ 200, затухание 150 | линейно | слой проявляется | media/view/media_view.style:282-283; media/view/media_view_overlay_widget.cpp:2725-2749 | 150 мс; kit/anim.rs:94-97; ui/frame.rs:206-208 | есть | – | – |
| Просмотр: скрытие управления | бездействие мыши | ждать 1100, гасить 600 | линейно | кнопки и подпись гаснут | media/view/media_view.style:280-281 | ждать 1100, гасить 600, показывать 200; media/viewer.rs:41-45, :741, :756 | есть | – | – |
| Просмотр: наведение на кнопки | движение мыши | 150 | линейно | яркость значков | media/view/media_view.style:19 | 150 мс, линейно; media/viewer.rs:773, :1329 | есть | – | – |
| Просмотр: листание | стрелки, клик по краю | по жесту, порог 80px | – | у края появляется кружок со стрелкой; сама картинка не сдвигается | media/view/media_view.style:286; media/view/media_view_overlay_widget.cpp:8006 | жест листает после 80px, кружка нет; media/viewer.rs:1279 | частично | кружок-индикатор жеста (Ui::Controls::SetupSwipeBack) | S |
| Просмотр: масштаб | колесо, двойной клик | 200 (`widgetFadeDuration`) | линейно | плавное увеличение | media/view/media_view_overlay_widget.cpp:8138 | 200 мс, линейно; media/viewer.rs:796, :811 | есть | – | – |
| Просмотр: «Сохранено» | сохранение | показ 200, висит 2000, гаснет 2500 | линейно | плашка | media/view/media_view.style:223-225 | показ 200, висит 2000, гаснет 2500; media/viewer.rs:68-69, :1191, :1542 | есть | – | – |
| Истории: полоски прогресса | показ истории | фото 5 с, шаг 100 мс | линейно | полоска заполняется | media/stories/media_stories_controller.cpp:71-72 | есть; stories/story.rs:571-585 | есть | – | – |
| Истории: переход между авторами | стрелки, конец историй | проявление 200 | линейно | карточки сдвигаются и меняют размер | media/stories/media_stories_controller.cpp:74-77; media/stories/media_stories_sibling.cpp:33, 448 | история меняется сразу; stories/story.rs:527-563 | нет | сдвиг карточек | M |
| Истории: затемнение | пауза, длинная подпись | fadeWrapDuration (200) | линейно | содержимое темнеет на 0.6 | media/stories/media_stories_controller.cpp:73, 374-378 | отсутствует | нет | затемнение | S |
| Плеер над чатом | начало музыки или голосового | 150 (`slideWrapDuration`, lib_ui/ui/basic.style:100) | линейно (lib_ui/ui/wrap/slide_wrap.cpp:63-68) | полоса выезжает | media/player/media_player.style:84 | пружина, высота 0…35; ui/frame.rs:88-93 | есть | – | – |
| Панель звонка | начало звонка | 150 | линейно | панель проявляется | calls/calls.style:502; calls/calls_panel.cpp:145-153 | 150 мс, прозрачность; calls/call_view.rs:527-531; calls/group_view.rs:585-589 | есть | – | – |
| Звонок: блобы громкости | голос собеседника | 250 на уровень, скрытие 500 | своя | пятна вокруг фото и микрофона | calls/calls.style:336-340; calls/calls_top_bar.cpp:55-56 | рамка говорящего без движения; calls/group_view.rs:252 | нет | блобы | M |
| Групповой звонок: колонка участников | смена раскладки | 200 | линейно | колонка выезжает | calls/group/calls_group_panel.cpp:86 | сразу; calls/group_view.rs:553 | нет | выезд колонки | S |
| Уведомление: показ | новое сообщение | 150 | линейно | окно проявляется | window/window.style:74; window/notifications_manager_default.cpp:539 | появляется сразу; app/notify.rs:293 | нет | проявление | S |
| Уведомление: скрытие | время вышло | ждать 3000, гасить 4000 | easeInCirc | окно гаснет | window/window.style:52, 73; window/notifications_manager_default.cpp:575-583, 798 | 3 с и 4 с линейно; app/notify.rs:58-60, 146 | частично | кривая easeInCirc | S |
| Уведомление: сдвиг стопки | закрытие одного из окон | своя | своя | остальные плавно сдвигаются, кнопки проявляются за 200 | window/window.style:79; window/notifications_manager_default.cpp:613-614, 1133 | окна переставляются сразу; app/notify.rs:296-300 | нет | плавный сдвиг | S |
| Вход: смена шага | «далее», «назад» | 200, обложка 200 | линейно или easeOutCirc | шаги сдвигаются, обложка сворачивается | intro/intro.style:76-77; intro/intro_step.cpp:592-594; intro/intro_widget.cpp:399-404 | сразу; app/login.rs:106-219 | нет | слайд шагов | S |
| Вход: QR | получен код | fadeWrapDuration (200) | линейно | QR проявляется | intro/intro_qr.cpp:113-117 | сразу; app/login.rs:59-94 | нет | проявление | S |
| Неверный код или пароль | ошибка ввода | 300, размах 4 (`shakeDuration`, `shakeShift`, lib_ui/ui/basic.style:132-133) | своя | поле трясётся | intro/intro_code_input.cpp:57; ui/effects/shake_animation.cpp:15-16 | отсутствует; app/lock.rs:256-301 | нет | тряска поля | S |
| Смена темы | переключение темы | 200 | линейно | старый фон чата переходит в новый | ui/chat/chat_theme.cpp:31, 854-858 | сразу; app/layout.rs:118-123 | нет | плавная смена фона | S |
| Настройки анимаций | «Battery and Animations» | – | – | отдельные выключатели для стикеров, эмодзи, чата, звонков, интерфейса | lang.strings:998-1017 | один выключатель; settings/window/main_page.rs:314-316; kit/anim.rs:41-48 | частично | раздельные выключатели, режим батареи | S |

## Эффекты и отрисовка (частицы спойлеров, узор и градиент фона чата, размытие, тени, хвосты пузырей, скругления аватаров, сглаживание, HiDPI-значки)

| Эффект | Эталон | Rustgram | Статус | Чего не хватает | Объём |
|---|---|---|---|---|---|
| Спойлер в тексте: частицы | `Ui::SpoilerAnimation` (lib_ui/ui/effects/spoiler_mess.h:87): для текста 9000 частиц размером 1.5…2 на плитке 128, каждая проявляется, держится и гаснет по 200 мс, скорость 4…8, цикл из 60 кадров по 33 мс (lib_ui/ui/effects/spoiler_mess.cpp:32-53); использование dialogs/ui/dialogs_message_view.h:104; выключатель lang.strings:1011 | серый прямоугольник 45% со скруглением 3; messages/rich.rs:648-655 | нет | мерцающие частицы поверх текста, в том числе в списке чатов | M |
| Спойлер на фото и видео | размытая картинка и частицы; history/view/media/history_view_media_spoiler.h:19-27; history/view/media/history_view_photo.cpp:212 | тёмная заливка и плашка «Спойлер»; ui/pictures.rs:102, 152-183 | частично | размытие самой картинки и частицы | M |
| Узор фона чата | узор поверх градиента с прозрачностью; ui/chat/chat_theme.cpp:96-127 | узора нет, вместо него более тёмные цвета; chats/wall.rs:24-25; kit/backdrop.rs:55-70 | нет | растеризация SVG-узора (TGV), плитка, смешение | L |
| Градиент фона из 3–4 цветов | свободный градиент; ui/chat/chat_theme.cpp:1292-1298 | линейный из двух цветов под углом 150°; kit/backdrop.rs:55-59; chats/wall.rs:57 | частично | генерация свободного градиента | M |
| Обои-картинка | плитка, размытие, затемнение; ui/chat/chat_theme.cpp:32-34; lang.strings:821, 1166, 1174 | фото cover и затемнение 35%; kit/backdrop.rs:24-25, 66-68 | частично | плитка и размытие | S |
| Цвет сервисных плашек от фона | считается по среднему цвету обоев; ui/chat/chat_theme.cpp:396-410 | всегда msgServiceBg из палитры; ui/widgets.rs:63-72 | частично | пересчёт по фону | S |
| Размытые миниатюры до загрузки | инлайн-миниатюра с размытием; history/view/media/history_view_photo.cpp:619-658 | крошечная миниатюра растягивается без размытия; telegram/td/content.rs:86-89; ui/pictures.rs:156 | частично | размытие по Гауссу | S |
| Тени окон, меню, кнопок | у меню и раскрывающихся панелей рисуемая тень `defaultBoxShadow`: размытие 5, сдвиг (0, 1), плотность 0.25 (lib_ui/ui/widgets/widgets.style:914-918; lib_ui/ui/widgets/shadow.cpp:260-336); у окон-диалогов, слоёв и главного меню картинки `boxRoundShadow` цвета windowShadowFg (lib_ui/ui/layers/layers.style:71; widgets.style:919-930): выступ 10, плотность 35, 29 и 23 из 255 снизу, сбоку и сверху; у круглых кнопок history_down_shadow цвета historyToDownShadow: тот же круг на 1 ниже (chat_helpers/chat_helpers.style:1250-1253) | kit/shadow.rs:9-25: `menu`, `layer`, `button` с этими формой и плотностью. Меню (kit/anim.rs:287, с ним меню текстового поля), окна-диалоги (kit/boxes.rs:1133), слой настроек (settings/window/main_page.rs:88), статья (messages/article.rs:622), окно вложений (media/attach.rs:450), окна звонков (calls/call_view.rs:401, 507; calls/group_view.rs:569; calls/link_call.rs:491), справка по клавишам и переключатель чатов (app/legend.rs:328; app/switcher.rs:314), панель эмодзи (stickers/panel.rs:378), кнопки «вниз» и «вверх» (messages/history.rs:545, messages/unread.rs:219, chats/list.rs:194) | частично | остались тени GPUI там, где в эталоне своя картинка или тени нет: перетаскиваемая строка и чистка чатов (chats/order.rs:34; chats/tidy.rs:36), подсказка графика (groups/stats.rs:804), найденное в чате (search/finder.rs:433), меню просмотра медиа (media/viewer_menu.rs:139), плашка «Подключение…» с картинками connecting_*_shadow (ui/chat_list.rs:731) | S |
| Тень под пузырём | 2px; ui/chat/message_bubble.cpp:189-206 | отсутствует; ui/bubble.rs:445-455 | нет | полоса 2px цветом msgInShadow или msgOutShadow | S |
| Хвосты пузырей | значок bubble_tail; ui/chat/chat_style.style:216-219 | тот же значок, сдвиг −6; ui/bubble.rs:630-634 | есть | – | – |
| Скругления аватаров | круг; у групп с темами квадрат с радиусом 0.3; boxes/peer_list_box.cpp:1111 | круг и 0.3; ui/widgets.rs:18-27; ui/chat_list.rs:663 | есть | – | – |
| Аватар без фото | градиент двух цветов и инициалы; ui/empty_userpic.cpp:278-307 | градиент и инициалы; ui/widgets.rs:29-38; kit/theme.rs:117-123 | есть | – | – |
| Особые аватары | «Избранное», «Ответы», скрытый автор, недоступный; ui/empty_userpic.cpp:40, 143, 382; dialogs/dialogs.style:399-403 | только архив; ui/chat_list.rs:283-293 | частично | значки для «Избранного», «Ответов», скрытых авторов | S |
| Кольцо историй вокруг аватара | градиент, сегменты по числу историй, вращение; dialogs/ui/dialogs_stories_list.cpp:14, 80, 338 | кольцо одной линией; stories/story.rs:432-447 | частично | сегменты и градиент | S |
| Подложка выбранных сообщений | msgSelectOverlay и пузырь цветом msgInBgSelected; ui/chat/chat_style.cpp:739, 1116; ui/chat/chat_style.style:112-115 | строка подкрашивается на 22%; messages/batch.rs:260-261 | частично | перекраска самого пузыря и хвоста | S |
| Тень у края прокрутки | ui/effects/scroll_content_shadow.cpp:1 | линия 1 цвета shadowFg над и под прокручиваемым содержимым, пока дальше есть ещё, проявляется за 200 мс; kit/scroll.rs:143-147, 351-359; подключена к выбору чатов и людей (messages/forward.rs:152), контактам (people/contacts.rs:183), длинным текстам окошек (kit/boxes.rs:854, 1021) и спискам окошек chats/tidy.rs:151, groups/journal.rs:789, groups/manage/joining.rs:209, groups/manage/pages.rs:538, messages/seen.rs:143, people/looks.rs:127, search/filters.rs:444, settings/tunes.rs:120 | частично | остальные окошки со списками, записанными не в одну строку: подключается вместе с полосой, `kit::scroll::scrolled(id, div, \|bar\| bar.solid().edges())` | S |
| HiDPI-значки | наборы 1x, 2x, 3x: при масштабе 100, 200 и 300 % берётся свой набор, иначе 2x (до 200 %) или 3x сглаженно пересчитывается под размер (lib_ui/ui/style/style_core_icon.cpp:94-112; файлы в Telegram/Resources/icons и lib_ui/icons) | берётся 2x или 3x и пересчитывается под масштаб; kit/icons.rs:27-61 | есть | – | – |
| Эмодзи | спрайты Apple из Telegram/Resources/emoji | те же спрайты 72px; kit/emoji.rs:22-39 | есть | – | – |
| Круглое видео | маска круга 240; ui/chat/chat.style:173 | круг; ui/bubble.rs:198-201 | есть | – | – |
| Сглаживание текста | Qt, свой растеризатор шрифта | DirectWrite через GPUI; ui/frame.rs:237-239 | не применимо | отрисовку текста задаёт GPUI, совпасть попиксельно нельзя | – |
| Дробные масштабы 125% и 150% | все размеры округляются до целых точек экрана (`style::ConvertScale`: значение × масштаб / 100 с округлением, ненулевое не меньше 1; lib_ui/ui/style/style_core_scale.h:36-44; использование boxes/background_preview_box.cpp:732) | размеры дробные, округляет GPUI; ui/frame.rs:23 | частично | проверить линии в 1px и значки на 125% и 150% | S |

## Сомнения

1. **Значения из `lib_ui` сверены с подмодулем (коммит 606f5420), сомнение снято.** Все длительности и размеры, записанные по памяти, стоят в таблицах с точными ссылками. Неверными оказались четыре значения: `radialPeriod` 3000, а не 1500 (lib_ui/ui/basic.style:125); шрифт заголовка окна-диалога 16, а не 17 (lib_ui/ui/layers/layers.style:73), строка стала «есть»; высота кнопок окна-диалога 34, а не 36 (layers.style:46); переключатель 34×20 с дорожкой 28×14 и бегунком 16, а не 30×16 (lib_ui/ui/widgets/widgets.style:863-878). Флажок и радио подтвердились (место 22, линия 2), у Rustgram они меньше (18). У тоста поля и предел 480 подтвердились, но обычный текстовый тост идёт со стилем `defaultMultilineToast` шириной 160…360 (widgets.style:1563-1566).
2. **Длительности и кривые `kit/anim.rs` против эталона (ответ).** Комментарий kit/anim.rs:2 «следуют basic.style» неточен. `QUICK = 150` совпадает только с тем, что в эталоне длится 150: уход всплывающего меню (`defaultPopupMenu.duration`, lib_ui/ui/widgets/widgets.style:997), выезд полос над чатом (`slideWrapDuration`, lib_ui/ui/basic.style:100), проявление полосы прокрутки, подчёркивание вкладок. `USUAL = 220` в эталоне нет вовсе: рядом стоят `boxDuration 200` (lib_ui/ui/layers/layers.style:37) и `slideDuration 240` (basic.style:96). Кривая `1 - (1 - t)^3` это `anim::easeOutCubic` (lib_ui/ui/effects/animation_value.cpp:94-104): в эталоне она есть, но меню, окна-диалоги, слои и слайд секций идут не по ней. Чему должно соответствовать:
   - всплывающее меню: показ 200 (`showDuration`, widgets.style:998), раскрытие из угла, части по `easeOutCirc` (lib_ui/ui/effects/panel_animation.cpp:327-348); уход 150 линейно;
   - окно-диалог и слой настроек: 200 (`boxDuration`), прозрачность линейно (кривая по умолчанию у `Animations::Simple`: lib_ui/ui/effects/animations.h:76); затемнение фона `easeOutCirc` на показ и линейно на уход (lib_ui/ui/layers/layer_widget.cpp:214-224);
   - главное меню: 200, `easeOutCirc` (layer_widget.cpp:175-180);
   - слайд секций (смена чата, «назад», страницы настроек и профиля): 240 (`slideDuration`), `easeOutCirc`, то есть `sqrt(1 - (t - 1)^2)` (animation_value.cpp:75-85; window/window_slide_animation.h:44-46), уходящая секция сдвигается на 100 (`slideShift`, basic.style:97);
   - мелкие переключения (флажок, переключатель, радио, смена кнопки отправки): 120 (`universalDuration`, basic.style:135), линейно; ширина списка чатов тоже 120, но по `easeOutCirc`;
   - полосы над чатом: 150 (`slideWrapDuration`), линейно (lib_ui/ui/wrap/slide_wrap.cpp:63-68); проявление через `FadeWrap`: 200 (`fadeWrapDuration`, basic.style:101).

   Итого в `kit/anim.rs` нужны не две длительности, а четыре (120, 150, 200, 240) плюс 1000 для ухода тоста, и минимум две кривые: линейная и `easeOutCirc`.
3. **Как показываются окно-диалог, слой настроек, меню и тост (ответ).**
   - Окно-диалог: меняется только прозрачность окна, 0 → 1 за 200 мс линейно, на месте, без сдвига и без масштаба (lib_ui/ui/layers/layer_widget.cpp:201-212, 335-343). Фон под ним темнеет до `layerBg` (`#0000007f`, lib_ui/ui/colors.palette:129) за те же 200 мс: `easeOutCirc` на показ, линейно на уход (layer_widget.cpp:214-224). Уход зеркальный и той же длительности (lib_ui/ui/layers/box_layer_widget.h:95-97; layer_widget.cpp:127).
   - Слой настроек: тоже только прозрачность, 200 мс линейно (layer_widget.cpp:188-199). Когда поверх слоя открывается окно-диалог, слой под ним дополнительно затемняется (layer_widget.cpp:297-309, 325-329).
   - Главное меню: выезжает слева на свою ширину за 200 мс по `easeOutCirc` и так же уезжает (layer_widget.cpp:171-186, 248-249); окно, которое открывается, пока меню уезжает, сдвинуто вправо на половину видимой ширины меню (layer_widget.cpp:250-258).
   - Всплывающее меню: раскрывается из угла (`PanelAnimation`). За 200 мс ширина растёт с 0.5 до полной (за первые 0.6 времени), высота с 0.3 (за 0.9), прозрачность с 0.2 до 1 (за 0.3), каждая часть по `easeOutCirc` (lib_ui/ui/widgets/widgets.style:932-944, 986-999; lib_ui/ui/effects/panel_animation.cpp:327-348). Содержимое не масштабируется: меню открывается как шторка от угла. Уход: прозрачность 1 → 0 за 150 мс линейно (lib_ui/ui/widgets/popup_menu.cpp:917-921).
   - Тост: по умолчанию стоит по центру окна по обеим осям и меняет только прозрачность: 0 → 1 за 200 мс, уход 1 → 0 за 1000 мс, линейно; от появления до начала ухода 1500 мс (lib_ui/ui/toast/toast.cpp:32-45, 107-114; lib_ui/ui/toast/toast.h:46; lib_ui/ui/toast/toast_widget.cpp:460-471, 574-576). Тост, прижатый к верху или низу окна (`attach`), прозрачность не меняет, а выезжает из-за края за 160 мс и встаёт в 13 от него (toast_widget.cpp:476-491; widgets.style:1555, 1560). В Rustgram тост стоит в 64 от низа и поднимается на 16px: такого вида в эталоне нет.
4. Какая тема стоит у нового пользователя эталона при тёмной Windows: по коду палитра строится из Classic или Night-схемы (window/themes/window_themes_embedded.cpp:453-461), но включён ли «Auto-night mode» по умолчанию, не проверял. От этого зависит, делать умолчанием светлую Classic или синюю ночную.
5. `font(12px bold)` у счётчиков эталона (подтверждено по подмодулю): в lib_ui/fonts лежат только Open Sans Regular, Italic, SemiBold и SemiBoldItalic, а флаг bold выставляет вес `QFont::DemiBold` (lib_ui/ui/style/style_core_font.cpp:355-357), то есть «bold» рисуется тем же полужирным. Счётчик с semibold остаётся «есть».
6. Панель ответа над полем ввода и клавиатура бота в Rustgram выезжают (ui/conversation.rs:426-443, 617-619), а в эталоне, по-моему, появляются сразу. Третья колонка профиля в Rustgram тоже выезжает за 220 мс (ui/frame.rs:47-51), в эталоне появляется сразу. В таблицу не внесено: это лишние анимации, а не недостающие; решить, оставлять ли их.
7. Кнопки «свернуть список чатов» (ui/chat_list.rs:457-473) и «Настройки» в колонке папок в эталоне нет. Узкий список там получается перетаскиванием границы.
8. Размер текста сообщений (12…20) в Rustgram заменяет масштаб интерфейса эталона. Это разные вещи: в эталоне масштаб меняет все размеры сразу.
9. Положение тоста в эталоне (ответ): по умолчанию по центру окна по обеим осям (lib_ui/ui/toast/toast_widget.cpp:460-462, 470-471), к верху или низу он прижимается только там, где вызывающий задал `attach`. Подробности в п. 3, строки «Тост» в обеих таблицах обновлены.
10. Раскладка шага входа и окна звонка сравнена грубо: в Rustgram они устроены иначе (колонка по центру, карточка в главном окне), попунктного сравнения всех отступов нет.
11. Строки со статусом «есть» для профиля, настроек и историй проверены по ключевым числам из комментариев кода и стилей, а не по каждому отступу.
12. Ничего не запускалось: совпадение на экране (особенно шрифт, высота строки 18, сглаживание, дробные масштабы) не проверено.
13. **Волна нажатия (ripple), сверено.** По умолчанию (`defaultRippleAnimation`, lib_ui/ui/widgets/widgets.style:704-708): показ 650 мс, скрытие 200 мс, цвет `windowBgRipple` (`#e5e5e5` в Classic, lib_ui/ui/colors.palette:12). Форма: закрашенный непрозрачный круг с центром в точке нажатия; радиус растёт от нуля до расстояния до самого дальнего угла элемента по `easeOutQuint`, то есть быстро в начале и долго доползает (lib_ui/ui/effects/ripple_animation.cpp:73-86, 112-135; lib_ui/ui/effects/ripple_animation.h:30). Круг обрезается маской элемента: прямоугольник у строк, скруглённый прямоугольник радиуса 4 у кнопок, круг размером `rippleAreaSize` у кнопок-значков (lib_ui/ui/widgets/buttons.cpp:214, 607-609, 722). Пока кнопка нажата, круг остаётся; после отпускания волна гаснет целиком: прозрачность 1 → 0 за 200 мс линейно (ripple_animation.cpp:153-156). Цвет задаётся стилем по месту: `activeButtonBgRipple`, `lightButtonBgRipple`, `dialogsRippleBg` и другие (widgets.style:739-741, 762-764). Rustgram (kit/anim.rs:201-266): рост 450 мс по ease-out cubic начиная с 0.15 радиуса, уход 350 мс, цвет один на всё: `windowFg` с прозрачностью 9 %. Править: 650 и 200 мс, `easeOutQuint`, старт с нуля, цвета палитры по месту.
14. **Полосы прокрутки и подсказки при наведении, сверено.**
   - Полоса `defaultScrollArea` (lib_ui/ui/widgets/widgets.style:808-828): место под полосу 10, бегунок 4 (по 3 с боков), скругление 2, отступ 3 сверху и снизу; мин. длина бегунка 20, в `ElasticScroll` (список чатов, история) 40 (`scrollBarMin`, :829). Цвета: бегунок `scrollBarBg #00000053`, под мышью `#0000007a`; подложка `scrollBg #0000001a`, под мышью `#0000002c` (lib_ui/ui/colors.palette:62-65). В истории своя полоса: 12, бегунок 6, скругление 3, цвета `historyScroll…` (ui/chat/chat.style:187-201). В окнах-диалогах `defaultSolidScroll`: 14, бегунок 4, не прячется (widgets.style:831-838).
   - Поведение полосы: скрыта, проявляется при прокрутке и при наведении за 150 мс, через 1000 мс без движения гаснет за те же 150 мс; под мышью и пока её тянут, не гаснет; цвета подложки и бегунка при наведении меняются плавно за 150 мс (lib_ui/ui/widgets/elastic_scroll.cpp:146-165, 270-282; lib_ui/ui/widgets/scroll_area.cpp:236-291, 324-333). Клик по подложке переносит бегунок, бегунок можно тянуть (scroll_area.cpp:364-390). С клавиатуры `ElasticScroll` крутится на 20 по ↑ и ↓, на высоту окна по PgUp и PgDn, в начало и конец по Home и End (elastic_scroll.cpp:1593-1625).
   - Подсказка `Ui::Tooltip`: задержку задаёт вызывающий, почти везде это 1000 мс (lib_ui/ui/widgets/tooltip.cpp:210-220, 592); появляется и исчезает мгновенно, анимации нет; пропадает, когда мышь сдвинулась дальше порога перетаскивания или ушла с элемента (tooltip.cpp:66-77). Вид `defaultTooltip` (widgets.style:1277-1289): фон `tooltipBg #eef2f5`, текст `tooltipFg #5d6c80`, рамка 1px `tooltipBorderFg #c9d1db` (colors.palette:94-96), скругление 3, поля (5, 2, 5, 2), шрифт 13, не шире 800 и не больше 12 строк; ставится со сдвигом (−20, 20) от курсора, у края экрана переносится на другую сторону (tooltip.cpp:118-170).
   - Тёмная подсказка со стрелкой `ImportantTooltip`: проявляется со сдвигом 12 за 200 мс по `easeOutCirc` (widgets.style:1291-1301; tooltip.cpp:312).
   - В Rustgram нет ни полос, ни подсказок: строки «Полосы прокрутки» и «Подсказка при наведении» остаются «нет».
