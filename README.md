# Rustgram

Неофициальный клиент Telegram на Rust: интерфейс на GPUI, протокол через TDLib. Веб-страницы открываются только
в отдельном окне для мини-приложений и подтверждения оплаты (WebView2 из Windows).

- Сначала скачайте библиотеку звонков, она слишком большая для репозитория: `powershell -ExecutionPolicy Bypass -File vendor\ntgcalls\fetch.ps1`
- Пример без аккаунта: `cargo run -- --demo`
- Настоящий вход: скопируйте `config.example.toml` в `config.toml`, впишите `api_id` и `api_hash` с my.telegram.org и выполните `cargo run`
- Тесты: `cargo test`
- Установка с ярлыками: `powershell -ExecutionPolicy Bypass -File install.ps1`

Как разложен код, написано в [ARCHITECTURE.md](ARCHITECTURE.md).

![Окно программы на выдуманных чатах](screenshot.png)

`config.toml` и папки `tdlib-data`, `tdlib-data-2` и так далее дают доступ к аккаунтам, никому их не передавайте.

Шрифты, иконки, темы и размеры взяты из Telegram Desktop (GPLv3 с исключением для OpenSSL,
см. `LICENSE` и `LEGAL-tdesktop.txt`), поэтому проект распространяется под GPLv3.
Готовая TDLib 1.8.61 в `vendor/tdlib` взята из релиза tdlib-rs 1.4.0.

Строки интерфейса берутся по ключам Telegram Desktop (`src/kit/lang.rs`). Английские лежат в `assets/lang/en.strings`:
это файл `Telegram/Resources/langs/lang.strings` из Telegram Desktop 7.5.4 (коммит `ee5819b`), лицензия та же, GPLv3 с исключением для OpenSSL.
Русские лежат в `assets/lang/ru.strings`: это официальный русский пакет Telegram Desktop с translations.telegram.org, выгруженный 26.12.2026.
Строки, которых в Telegram Desktop нет, записаны в `own.ru.strings` и `own.en.strings` рядом. Язык выбирается в Настройки → «Язык»: русский, английский, любой язык Telegram или свой файл `.strings`.
После входа в аккаунт программа для этого запускается заново. В `layout.txt` это строка `language`, без неё язык русский.

Масштаб интерфейса от 50 до 300 % меняется в настройках, на один запуск его задаёт `-scale 150`.

Темы выбираются в настройках чатов: четыре темы Telegram Desktop (светлые Classic и Day, тёмные Tinted и Night) и Claude.
Можно поставить и свою тему: файл `.tdesktop-theme` или палитру. Новая установка выглядит как Telegram Desktop и следует за тёмным режимом Windows; «Ночной режим» есть и в главном меню.
Цвета в духе приложения Claude лежат в `assets/themes/claude.tdesktop-theme` поверх тёмной темы Tinted;
у тех, кто пользовался программой до появления выбора тем, остаётся Claude.

Картинки эмодзи в `assets/emoji` взяты из Telegram Desktop. Их рисунок принадлежит Apple,
поэтому перед распространением программы их стоит заменить свободным набором, например Noto или Twemoji.

Анимированные стикеры TGS рисует [rlottie](https://github.com/desktop-app/rlottie) из `vendor/rlottie`
(LGPL 2.1 и другие лицензии, см. `vendor/rlottie/COPYING`), WEBM декодирует `rusty_vp9`.
Видео, GIF, кружочки и звук проигрывает Media Foundation, встроенный в Windows, поэтому набор
форматов зависит от системы. Голосовые (Opus) декодирует и записывает `opus-pure` (BSD-3). Кружочки сжимает тоже Media Foundation. В примере (`--demo`) микрофон
и камера не включаются: вместо них записывается искусственный сигнал.

Просмотр фото и видео: стрелки листают, колесо приближает, пробел ставит видео на паузу, Esc закрывает. Кнопка в заголовке меняет полный экран на окно, видео можно оставить в маленьком окне поверх всех остальных.
Текст сообщения выделяется мышью, двойной клик берёт слово, тройной абзац, Shift со стрелками меняет выделенное, Ctrl+C копирует.
Истории открываются из ленты над чатами: стрелки листают, пробел ставит на паузу. Автор видит, что вы посмотрели историю.
Свою историю добавляет кнопка «Добавить» в той же ленте: перед публикацией выбирают, кто её увидит и на сколько часов (`src/stories/post.rs`). Незаконченные истории хранятся до выхода из программы.
Данные мини-приложений хранятся в папке `web-data`.

Звёзды и TON: Настройки → «Мои звёзды» (`src/stars/`). Счета ботов оплачиваются картой или звёздами (`src/bots/pay.rs`): номер карты уходит только платёжной системе и нигде не сохраняется, банк спрашивает подтверждение в отдельном окне.
Платный пост, сообщение или реакция всегда сначала показывают цену. Посмотреть на примерах, где ничего не списывается: `cargo run -- --demo=9601` (счета), `--demo=-9600` (платные посты), `--demo=9602` (платные сообщения).

С переменной окружения `RUSTGRAM_MUTE=1` всё играет без звука, это удобно для тестов.
С `RUSTGRAM_HIDDEN=1` окно рисуется за пределами экрана, без фокуса и кнопки на панели задач: так программу проверяют незаметно.
Строка слева ищет чаты, контакты, публичные каналы и сообщения во всех чатах.
Поиск в открытом чате: лупа сверху или Ctrl+F. Enter ищет заново, F3 и Shift+F3 переходят между найденным, Esc закрывает.

Чат, тему, архив или аккаунт открывает в отдельном окне Ctrl+клик или меню правой кнопки (`src/app/rooms.rs`). Если выйти из программы с такими окнами, при следующем запуске она предложит их вернуть.

Размер и место окон и ширина списка чатов хранятся в `layout.txt`. Чтобы сбросить их, закройте программу и удалите файл.
Для проверок другой файл задаёт переменная `RUSTGRAM_LAYOUT`.

Ссылки `tg://` открывает эта программа, если включить это в Настройки → Система; прежняя программа вернётся, когда переключатель выключат (`src/app/protocol.rs`).

Уведомления включаются и выключаются в меню слева вверху. Вместо своих окон можно выбрать уведомления Windows: Настройки → Система. Чаты со своими настройками собраны в Настройки → «Уведомления и звуки» → «Исключения». Посмотреть их на примере: `cargo run -- --demo --notify`.

Оформление текста: выделите его и нажмите правую кнопку или клавиши. Ctrl+B жирный, Ctrl+I курсив, Ctrl+U подчёркнутый,
Ctrl+Shift+X зачёркнутый, Ctrl+Shift+M моноширинный, Ctrl+Shift+P скрытый, Ctrl+K ссылка, Ctrl+Shift+. цитата, Ctrl+Shift+K блок кода, Ctrl+Shift+N без оформления.
Группы с темами открываются списком тем или вкладками над чатом (`src/chats/tabs.rs`), меню группы переключает её на все сообщения вместе.
Значки тем в `assets/topics` взяты из Telegram Desktop.

Анимации интерфейса лежат в `src/kit/anim.rs`. Чтобы рассмотреть их, замедли всё в несколько раз переменной `RUSTGRAM_SLOW`, например `8`.

Звонки: личные и групповые, с голосом, камерой и показом экрана или окна. Звук и видео передаёт [ntgcalls](https://github.com/pytgcalls/ntgcalls) 4.0.0-rc02 (LGPL-3.0,
см. `vendor/ntgcalls/LICENSE`) в отдельном процессе той же программы (`--call-helper`), без доступа к аккаунту.
Файл `vendor/ntgcalls/lib/ntgcalls.lib` взят из `ntgcalls.windows-x86_64-static_libs.zip` в релизе v4.0.0-rc02, SHA-256 архива:
`22f6c3df4bf8c6b046d4ad637b29c30f0ce6849915287c12f0179cae3d9b9cb7`. Без него проект не соберётся.
Посмотреть входящий звонок на примере: `cargo run -- --demo --call`, видеозвонок: `--call=video`.
Из `vendor/rlottie` убрана фоновая отрисовка: она мешала собрать программу вместе с ntgcalls.
Микрофон и динамик программа открывает сама (`src/calls/call_sound.rs`): воспроизведение в ntgcalls падало через несколько секунд. Звук передаётся несжатым, и это надо указать явно (`Format::Pcm`): иначе ntgcalls примет его за готовый Opus.
Устройства для звонков выбираются в настройках, «Звук и камера». Микрофон действует и для голосовых.
Камеру и экран программа тоже снимает сама (`src/calls/call_video.rs`) и отдаёт ntgcalls кадры I420 с их настоящим размером, иначе он их растянет. Экран идёт тем же потоком, что и камера, поэтому показать можно что-то одно.
Ход звонка (версия протокола, соединение) пишется в терминал строками `call: ...`.
Эхо и шум из микрофона убирает [sonora](https://github.com/dignifiedquire/sonora) (BSD-3-Clause), обработка звука из WebRTC на Rust: `src/calls/call_clean.rs`. Она действует только в звонках. Шум убирается сразу, а эхо включается в настройках, «Звук и камера»: когда говорят оба, вместе с эхом теряется часть своего голоса.
Звук компьютера при показе экрана берёт `src/calls/computer_sound.rs`: с окном только звук его программы, с экраном всё, кроме Rustgram. В группе он идёт отдельным потоком, в личном звонке вместе с голосом.
В группе камера и экран идут одновременно, двумя соединениями. В личном звонке картинка одна: программы Telegram там ждут только одну.
Групповые звонки (`src/calls/group_call.rs`, `src/calls/group_view.rs`): видеочаты групп и трансляции каналов. Войти можно из полоски под названием чата, начать из меню чата. Входишь всегда с выключенным микрофоном. В группе экран идёт отдельным соединением. Голоса участников программа смешивает сама, там же действует громкость каждого. Одновременно видно до четырёх камер и экранов, одну картинку можно закрепить.
Посмотреть групповой звонок на примере: `cargo run -- --demo=12 --room`, без видео: `--room=list`.
Звонки по ссылке (`src/calls/link_call.rs`) не привязаны к чату и зашифрованы от участника до участника. Ключи хранит TDLib, поэтому `src/calls/call_seal.rs` подменяет в ntgcalls две функции шифрования (адреса в таблице класса `Session`) и передаёт кадры TDLib. Если версия библиотеки другая, подмена откажется работать. Пример: `cargo run -- --demo --link`, ещё `--link=made`, `--link=join`, `--link=invited`.

Настройки (`src/settings/window/`) открываются шестерёнкой слева внизу или из меню слева вверху. Тема, размер текста, автозагрузка и другие
настройки этого компьютера хранятся в `layout.txt`, остальные меняются в аккаунте Telegram.
Фото профиля, номер, облачный пароль и исключения конфиденциальности меняет `src/settings/account.rs`. В примере пароль `demo`, а код всегда `12345`;
окно фото можно открыть сразу: `cargo run -- --demo --picture=<файл>`.

Установить как обычную программу: `powershell -ExecutionPolicy Bypass -File install.ps1`. Скрипт собирает быструю версию в папку `app`
и делает ярлыки на рабочем столе и в меню «Пуск». Папку проекта после этого удалять нельзя: в ней лежат данные аккаунта.
Крестик прячет окно в значок возле часов, выход там же по правой кнопке. Автозапуск и поведение крестика: Настройки → Система.
`--tray` запускает сразу свёрнутой, `--quit` закрывает работающую копию. Ошибки установленной версии пишутся в `rustgram.log`.
Самолётик на иконке повторяет логотип Telegram, перед распространением его надо заменить.

Правая кнопка на кнопке отправки: отправить без звука или позже (`src/messages/later.rs`). Группами, каналами и темами управляет `src/groups/manage/`.
Обычная группа становится супергруппой, когда ей задают публичную ссылку, темы, медленный режим или админа. Заявки на вступление принимаются в управлении или через полоску над чатом.

## Секретные чаты

Начать секретный чат можно в меню чата с человеком. В том же меню у секретного чата есть ключ шифрования, таймер удаления и завершение. Такой чат есть только на этом компьютере и на устройстве собеседника: если удалить `tdlib-data` или выйти из аккаунта, он пропадёт. Фото и видео с таймером открываются по клику и не сохраняются в файл.

## Несколько аккаунтов

Добавить аккаунт и переключиться на другой можно в меню слева вверху, всего их может быть пять. Все они подключены одновременно, и уведомления приходят от каждого. У каждого своя папка: у первого `tdlib-data`, у следующих `tdlib-data-2` и дальше, а данные мини-приложений в `web-data` и `web-data-2`. Список аккаунтов хранится в `accounts.txt`. Настройки из `layout.txt` общие для всех.

Второй выдуманный аккаунт для проверки добавляет `--demo --accounts`.

Chats open at the first unread message, and only what is on the screen is marked as read (`src/messages/unread.rs`). Typing `@` in a group suggests members and `/` in a chat with a bot its commands (`src/messages/hints.rs`).

Who has read a message (`src/messages/seen.rs`) is at the end of its menu. The calendar for going to a day (`src/messages/dates.rs`) opens from a date in a chat or from the search in it.

Pinned chats can be dragged into another order (`src/chats/moving.rs`). The middle button on a chat, or a swipe over it with two fingers that rest for a moment at its end, does a quick action that is chosen in the chat settings (`src/chats/quick.rs`, `src/chats/swipe.rs`). Both searches can be narrowed down by kind, chats, time or author (`src/search/filters.rs`).

`--strangers` shows what is offered with unknown people and new sign-ins (`src/people/strangers.rs`), and `--password` the page where the password is asked for (with `--demo`).
`--many` adds a thousand chats to the list, and with `--touchpad` the wheel stands for two fingers on a touchpad, so that swipes over the list can be tried without one (with `--demo`).

What happens in a chat is told in the middle of it (`src/telegram/events.rs`), and links show what is behind them (`src/messages/previews.rs`).

Places and contacts have cards of their own (`src/messages/places.rs`). Telegram draws the maps; a click on one opens it in the browser.

Messages in other languages can be translated from their menu (`src/messages/translate.rs`), checklists ticked off (`src/messages/tasks.rs`), and stories that were passed on are shown with their picture (`src/stories/story.rs`).

The menu of a message also has its link, who voted or reacted, favourite stickers and complaints (`src/messages/about.rs`). Proxies are kept by TDLib for each account (`src/settings/proxies.rs`); calls do not go through them.
The contacts are in `src/people/contacts.rs`.
Recent actions are in `src/groups/journal/`, reactions of a group in `src/groups/manage/reactions.rs`, writing in a channel's name in `src/groups/speakers.rs`.
Links to folders are in `src/chats/folder_links.rs`.
Recently found chats, slow mode and discussion groups are in `src/chats/recent.rs`.

Фото перед отправкой открывается в редакторе (`src/editor/`): обрезка, поворот, кисти, текст, фигуры, стикеры. Клавиши редактора показывает кнопка с клавиатурой или «?».

Скачанные по нажатию видео, музыка и файлы собраны в «Загрузки» в меню слева вверху (`src/media/downloads.rs`), сколько места они занимают и что удалить, показывает Настройки → «Данные и память» (`src/media/cache.rs`). Фото и видео можно отправить под спойлером, а при правке сообщения заменить файл через скрепку.

Фон чатов (`src/kit/backdrop.rs`) выбирается в Настройки → «Настройки чатов» и меняется только на этом компьютере. Своё фото копируется рядом с `layout.txt` под именем `background-….jpg`.

Раздел «Избранного» открывается из меню чата «Избранное» (`src/chats/saved.rs`). Значки после имён рисует `src/kit/badges.rs`, звуки уведомлений выбираются в `src/settings/tunes.rs`, а статьи с кнопкой «Быстрый просмотр» показывает `src/messages/article.rs`. Истории в профиле, архив своих и меню стикеров и GIF — в `src/stories/shelf.rs`. Наборы стикеров в настройках — в `src/stickers/sets.rs`.

Статистика каналов, больших групп и отдельных записей с графиками — в `src/groups/stats.rs`, эффекты сообщений — в `src/messages/effects.rs`: они выбираются правой кнопкой на кнопке отправки. Боты отвечают и прямо в поле ввода: `@бот запрос` (`src/bots/inline.rs`). Игры ботов открываются в том же окне, что и мини-приложения (`src/bots/webapp.rs`).

Цитата части сообщения — в `src/messages/quotes.rs`: выделите текст и нажмите правую кнопку. Клавиши — в `src/app/keys.rs`: Ctrl+Tab и Alt+стрелки переключают чаты,
Ctrl+1…8 папки или закреплённые чаты, Ctrl+9 архив, Ctrl+0 «Избранное», Ctrl+стрелки выбирают сообщение для ответа, Ctrl+L блокирует программу.
Все сочетания показывает окно по клавише «?» (`src/app/legend.rs`), а меняет страница Настройки → «Сочетания клавиш» (`src/settings/window/shortcuts.rs`).
Свои сочетания хранятся в `shortcuts-custom.txt` рядом с `layout.txt` (строка `клавиши = команды`), обычные для справки перечислены в `shortcuts-default.txt`.

Код-пароль — в `src/app/lock.rs`. В `layout.txt` хранится только его отпечаток, но файлы Telegram на диске не шифруются.
Вход по номеру телефона — в `src/app/entry.rs`, пример открывается так: `--demo --enter`.

Экспорт истории чата в HTML — в `src/chats/export.rs`, открывается из меню чата. В примере файлы пишутся в `%TEMP%\rustgram`.
Голоса каналов и групп и данные компаний в профиле — в `src/groups/boosts.rs`, эмодзи-статус и участие в розыгрышах — в `src/people/status.rs`.
Заметки о контактах и кнопки ботов с паролем открывают те же окна, что и остальные данные аккаунта (`src/settings/account.rs`).

Всё копируется через `hidden::copy`: при скрытых проверках (`RUSTGRAM_HIDDEN=1`) буфер обмена не меняется.

Метки «Избранного» — в `src/chats/tags.rs` (ряд под поиском, правая кнопка даёт метке название), выбор людей или чата для бота — в `src/bots/asks.rs`.
Журнал звонков — в `src/calls/call_log.rs`, расшифровка голосовых — в `src/media/speech.rs`, превью ссылки над полем ввода — в `src/messages/link_bar.rs`.
Неушедшее сообщение остаётся в чате с красным значком, его можно отправить ещё раз через меню.
Цвет имени, личный канал в профиле и передача прав владельца — в `src/people/looks.rs`.
Сообщения внутри группового звонка — в `src/calls/room_chat.rs`.
Свои наборы стикеров — в `src/stickers/sticker_maker.rs`: картинки ужимаются до 512 точек и 512 КБ, прозрачность остаётся.
Подсказки эмодзи после `:` и хештегов после `#` — в `src/messages/hints.rs`.
Музыка в профилях — в `src/people/tunes_shown.rs`: у этих песен нет сообщений, поэтому номера у них отрицательные.
Стикер-приветствие в пустом чате и сообщения от самого Telegram — в `src/chats/greet.rs`.
Темы и обои отдельных чатов — в `src/chats/wall.rs`.
Личные сообщения каналам — в `src/groups/letters.rs`.
Оценка звонка, эффекты от нажатия на эмодзи и правка своих наборов — в `src/messages/taps.rs`.
Метки папок и поиск по постам всех каналов — в `src/chats/labels.rs`.
Быстрая реакция двойным кликом, вход на сайты через бота и фото для контакта — в `src/messages/quick.rs`.
Альбомы историй в профиле — в `src/stories/albums.rs`, скрытие темы «Общее» — в `src/chats/forum.rs`.
Порядок закреплённых тем, отозванные ссылки, частые контакты и очистка недавних стикеров — в `src/chats/tidy.rs`.
Несколько имён пользователя и предложение дня рождения — в `src/people/names.rs`.
Посты в канале без звука и проверка фактов — в `src/messages/hush.rs`.
Набор стикеров группы — в `src/stickers/group_set.rs`.
Цвет профиля — в `src/people/tints.rs`, пересказ сообщений — в `src/messages/translate.rs`.
Ссылки на наборы стикеров, истории, контакты и другое внутри Telegram — в `src/telegram/deep.rs`.
