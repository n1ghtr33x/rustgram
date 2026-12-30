# Настройки, аккаунт, конфиденциальность, темы, язык

Покрыто: все разделы настроек эталона (`settings/sections/*`, `settings/cloud_password/*`, `settings/settings_*.cpp`), связанные окна из `boxes/*` (язык, автозагрузка, прокси, путь сохранения, звуки, обои, автоблокировка, удаление аккаунта, словари, легенда клавиш), вход и регистрация (`intro/*`), несколько аккаунтов (`main/main_domain.h`, `settings_information.cpp`), темы (`window/themes/*`), язык (`lang/*`). Со стороны Rustgram прочитаны `settings/*`, `app/*`, `kit/theme.rs`, `kit/backdrop.rs`, `chats/wall.rs`, `people/{looks,status,tints,names}.rs`, `stickers/sets.rs`, `calls/call.rs` (устройства), `telegram/td/signing.rs`, `telegram/deep.rs`. Наличие методов TDLib сверено по `tdlib-rs-1.4.0/tl/api.tl`.

Не проверено: работа на практике (запускать запрещено), пиксельные размеры и анимации страниц настроек, содержимое подмодулей lib_ui, lib_base, lib_spellcheck (не скачаны). Premium, звёзды и Business только упомянуты (подробности у агента 6). Экспорт аккаунта (`export/*`) и Passport (`passport/*`) сверены на уровне «есть/нет», без разбора по шагам.

Пути: эталон от `Telegram/SourceFiles`, Rustgram от `src`. «—» в столбце Rustgram значит, что поиск по методам TDLib, по русским и английским строкам и по карте файлов ничего не дал.

## 1. Главный экран настроек

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Окно настроек: список разделов, «назад», закрытие | settings/sections/settings_main.cpp:362 | settings/window/main_page.rs:18; settings/window/mod.rs:307 | есть | – | – | повседневное |
| Шапка: фото, имя, телефон, имя пользователя | settings/sections/settings_main.cpp:174 | settings/window/main_page.rs:147 | частично | Нет копирования имени и телефона по правой кнопке (эталон :174–185), ссылки «добавить имя пользователя» (:278), клика по фото | S | вид |
| QR-код своего профиля из шапки настроек | settings/sections/settings_main.cpp:228 | people/profile.rs:550 | частично | В шапке настроек кнопки нет, QR открывается только из своего профиля | S | редкое |
| Меню «⋮» в шапке: добавить аккаунт, изменить данные, выйти | settings/sections/settings_main.cpp:694 | settings/window/account_page.rs:284; app/accounts.rs:602 | частично | Самого меню нет: выход лежит внизу «Моего аккаунта», добавление аккаунта в главном меню слева | S | повседневное |
| Поиск по настройкам | settings/settings_search.cpp:144 | — | нет | Поле поиска, индекс всех пунктов с ключевыми словами, недавние запросы, подсказки из FAQ (эталон :559) | L | повседневное |
| Масштаб интерфейса | settings/sections/settings_main.cpp:1054; settings/settings_scale_preview.cpp | — | нет | Ползунок, «по умолчанию», превью, перезапуск (эталон :1144). В Rustgram меняется только размер текста сообщений 12–20 (settings/window/main_page.rs), остальное следует DPI Windows. Одного общего места для масштаба нет: см. 08-look-anim.md, «Масштаб интерфейса» | L | вид |
| Клавиши в настройках | settings/settings_key_navigation.cpp:107 | ui/frame.rs:281 | частично | Работает только Esc (назад); нет стрелок, PageUp/PageDown, Enter и пробела по пунктам | M | вид |
| Подсказка «ваш номер ещё актуален?» | settings/sections/settings_main.cpp:862 | — | нет | Плашка по suggestedActionCheckPhoneNumber с ответами «да/нет» | S | редкое |
| Подсказка «помните облачный пароль?» | settings/sections/settings_main.cpp:979 | — | нет | Плашка по suggestedActionCheckPassword и шаг проверки пароля | S | редкое |
| Раздел Telegram Premium | settings/sections/settings_main.cpp:511; settings/sections/settings_premium.cpp | — | нет | Весь раздел; подробности у агента 6 | L | платное |
| «Мои звёзды» и баланс TON | settings/sections/settings_main.cpp:522; settings/sections/settings_main.cpp:540 | — | нет | Оба раздела с балансом и историей; подробности у агента 6 | L | платное |
| Telegram Business | settings/sections/settings_main.cpp:557; settings/sections/settings_business.cpp; settings/business/* | — | нет | Приветствие, «нет на месте», быстрые ответы, часы работы, адрес, ссылки на чат, вступление, чат-боты (они же «Автоматизация чатов», settings/sections/settings_information.cpp:501). В Rustgram есть только показ чужих данных компании (groups/boosts.rs:89). Подробности у агента 6 | L | платное |
| «Отправить подарок» | settings/sections/settings_main.cpp:566 | — | нет | Выбор получателя и подарка; подробности у агента 6 | L | платное |
| Ссылки tg://settings/… на конкретные разделы | core/deep_links/deep_links_settings.cpp:166 | telegram/deep.rs:94 | частично | Любая такая ссылка открывает только главную страницу настроек, без перехода в раздел и подсветки пункта | M | редкое |
| Версия программы | settings/sections/settings_advanced.cpp:1159 | settings/window/main_page.rs:213 | есть | – | – | редкое |

## 2. Мой аккаунт

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Имя и фамилия | settings/sections/settings_information.cpp:598; boxes/add_contact_box.cpp:1599 | settings/window/account_page.rs:223; settings/window/account_page.rs:137 | есть | – | – | повседневное |
| «О себе» | settings/sections/settings_information.cpp:683 | settings/window/account_page.rs:225; settings/window/account_page.rs:140 | частично | Нет счётчика оставшихся символов и лимита (70, с Premium 140), ошибка приходит только от сервера | S | повседневное |
| Имя пользователя | settings/sections/settings_information.cpp:637; boxes/username_box.cpp:247 | settings/window/account_page.rs:226; settings/window/account_page.rs:146 | частично | Нет проверки «свободно/занято/короткое» во время набора (эталон boxes/username_box.cpp:180–219), ссылки t.me/… для копирования, подсказки про покупку на Fragment (:430) | S | повседневное |
| Несколько имён пользователя: включить, выключить, порядок | boxes/peers/edit_peer_usernames_list.cpp:262 | people/names.rs:50; people/names.rs:76 | есть | – | – | редкое |
| Номер телефона: показ и смена | settings/sections/settings_information.cpp:609 | settings/account.rs:444; settings/account.rs:1630 | есть | В эталоне смены нет (только сообщение «меняйте в мобильном приложении»), Rustgram меняет номер сам | – | редкое |
| День рождения | settings/sections/settings_information.cpp:441; ui/boxes/edit_birthday_box.cpp:32 | settings/window/account_page.rs:166; settings/window/account_page.rs:19 | частично | Дата вводится строкой ДД.ММ.ГГГГ, нет выбора колёсами, кнопки «сбросить» (эталон :215), ссылки на правило приватности | S | редкое |
| Личный канал в профиле | settings/sections/settings_information.cpp:537 | people/looks.rs:55 | есть | – | – | редкое |
| Цвет имени | settings/sections/settings_information.cpp:1232; boxes/peers/edit_peer_color_box.cpp:2459 | people/looks.rs:33 | частично | Только 7 базовых цветов; нет превью сообщения, расширенных цветов, выбора эмодзи-узора для ответов, коллекционных оформлений | M | платное |
| Цвет профиля | boxes/peers/edit_peer_color_box.cpp:2458 | people/tints.rs:67 | частично | Нет превью профиля, выбора эмодзи-узора (уже стоящий узор сохраняется: people/tints.rs:107), оформления из подарка | M | платное |
| Эмодзи-статус | window/window_main_menu.cpp:115 | people/status.rs:72; settings/window/account_page.rs:249 | частично | Нет срока действия, поиска и полной панели эмодзи; статусы из подарков отбрасываются (people/status.rs:85); нет кнопки в главном меню | M | платное |
| Фото профиля из файла с кадрированием | settings/sections/settings_information.cpp:288 | settings/account.rs:1247; settings/account.rs:1112 | есть | – | – | повседневное |
| Видео как фото профиля | settings/sections/settings_information.cpp:309 | settings/account.rs:217; settings/account.rs:414 | есть | – | – | редкое |
| Фото с веб-камеры | ui/controls/userpic_button.cpp:458 | — | нет | Окно камеры со снимком | M | редкое |
| Фото из буфера обмена | ui/controls/userpic_button.cpp:467 | — | нет | Пункт меню и вставка картинки | S | редкое |
| Аватар из эмодзи или стикера (конструктор) | info/userpic/info_userpic_emoji_builder_widget.cpp:429 | — | нет | Выбор эмодзи, фона и цвета, отправка как markup-фото | L | редкое |
| Редактор фото перед установкой | editor/photo_editor_layer_widget.cpp:93 | settings/account.rs:1112 | частично | Есть только квадрат, сдвиг и приближение; нет поворота, отражения, рисования | M | редкое |
| Удаление фото профиля | media/view/media_view_overlay_widget.cpp:3867 | settings/account.rs:437; settings/account.rs:1621 | частично | Удаляется только текущее фото; прежние фото в настройках не видны и не удаляются | S | редкое |

## 3. Вход, регистрация, несколько аккаунтов, выход

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Стартовый экран с кнопкой начала | intro/intro_start.cpp:25 | app/login.rs:283-316, 412-426, 511-513, 614, 684; Enter и пробел: ui/frame.rs:532-541 | есть | – | – | вид |
| Вход по QR-коду | intro/intro_qr.cpp:239 | app/login.rs:151; app/login.rs:59 | есть | – | – | повседневное |
| Вход по номеру телефона | intro/intro_phone.cpp:91 | app/entry.rs:266; app/login.rs:452-486 | частично | Шаг разложен по intro.style, но поле одно: нет выбора страны, кода страны отдельным полем и автоформата номера (эталон :64–65) | M | повседневное |
| Ввод кода входа | intro/intro_code.cpp:100 | app/entry.rs:41-134, 196-232; app/login.rs:322-404 | частично | Ячейки под цифры, вставка и автоотправка есть; нет таймера «позвоним через…» (:124–144) и кнопки Fragment (:425), есть только текст | S | повседневное |
| Привязка почты и код из письма при входе | intro/intro_email.cpp:45 | app/entry.rs:84; app/entry.rs:153 | есть | – | – | редкое |
| Облачный пароль при входе с подсказкой | intro/intro_password_check.cpp:60 | app/login.rs:202; telegram/td/signing.rs:66 | есть | – | – | повседневное |
| Восстановление пароля по почте при входе | intro/intro_password_check.cpp:79 | settings/account.rs:632; settings/account.rs:475 | есть | – | – | редкое |
| Сброс аккаунта, когда пароль забыт и почты нет | intro/intro_widget.cpp:497 | — | нет | Вместо сброса показан текст «только в официальном приложении» (app/login.rs:232); нужен deleteAccount при входе и ожидание срока (эталон :579–617) | S | редкое |
| Вход по ключу доступа (passkey) | intro/intro_qr.cpp:384 | — | нет | getAuthenticationPasskeyParameters, checkAuthenticationPasskey и вызов WebAuthn Windows | L | редкое |
| Регистрация нового аккаунта | intro/intro_signup.cpp:57 | — | нет | На шаге WaitRegistration показан отказ «создайте аккаунт на телефоне» (app/entry.rs:93); нужны имя, фамилия, фото, registerUser | M | редкое |
| Условия использования: принять или отклонить | intro/intro_widget.cpp:662 | chats/greet.rs:203; kit/boxes.rs:947 | частично | Есть окно с кнопкой «Принять» при обновлении условий; нет отказа с удалением аккаунта и показа условий при регистрации (:517) | S | редкое |
| Окно «номер заблокирован» со ссылкой на помощь | boxes/phone_banned_box.cpp:61 | settings/account.rs:321 | частично | Только строка ошибки; нет кнопки письма в поддержку | S | редкое |
| Настройки с экрана входа: язык, масштаб, тема, прокси | settings/settings_intro.cpp:253; intro/intro_widget.cpp:89 | app/login.rs:652-659 | частично | До входа доступен только прокси: его кнопка стоит на месте кнопки настроек | M | редкое |
| Несколько аккаунтов: добавить и переключить | settings/sections/settings_information.cpp:1266; main/main_domain.h:39 | app/accounts.rs:337; app/accounts.rs:533 | есть | Лимит другой: 5 против 3 (6 с Premium) в эталоне | – | повседневное |
| Счётчик непрочитанного у других аккаунтов | settings/sections/settings_information.cpp:1576 | app/accounts.rs:561 | есть | – | – | повседневное |
| Порядок аккаунтов перетаскиванием | settings/sections/settings_information.cpp:1111 | — | нет | Перетаскивание и запись порядка в accounts.txt | M | редкое |
| Меню аккаунта по правой кнопке | settings/sections/settings_information.cpp:920 | — | нет | Уведомления этого аккаунта, копировать телефон, перейти, выйти (эталон :930–963) | M | редкое |
| Аккаунт в отдельном окне | settings/sections/settings_information.cpp:920 | — | нет | Все аккаунты живут в одном окне (app/accounts.rs:278) | L | редкое |
| Выход из аккаунта с подтверждением | settings/sections/settings_main.cpp:710; window/window_controller.cpp:595 | settings/window/account_page.rs:156; kit/boxes.rs:826 | есть | – | – | повседневное |

## 4. Уведомления и звуки

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Уведомления на рабочем столе: общий выключатель | settings/sections/settings_notifications.cpp:949 | settings/window/notifications.rs:107; app/notify.rs:649 | есть | – | – | повседневное |
| Быстрый выключатель в трее и главном меню | tray.cpp:103 | app/tray.rs:148; people/profile.rs:1228 | есть | – | – | повседневное |
| Показывать текст сообщения | settings/sections/settings_notifications.cpp:863 | settings/window/notifications.rs:115; app/notify.rs:535 | есть | – | – | повседневное |
| Показывать имя отправителя | settings/sections/settings_notifications.cpp:860 | — | нет | Отдельного выключателя нет, имя чата показано всегда | S | повседневное |
| Образец уведомления прямо в настройках | settings/sections/settings_notifications.cpp:764 | — | нет | Картинка-превью, которая меняется вместе с переключателями | S | вид |
| Звук уведомлений: выключатель | settings/sections/settings_notifications.cpp:982 | settings/window/notifications.rs:110 | есть | – | – | повседневное |
| Громкость уведомлений (общая и по типам чатов) | settings/sections/settings_notifications.cpp:995; settings/sections/settings_notifications_type.cpp:404 | — | нет | Ползунки громкости; звук играет через MCI без уровня (app/notify.rs:215) | S | редкое |
| Мигание значка на панели задач | settings/sections/settings_notifications.cpp:962 | — | нет | FlashWindowEx при новом сообщении и выключатель | S | повседневное |
| Уведомления от всех аккаунтов или только от активного | settings/sections/settings_notification_accounts.cpp:44 | app/notify.rs:110 | частично | Всегда от всех аккаунтов, выбора нет | S | редкое |
| Личные чаты, группы, каналы: включить и выключить | settings/sections/settings_notifications.cpp:1197; settings/sections/settings_notifications_type.cpp:685 | settings/window/notifications.rs:123 | есть | – | – | повседневное |
| Звук для каждого типа чатов | settings/sections/settings_notifications_type.cpp:693 | settings/window/notifications.rs:141; settings/tunes.rs:92 | есть | – | – | повседневное |
| Свои звуки: выбор, загрузка, прослушивание | boxes/ringtones_box.cpp:117 | settings/tunes.rs:92; settings/tunes.rs:175; settings/tunes.rs:152 | частично | Нет удаления загруженного звука (эталон :199, в TDLib removeSavedNotificationSound) | S | редкое |
| Исключения: список чатов со своими настройками | settings/sections/settings_notifications_type.cpp:731 | media/downloads.rs:366 | частично | Один общий список без деления по типам; нельзя добавить исключение из настроек (эталон :731), не показано, что именно изменено (эталон :351–360) | M | повседневное |
| Удалить все исключения | settings/sections/settings_notifications_type.cpp:739 | media/downloads.rs:348; media/downloads.rs:417 | есть | – | – | редкое |
| Реакции: от кого уведомлять | settings/sections/settings_notifications_reactions.cpp:181 | settings/window/notifications.rs:158; chats/greet.rs:217 | есть | – | – | редкое |
| Реакции: показывать отправителя и текст | settings/sections/settings_notifications_reactions.cpp:218 | — | нет | Выключатель show_preview в ReactionNotificationSettings | S | редкое |
| Голоса в опросах: от кого уведомлять | settings/sections/settings_notifications_reactions.cpp:166 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет такого поля: в reactionNotificationSettings только реакции на сообщения и истории (api.tl:3054); эталон: poll_votes_notify_from (api/api_reactions_notify_settings.cpp:133) | – | редкое |
| События: «контакт теперь в Telegram» и закреплённые сообщения | settings/sections/settings_notifications.cpp:1247; settings/sections/settings_notifications.cpp:1264 | — | нет | Два выключателя (setOption disable_contact_registered_notifications и поле disable_pinned_message_notifications) | S | редкое |
| Принимать звонки на этом устройстве | settings/sections/settings_notifications.cpp:1298 | settings/window/privacy.rs:646; people/looks.rs:133 | есть | Лежит в списке устройств, а не в уведомлениях | – | редкое |
| Счётчик непрочитанного: учитывать чаты без звука, папки, считать сообщения | settings/sections/settings_notifications.cpp:1329; settings/sections/settings_notifications.cpp:1346 | — | нет | Три выключателя; сейчас всегда считаются чаты со звуком из основного списка (app/tray.rs:402) | S | повседневное |
| Системные уведомления Windows вместо своих окон | settings/sections/settings_notifications.cpp:1416 | — | нет | Тосты Windows (WinRT) с ответом и выключатель; сейчас только свои окна (app/notify.rs:282) | M | редкое |
| Учитывать режим «Не беспокоить» Windows | settings/sections/settings_notifications.cpp:1453 | app/notify.rs:193 | частично | Учитывается всегда, выключателя нет | S | редкое |
| Экран, угол и число уведомлений | settings/sections/settings_notifications.cpp:1477; settings/sections/settings_notifications.cpp:1548; settings/sections/settings_notifications.cpp:1555 | — | нет | Сейчас жёстко: основной экран, правый нижний угол, три окна (app/notify.rs:151; app/notify.rs:62) | M | повседневное |
| Скрывать содержимое уведомлений под код-паролем | window/notifications_manager.cpp:1283 | app/notify.rs:556 | есть | – | – | редкое |

## 5. Конфиденциальность

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Номер телефона: кто видит | settings/sections/settings_privacy_security.cpp:815; settings/settings_privacy_controllers.cpp:485 | settings/window/mod.rs:112; settings/window/privacy.rs:535 | есть | – | – | повседневное |
| Кто может найти меня по номеру | settings/settings_privacy_controllers.cpp:577 | — | нет | Правило AllowFindingByPhoneNumber и подсказка со ссылкой на профиль (эталон :506–524) | S | повседневное |
| Время захода | settings/sections/settings_privacy_security.cpp:825; settings/settings_privacy_controllers.cpp:631 | settings/window/mod.rs:111 | есть | – | – | повседневное |
| Скрыть время прочтения | settings/settings_privacy_controllers.cpp:691 | settings/window/privacy.rs:270; settings/window/privacy.rs:514 | есть | – | – | редкое |
| Фотографии профиля: кто видит | settings/sections/settings_privacy_security.cpp:835; settings/settings_privacy_controllers.cpp:1145 | settings/window/mod.rs:113 | есть | – | – | повседневное |
| Публичное фото для тех, кому основное скрыто | settings/settings_privacy_controllers.cpp:1282 | — | нет | Установка и удаление (setProfilePhoto с is_public); сейчас всегда false (settings/account.rs:434) | M | редкое |
| Пересылка сообщений | settings/sections/settings_privacy_security.cpp:845; settings/settings_privacy_controllers.cpp:967 | settings/window/mod.rs:116 | частично | Нет образца «так выглядит пересланное сообщение» (эталон :1021) | S | вид |
| Звонки: кто может звонить | settings/sections/settings_privacy_security.cpp:855; settings/settings_privacy_controllers.cpp:830 | settings/window/mod.rs:117 | есть | – | – | повседневное |
| Звонки peer-to-peer: с кем разрешены | settings/settings_privacy_controllers.cpp:873 | — | нет | Правило AllowPeerToPeerCalls со своими исключениями | S | редкое |
| Голосовые сообщения: кто может присылать | settings/sections/settings_privacy_security.cpp:865; settings/settings_privacy_controllers.cpp:1398 | — | нет | Правило AllowPrivateVoiceAndVideoNoteMessages (только с Premium) | S | платное |
| Сообщения: кто может писать, платные сообщения | settings/sections/settings_privacy_security.cpp:889; boxes/edit_privacy_box.cpp:973 | — | нет | setNewChatPrivacySettings: «контакты и Premium», цена в звёздах, исключения без оплаты (эталон :1033–1106) | M | платное |
| День рождения: кто видит | settings/sections/settings_privacy_security.cpp:907; settings/settings_privacy_controllers.cpp:1543 | settings/window/mod.rs:115 | есть | – | – | редкое |
| Подарки: кто дарит, какие типы, значок в чатах | settings/sections/settings_privacy_security.cpp:917; settings/settings_privacy_controllers.cpp:1619 | — | нет | Правило AutosaveGifts и setGiftSettings (эталон :1709–1766) | M | платное |
| «О себе»: кто видит | settings/sections/settings_privacy_security.cpp:927; settings/settings_privacy_controllers.cpp:1506 | settings/window/mod.rs:114 | есть | – | – | редкое |
| Сохранённая музыка: кто видит | settings/sections/settings_privacy_security.cpp:937; settings/settings_privacy_controllers.cpp:1819 | — | нет | Правило ShowProfileAudio | S | редкое |
| Группы и каналы: кто может приглашать | settings/sections/settings_privacy_security.cpp:947; settings/settings_privacy_controllers.cpp:784 | settings/window/mod.rs:118 | есть | – | – | повседневное |
| Исключения «всегда» и «никогда»: люди и группы, счётчик в строке | boxes/edit_privacy_box.cpp:805 | settings/account.rs:1387; settings/account.rs:1464; settings/window/mod.rs:180 | есть | – | – | повседневное |
| Исключения по типам: пользователи Premium, боты и мини-приложения | boxes/edit_privacy_box.cpp:242; boxes/edit_privacy_box.cpp:359 | — | нет | Правила AllowPremiumUsers, AllowBots, RestrictBots в окне исключений | S | редкое |
| Вариант «Близкие друзья» в правилах | boxes/edit_privacy_box.cpp:620 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет такого правила: 11 видов UserPrivacySettingRule (api.tl:8104-8134), близких друзей нет; эталон: inputPrivacyValueAllowCloseFriends (api/api_user_privacy.cpp:98) | – | редкое |
| Новые чаты от незнакомых сразу в архив | settings/sections/settings_privacy_security.cpp:988 | settings/window/privacy.rs:286; settings/window/privacy.rs:525 | есть | – | – | редкое |
| Настройки архива: держать в архиве чаты со звуком и чаты из папок | settings/sections/settings_chat.cpp:969; settings/sections/settings_advanced.cpp:1955 | — | нет | Два выключателя; поля уже читаются (settings/window/privacy.rs:50), но меняется только одно | S | редкое |
| Боты: очистить платёжные данные и адрес доставки | settings/sections/settings_privacy_security.cpp:1024 | — | нет | deleteSavedOrderInfo и deleteSavedCredentials с окном выбора (эталон :150–199) | S | редкое |
| Предлагать частые контакты | settings/sections/settings_privacy_security.cpp:1048 | chats/tidy.rs:200 | частично | Можно убрать одного человека из частых; общего выключателя (опция disable_top_chats) нет | S | редкое |
| Деликатный контент 18+ | settings/sections/settings_privacy_security.cpp:272; settings/sections/settings_chat.cpp:944 | — | нет | Выключатель по опции ignore_sensitive_content_restrictions | S | редкое |
| Открытие файлов: белый список расширений, предупреждение о раскрытии IP | settings/sections/settings_privacy_security.cpp:1130; settings/sections/settings_privacy_security.cpp:383 | — | нет | Список расширений без вопроса и предупреждение перед открытием файлов, которые ходят в сеть | M | редкое |
| Удалить аккаунт при неактивности: срок | settings/sections/settings_privacy_security.cpp:1097; boxes/self_destruction_box.cpp:96 | settings/window/privacy.rs:503; settings/window/mod.rs:261 | есть | – | – | редкое |
| Удалить аккаунт сейчас | boxes/self_destruction_box.cpp:55 | — | нет | Пункт меню, пароль и deleteAccount | S | редкое |

## 6. Безопасность: устройства, сайты, пароли, код-пароль, автоудаление

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Чёрный список: просмотр и разблокировка | settings/sections/settings_blocked_peers.cpp:121; settings/settings_privacy_controllers.cpp:457 | settings/window/privacy.rs:560 | частично | Загружаются только первые 100 (settings/window/privacy.rs:62), заблокированные каналы-отправители отбрасываются (:70–73), нет подгрузки | S | повседневное |
| Добавить в чёрный список из настроек | settings/sections/settings_blocked_peers.cpp:42; settings/settings_privacy_controllers.cpp:106 | — | нет | Кнопка «Заблокировать пользователя» и выбор из чатов | S | редкое |
| Устройства: это устройство и активные сеансы | settings/sections/settings_active_sessions.cpp:1172 | settings/window/privacy.rs:601 | есть | – | – | повседневное |
| Карточка сеанса: приложение, система, IP, место | settings/sections/settings_active_sessions.cpp:449 | settings/window/privacy.rs:614 | частично | Нет IP-адреса, значка типа устройства (эталон :295) и отдельной карточки | S | редкое |
| Завершить сеанс и все другие сеансы | settings/sections/settings_active_sessions.cpp:479; settings/sections/settings_active_sessions.cpp:957 | settings/window/privacy.rs:401; settings/window/privacy.rs:694 | есть | – | – | повседневное |
| Незавершённые попытки входа отдельным блоком | settings/sections/settings_active_sessions.cpp:969 | settings/window/privacy.rs:606 | частично | Такие сеансы стоят в общем списке без пометки (поле is_password_pending не читается) | S | редкое |
| Завершать неактивные сеансы через срок | settings/sections/settings_active_sessions.cpp:995 | settings/window/privacy.rs:685; settings/window/mod.rs:260 | есть | – | – | редкое |
| Переименовать это устройство | settings/sections/settings_active_sessions.cpp:122 | — | нет | Имя устройства зашито: «Desktop» (telegram/td/signing.rs:52) | S | редкое |
| Подтверждение нового входа «Это вы?» | boxes/unconfirmed_auth_denied_box.cpp:63 | people/strangers.rs:224 | есть | – | – | редкое |
| Сайты: список, выйти с одного и со всех | settings/sections/settings_websites.cpp:747; settings/sections/settings_websites.cpp:504 | settings/window/privacy.rs:217; settings/window/privacy.rs:143 | есть | – | – | редкое |
| Карточка сайта и «заблокировать бота» при выходе | settings/sections/settings_websites.cpp:149; settings/sections/settings_websites.cpp:543 | settings/window/privacy.rs:233 | частично | Показаны домен, браузер и дата; нет IP, места, имени бота и галочки блокировки бота | S | редкое |
| Облачный пароль: включить (пароль, подсказка, почта) | settings/cloud_password/settings_cloud_password_start.cpp:33; settings/cloud_password/settings_cloud_password_hint.cpp:60 | settings/account.rs:456; settings/account.rs:1336 | есть | Одна форма вместо четырёх шагов мастера | – | повседневное |
| Подтверждение почты кодом, повтор и отмена | settings/cloud_password/settings_cloud_password_email_confirm.cpp:142 | settings/account.rs:472; settings/account.rs:955; settings/account.rs:1358 | есть | – | – | редкое |
| Сменить пароль | settings/cloud_password/settings_cloud_password_manage.cpp:145 | settings/account.rs:1324 | есть | – | – | редкое |
| Сменить или задать почту восстановления | settings/cloud_password/settings_cloud_password_manage.cpp:155 | settings/account.rs:1325; settings/account.rs:468 | есть | – | – | редкое |
| Отключить пароль | settings/cloud_password/settings_cloud_password_manage.cpp:230 | settings/account.rs:1348; settings/account.rs:464 | есть | – | – | редкое |
| Забыли пароль: восстановление через почту | settings/cloud_password/settings_cloud_password_input.cpp:469 | settings/account.rs:632; settings/account.rs:1328 | есть | – | – | редкое |
| Сброс пароля без почты (ожидание и отмена) | settings/cloud_password/settings_cloud_password_input.cpp:281; settings/cloud_password/settings_cloud_password_input.cpp:482 | — | нет | resetPassword, показ даты pending_reset_date, отмена сброса | S | редкое |
| Почта для входа: смена в настройках | settings/sections/settings_privacy_security.cpp:706; settings/cloud_password/settings_cloud_password_login_email.cpp:61 | — | нет | setLoginEmailAddress и код; сейчас почта задаётся только при входе (app/entry.rs:84) | M | редкое |
| Ключи доступа (passkey): список, создание, удаление | settings/sections/settings_passkeys.cpp:97; settings/sections/settings_passkeys.cpp:214 | — | нет | getLoginPasskeys, addLoginPasskey, removeLoginPasskey и WebAuthn Windows (в эталоне platform/win/webauthn_win.cpp) | L | редкое |
| Код-пароль: включить, сменить, выключить | settings/sections/settings_local_passcode.cpp:458; settings/sections/settings_local_passcode.cpp:1684 | app/lock.rs:350; app/lock.rs:372 | есть | – | – | повседневное |
| Экран блокировки с вводом кода | window/window_lock_widgets.cpp:124 | app/lock.rs:252; app/lock.rs:168 | есть | – | – | повседневное |
| Заблокировать сейчас: клавиши и кнопка | settings/sections/settings_local_passcode.cpp:1403; settings/sections/settings_shortcuts.cpp:65 | app/lock.rs:393; app/keys.rs:972; people/profile.rs:1208 | частично | Ctrl+L (и своё сочетание из настроек), пункт в главном меню и в настройках есть; нет значка замка над списком чатов | S | вид |
| Автоблокировка при бездействии | settings/sections/settings_local_passcode.cpp:1536; boxes/auto_lock_box.cpp:37 | app/lock.rs:27; app/lock.rs:402 | частично | Пять готовых сроков; нет своего времени в часах и минутах (эталон :1524) | S | редкое |
| Разблокировка через Windows Hello | settings/sections/settings_local_passcode.cpp:1672 | — | нет | Выключатель и запрос биометрии Windows | M | редкое |
| Шифрование локальных данных код-паролем | storage/storage_domain.cpp:492 | — | нет | Rustgram прямо не шифрует (app/lock.rs:1); нужен setDatabaseEncryptionKey для каждой базы TDLib | M | редкое |
| Забыли код: выход из аккаунтов | window/window_lock_widgets.cpp:126 | app/lock.rs:205 | есть | – | – | редкое |
| Автоудаление в новых чатах: выкл, день, неделя, месяц | settings/sections/settings_global_ttl.cpp:307 | settings/window/privacy.rs:494; settings/window/mod.rs:262 | есть | – | – | редкое |
| Автоудаление: свой срок | settings/sections/settings_global_ttl.cpp:393 | — | нет | Выбор произвольного срока | S | редкое |
| Автоудаление: применить к существующим чатам | settings/sections/settings_global_ttl.cpp:421 | — | нет | Выбор чатов и setChatMessageAutoDeleteTime для каждого | M | редкое |

## 7. Настройки чатов: темы и обои

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Выбор встроенной темы плитками с превью | settings/sections/settings_chat.cpp:723 | settings/window/themes.rs:37; settings/window/main_page.rs:297 | есть | – | – | вид |
| Светлые темы Classic и Day | window/themes/window_themes_embedded.cpp:360; window/themes/window_themes_embedded.cpp:371 | kit/theme.rs:74; kit/theme.rs:75 | есть | – | – | вид |
| Тёмные темы Tinted и Night | window/themes/window_themes_embedded.cpp:382; window/themes/window_themes_embedded.cpp:393 | kit/theme.rs:76; kit/theme.rs:77 | есть | – | – | вид |
| Акцентный цвет темы: готовые и свой | settings/sections/settings_chat.cpp:95-404 (ColorsPalette, окно своего цвета), 1200-1222 (кружок), 2014-2042 (выбор); ui/widgets/color_editor.cpp:1-1283 (режим HSL); ui/widgets/color_editor.style:10-28; settings/settings.style:358-360 | кружки 24 с кольцом 3 у выбранного и кнопка своего цвета из семи точек: settings/window/themes.rs:16-58, 145-170; settings/window/main_page.rs:231, 311; окно своего цвета 390: поле оттенка и насыщенности 256, ползунок светлоты в пределах темы со стрелками `color_slider_arrow_vertical`, образцы нового и прежнего цвета, поля H, S, L, R, G, B (стрелки и колесо меняют число) и HEX (то, что длиннее поля, обрезается слева): kit/theme/editor.rs:142-465; kit/boxes.rs:165, 342, 679, 1205, 1309; пересчёт палитры: kit/theme/colorize.rs:232-400. Вместо кольца-курсора над полем крест: в GPUI только курсоры Windows (gpui-0.3.0/src/platform.rs:3244, `CursorStyle`) | есть | – | – | вид |
| Системный акцентный цвет Windows | settings/sections/settings_chat.cpp:1816-1826 (флажок), 1942-1957; window/themes/window_themes_embedded.cpp:295-303, 317-322; window/themes/window_theme.cpp:623-643 (подписка на `QGuiApplication::paletteChanged`: при включённой настройке встроенная тема применяется заново) | флажок под кружками, виден у тем с акцентами: settings/window/themes.rs:175-189; цвет Windows читается из `HKCU\Software\Microsoft\Windows\DWM\AccentColor` и хранится: палитра, плитки и кружки берут одно сохранённое значение: kit/theme.rs:144-173, 236-240; GPUI 0.3.0 о смене акцента не сообщает, поэтому реестр перечитывается, когда окно выходит вперёд, и при другом цвете тема применяется заново: app/notify.rs:638; settings/window/themes.rs:194-200 | есть | – | – | вид |
| Авто-ночной режим по теме системы | settings/sections/settings_chat.cpp:778; window/themes/window_theme.cpp:1322 | settings/window/themes.rs:96; main.rs:126; kit/theme.rs:125 | есть | – | – | вид |
| Ночной режим из главного меню | window/window_main_menu.cpp:819 | people/profile.rs:1248; settings/window/themes.rs:138 | есть | – | – | вид |
| Шрифт интерфейса | settings/sections/settings_chat.cpp:787; settings/sections/settings_chat.cpp:2198-2250; ui/boxes/choose_font_box.cpp:851-960; lib_ui/ui/style/style_core_font.cpp:185-321 (ComputeMetrics) | строка «Семейство шрифтов»: kit/theme/font.rs:223-227; settings/window/main_page.rs:232, 316-318; окно: образец сообщения на фоне чата, поиск, «По умолчанию», «Системный шрифт» и все семейства Windows, каждое своим шрифтом, стрелки и Enter: kit/theme/font.rs:149-369; kit/boxes.rs:167, 343, 458, 680, 1211; семейство меняется сразу, без перезапуска, и в окнах уведомлений: kit/theme/font.rs:33-65, 215-221; ui/mod.rs:59; app/notify.rs:906; семейство, которого в Windows нет, не берётся: kit/theme/font.rs:38-49; main.rs:92 | частично | Подгонки размера под метрики Open Sans нет: размеры текста заданы по месту, общего множителя размера для семейства в GPUI 0.3.0 нет | M | вид |
| Облачные темы: список, применить, «показать все» | settings/sections/settings_chat.cpp:804; settings/sections/settings_chat.cpp:2075 | — | нет | Загрузка тем аккаунта, плитки, меню «поделиться, изменить, удалить» (window/themes/window_themes_cloud_list.cpp:802) | L | редкое |
| Применение файла .tdesktop-theme или .tdesktop-palette | window/themes/window_theme.cpp:1373; media/view/media_view_overlay_widget.cpp:5745 | — | нет | Разбор палитры уже есть (kit/theme.rs:37), но темы только вшитые; нужны загрузка zip-темы с фоном, превью и «применить» | M | редкое |
| «Оставить изменения?» с возвратом по таймеру | window/themes/window_theme_warning.cpp:33 | — | нет | Окно после смены темы с автоотменой | S | редкое |
| Редактор тем: палитра, поиск ключей, импорт и экспорт | settings/sections/settings_chat.cpp:1182; window/themes/window_theme_editor.cpp:755 | — | нет | Весь редактор и окно создания темы (window/themes/window_theme_editor_box.cpp:716) | L | редкое |
| Публикация темы: название, ссылка, фон | window/themes/window_theme_editor_box.cpp:840 | — | нет | Сохранение темы в облако и ссылка t.me/addtheme | L | редкое |
| Ссылки на темы t.me/addtheme | core/local_url_handlers.cpp:1886 | — | нет | Такая ссылка попадает в «пока не поддерживаются» (telegram/deep.rs:100) | M | редкое |
| Темы отдельных чатов | ui/chat/choose_theme_controller.cpp:245 | chats/wall.rs:318; chats/wall.rs:353 | частично | Символы подарка на узоре темы подарка не рисуются (ui/chat/chat_theme.cpp:125-207); с настоящим клиентом не проверялось, только в примере | S | вид |
| Фон чатов из галереи Telegram | settings/sections/settings_chat.cpp:830; boxes/background_box.cpp:162 | settings/window/wallpapers.rs:180; settings/window/wallpapers.rs:477; выбор темы плиткой возвращает фон темы (settings/window/themes.rs:151); с настоящим клиентом не проверялось, только в примере | есть | – | – | вид |
| Свой фон из файла | settings/sections/settings_chat.cpp:838; boxes/background_box.cpp:175 | settings/window/wallpapers.rs:229; settings/window/wallpapers.rs:315; копия лежит в подпапке wallpapers рядом с настройками, лишние копии убираются при запуске только там (kit/backdrop.rs:242, 1039); с настоящим клиентом не проверялось, только в примере | есть | – | – | вид |
| Предпросмотр фона: размытие, затемнение, образцы сообщений | boxes/background_preview_box.cpp:344; boxes/background_preview_box.cpp:546 | settings/window/wallpapers.rs:570; settings/window/wallpapers.rs:694 | частично | Нет кнопки, которая показывает окно в другом виде, светлом или тёмном (background_preview_box.cpp:502-507), выбора «для меня и собеседника» у обоев чата (740-812; ставятся только для себя) и круга загрузки (913); «Поделиться» относится к ссылкам t.me/bg | S | вид |
| Замостить фон | settings/sections/settings_chat.cpp:1518 | settings/window/wallpapers.rs:390; kit/backdrop.rs:444 | есть | – | – | вид |
| Убрать или сбросить фон | boxes/background_box.cpp:185; boxes/background_box.cpp:305 | chats/wall.rs:343; settings/window/wallpapers.rs:360 | есть | – | – | вид |
| Ссылки на обои t.me/bg и «поделиться» | boxes/background_preview_box.cpp:499; boxes/background_preview_box.cpp:1156 | — | нет | searchBackground по ссылке и копирование ссылки | M | редкое |

## 8. Настройки чатов: сообщения и управление

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Отправка: Enter или Ctrl+Enter | settings/sections/settings_chat.cpp:891; settings/sections/settings_chat.cpp:1256 | settings/window/main_page.rs:302 | есть | – | – | повседневное |
| Отправлять без звука по умолчанию (колокольчик) | settings/sections/settings_silent_send.cpp:54 | — | нет | Выключатель; сейчас «без звука» только для одного сообщения (messages/later.rs) | S | редкое |
| Двойной клик: ответить или поставить реакцию | settings/sections/settings_chat.cpp:1298 | settings/window/main_page.rs:306 | есть | – | – | повседневное |
| Выбор быстрой реакции | boxes/reactions_settings_box.cpp:632 | settings/window/main_page.rs:309; messages/quick.rs:53 | частично | Выбор из 16 зашитых эмодзи (messages/quick.rs:20); нет полного списка реакций, кастомных эмодзи и превью на сообщении | S | повседневное |
| Кнопки ответа и реакции в углу сообщения | settings/sections/settings_chat.cpp:907; settings/sections/settings_chat.cpp:918 | реакция: settings/window/main_page.rs:428, messages/corner.rs:324, `corner_reaction_off` в layout.txt | частично | нет выключателя кнопки ответа: самой кнопки ответа в углу сообщения нет | S | вид |
| Адаптивная вёрстка для широких экранов | settings/sections/settings_chat.cpp:846 | settings/window/main_page.rs:423, ui/conversation.rs:164, `adaptive_wide_off` в layout.txt | есть | – | – | вид |
| Быстрое действие в списке чатов (свайп и средняя кнопка) | settings/sections/settings_chat.cpp:867; settings/sections/settings_chat.cpp:1703 | chats/quick.rs:362-450; settings/window/main_page.rs:342; app/layout.rs:55 | частично | Значки в строке и образце неподвижные | S | редкое |
| Свайп к следующему непрочитанному каналу | settings/sections/settings_chat.cpp:1450 | — | нет | Выключатель и сам жест | S | редкое |
| Настраиваемые горячие клавиши | settings/sections/settings_chat.cpp:958; settings/sections/settings_shortcuts.cpp:703 | settings/window/shortcuts.rs:180; app/keys.rs:574-609 | есть | – | – | вид |
| Справка по клавишам (легенда) | boxes/keys_legend.cpp:172; settings/sections/settings_main.cpp:610 | app/legend.rs:242; ui/frame.rs:264; settings/window/shortcuts.rs:186 | есть | – | – | вид |
| Режим сотрудника поддержки | settings/sections/settings_chat.cpp:991 | — | не применимо | Показывается только аккаунтам поддержки Telegram | – | редкое |

## 9. Стикеры и эмодзи

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Мои наборы: список, порядок, архив, удаление | settings/sections/settings_stickers.cpp:582; settings/sections/settings_sticker_packs.cpp:1289 | stickers/sets.rs:313; stickers/sets.rs:424 | частично | Порядок только пунктами «выше/ниже»; нет перетаскивания, выделения нескольких (эталон :1281), копирования ссылки (:1266), поиска по наборам (:947) | M | повседневное |
| Популярные наборы | settings/sections/settings_stickers.cpp:601 | stickers/sets.rs:148 | есть | – | – | редкое |
| Архив наборов | settings/sections/settings_stickers.cpp:611 | stickers/sets.rs:154 | есть | – | – | редкое |
| Созданные мной наборы: создать, дополнить, переименовать, удалить | settings/sections/settings_stickers.cpp:405 | stickers/sets.rs:347; stickers/sets.rs:439 | есть | – | – | редкое |
| Наборы кастомных эмодзи: установленные, популярные, архив | settings/sections/settings_stickers.cpp:617 | — | нет | Страница работает только с обычными стикерами (stickers/sets.rs:143) | M | платное |
| Подсказка стикеров по эмодзи: все, мои, никакие | settings/sections/settings_stickers.cpp:540 | — | нет | Выбор из трёх вариантов | S | повседневное |
| Зацикливать анимированные стикеры | settings/sections/settings_stickers.cpp:556 | — | нет | Выключатель | S | вид |
| Динамический порядок наборов | settings/sections/settings_stickers.cpp:569 | — | нет | Выключатель: использованный набор поднимается наверх | S | редкое |
| Крупные эмодзи | settings/sections/settings_stickers.cpp:726 | ui/pictures.rs:315 | частично | Всегда включены, выключателя нет | S | вид |
| Автозамена эмодзи (например, «:)» на картинку) | settings/sections/settings_stickers.cpp:738 | — | нет | Замена при наборе и выключатель | S | повседневное |
| Подсказки эмодзи при наборе | settings/sections/settings_stickers.cpp:750 | messages/hints.rs:53 | частично | Подсказки после «:» есть, выключателя нет | S | повседневное |
| Подсказки анимированных эмодзи | settings/sections/settings_stickers.cpp:762 | — | нет | Выключатель и сами подсказки кастомных эмодзи | S | платное |
| Очистить недавние стикеры | settings/sections/settings_sticker_packs.cpp:886 | chats/tidy.rs:224 | есть | – | – | редкое |

## 10. Папки с чатами

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Список папок: создать, изменить, удалить | settings/sections/settings_folders.cpp:607; settings/sections/settings_folders.cpp:495 | settings/window/main_page.rs:328; settings/window/main_page.rs:356 | есть | – | – | повседневное |
| Порядок папок перетаскиванием | settings/sections/settings_folders.cpp:198 | settings/window/main_page.rs:347 | частично | Порядок меняется только через меню правой кнопки | S | вид |
| Рекомендованные папки | settings/sections/settings_folders.cpp:873 | settings/window/main_page.rs:373 | есть | – | – | редкое |
| Метки папок в списке чатов | settings/sections/settings_folders.cpp:1092 | settings/window/main_page.rs:368 | есть | – | – | платное |
| Расположение вкладок папок: слева или сверху | settings/sections/settings_folders.cpp:1156 | — | нет | Папки всегда столбцом слева | M | вид |
| Вид вкладок: текст, значки или оба | settings/sections/settings_folders.cpp:1194 | — | нет | Выбор из четырёх видов | S | вид |

## 11. Данные и память, соединение

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Прокси: список, добавить SOCKS5, HTTP, MTProto, включить, удалить, проверка | boxes/connection_box.cpp:1296; boxes/connection_box.cpp:2044; boxes/connection_box.cpp:1016 | settings/proxies.rs:125; settings/proxies.rs:235; settings/proxies.rs:275 | есть | – | – | повседневное |
| Состояние соединения в строке «Тип соединения» | settings/sections/settings_advanced.cpp:123 | settings/window/storage.rs:150 | частично | Строка «Прокси» без текста «подключение…, через прокси» | S | повседневное |
| Прокси: изменить существующий | boxes/connection_box.cpp:1213; boxes/connection_box.cpp:1873 | — | нет | Правка сервера и ключа без удаления | S | редкое |
| Прокси: поделиться ссылкой и QR, добавить из буфера, удалить все | boxes/connection_box.cpp:1227; boxes/connection_box.cpp:1328 | — | нет | Меню записи, QR-окно (:262), разбор буфера | M | редкое |
| Прокси по ссылке tg://proxy и tg://socks | core/local_url_handlers.cpp:1906 | telegram/requests.rs:708; settings/proxies.rs:219 | есть | – | – | редкое |
| Пробовать IPv6 | boxes/connection_box.cpp:1366 | — | нет | Выключатель (опция prefer_ipv6) | S | редкое |
| Использовать системные настройки прокси | boxes/connection_box.cpp:1384 | — | нет | Чтение прокси Windows | M | редкое |
| Автопереключение между прокси | boxes/connection_box.cpp:1398 | — | нет | Выключатель и срок ожидания | M | редкое |
| Путь сохранения: по умолчанию, временная или своя папка | settings/sections/settings_advanced.cpp:155; boxes/download_path_box.cpp:33 | — | нет | Настройки пути нет вовсе | M | повседневное |
| Спрашивать путь для каждого файла | settings/sections/settings_advanced.cpp:192 | media/save.rs:68 | частично | Путь спрашивается всегда; нельзя выключить и сохранять сразу в папку | S | повседневное |
| Память: размер загруженного и «очистить всё» | settings/sections/settings_local_storage.cpp:1478; settings/sections/settings_local_storage.cpp:1673 | settings/window/storage.rs:99; settings/window/storage.rs:51 | частично | Нет разбивки по видам (эталон :181–198), очистки выбранного (:1674), диаграммы диска (:1076) | M | повседневное |
| Лимиты кэша: общий размер, медиа, срок хранения | settings/sections/settings_local_storage.cpp:2057; settings/sections/settings_local_storage.cpp:2085 | — | нет | Три ползунка и фоновая очистка (optimizeStorage с size и ttl) | M | редкое |
| Загрузки: список скачанных файлов | settings/sections/settings_advanced.cpp:179 | media/downloads.rs:171; settings/window/storage.rs:136 | есть | – | – | повседневное |
| Автозагрузка медиа | settings/sections/settings_advanced.cpp:222; boxes/auto_download_box.cpp:229 | settings/window/storage.rs:108 | частично | Три общих выключателя (фото, GIF и кружки, голосовые); нет деления на личные, группы и каналы (эталон settings_advanced.cpp:285–297), файлов и видео с порогом размера (auto_download_box.cpp:153), автопроигрывания (:242) | M | повседневное |
| Статистика трафика | settings/sections/settings_local_storage.cpp:1076 | — | не применимо | В эталоне такой функции нет (в lang.strings нет ключей), есть только диаграмма места на диске | – | редкое |

## 12. Система, окно, производительность, обновления

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Заголовок окна: имя чата, значок, аккаунт, счётчик | settings/sections/settings_advanced.cpp:352; settings/sections/settings_advanced.cpp:393 | — | нет | Заголовок всегда «Rustgram» (main.rs:98), полоса сверху пустая (ui/frame.rs:402) | M | вид |
| Системная рамка окна вместо своей | settings/sections/settings_advanced.cpp:412 | — | нет | Выключатель | S | вид |
| При закрытии окна: в фоне, на панель задач или выход | settings/sections/settings_advanced.cpp:449 | app/tray.rs:477; app/tray.rs:414 | частично | Два варианта (в трей или выход); нет «свернуть на панель задач» (эталон :683) | S | повседневное |
| Показывать значок в трее и на панели задач | settings/sections/settings_advanced.cpp:518; settings/sections/settings_advanced.cpp:531 | app/tray.rs:346 | частично | Значок в трее есть всегда, обоих выключателей нет | S | редкое |
| Монохромный значок в трее | settings/sections/settings_advanced.cpp:540 | — | нет | Второй набор значков и выключатель | S | вид |
| Счётчик непрочитанного на значке трея и панели задач | platform/win/main_window_win.cpp:592 | app/tray.rs:104; app/tray.rs:100 | частично | В трее значок с отметкой и число только в подсказке; на панели задач значка-счётчика нет (эталон :652) | M | повседневное |
| Меню значка в трее | tray.cpp:89 | app/tray.rs:143 | есть | – | – | повседневное |
| Запускать вместе с Windows | settings/sections/settings_advanced.cpp:713 | app/tray.rs:461; app/tray.rs:317 | есть | – | – | повседневное |
| Запускать свёрнутым | settings/sections/settings_advanced.cpp:720 | app/tray.rs:466 | есть | – | – | повседневное |
| Восстанавливать открытые окна | settings/sections/settings_advanced.cpp:784 | — | нет | Отдельных окон чатов нет, восстанавливается только место главного окна (app/layout.rs:244) | S | редкое |
| Пункт «Отправить» в проводнике Windows | settings/sections/settings_advanced.cpp:807 | — | нет | Ярлык в папке SendTo и приём файлов из командной строки | S | редкое |
| Пункты только для macOS и Linux | settings/sections/settings_advanced.cpp:604; settings/sections/settings_advanced.cpp:643 | — | не применимо | Предупреждение перед выходом, круглый значок, системные замены текста собраны под Q_OS_MACOS | – | редкое |
| Энергосбережение: что анимировать | settings/settings_power_saving.cpp:146; settings/sections/settings_main.cpp:448 | settings/window/main_page.rs:314; kit/anim.rs:41 | частично | Один выключатель «Анимации интерфейса»; нет отдельных флагов для стикеров, эмодзи, спойлеров, эффектов, звонков (эталон :146–181) | M | вид |
| Экономить при низком заряде батареи | settings/settings_power_saving.cpp:77 | — | нет | Слежение за режимом экономии Windows | S | редкое |
| Аппаратное декодирование видео | settings/sections/settings_advanced.cpp:952 | — | нет | Выключателя нет; видео декодирует Media Foundation (media/video.rs) | S | редкое |
| Графический бэкенд ANGLE и OpenGL для медиа | settings/sections/settings_advanced.cpp:853; settings/sections/settings_advanced.cpp:904 | — | не применимо | Настройки Qt; GPUI рисует через свой бэкенд DirectX | – | редкое |
| Проверка орфографии | settings/sections/settings_advanced.cpp:997; boxes/dictionaries_manager.cpp:430 | — | нет | Системный спеллчекер Windows (ISpellChecker), подчёркивание в поле ввода (kit/input.rs) и замены в меню. Внутренности эталона в подмодуле lib_spellcheck (не скачан) | L | повседневное |
| Автообновление, проверка обновлений, бета-версии | settings/sections/settings_advanced.cpp:1177; settings/sections/settings_advanced.cpp:1229 | — | нет | Обновление только вручную через install.ps1; нужны проверка версии, загрузка и замена файла | L | повседневное |
| Окно «О программе» | boxes/about_box.cpp:40; window/window_main_menu.cpp:403 | settings/window/main_page.rs:213 | частично | Только строка версии; нет окна со ссылками и копирования версии | S | редкое |
| Экспорт данных Telegram | settings/sections/settings_advanced.cpp:1312; export/view/export_view_panel_controller.cpp:412 | chats/export.rs:410 | частично | Есть экспорт одного чата в HTML; нет экспорта аккаунта целиком (контакты, сеансы, все чаты), формата JSON, выбора видов данных | L | редкое |
| Экспериментальные настройки | settings/sections/settings_advanced.cpp:1326; settings/settings_experimental.cpp:409 | — | нет | Страница со скрытыми переключателями | M | редкое |
| Режим для экранного диктора | settings/sections/settings_advanced.cpp:1344 | — | нет | Доступность для программ чтения с экрана | L | редкое |
| Служебные коды в настройках (debugmode, viewlogs, loadlang) | settings/settings_codes.cpp:76 | — | нет | Набор слова на странице настроек; в Rustgram вместо этого переменные окружения (README) | S | редкое |

## 13. Звук и камера

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Выбор динамика | settings/sections/settings_calls.cpp:178 | calls/call.rs:524; calls/call.rs:414 | есть | – | – | повседневное |
| Выбор микрофона | settings/sections/settings_calls.cpp:216 | calls/call.rs:522 | есть | – | – | повседневное |
| Индикатор уровня микрофона | settings/sections/settings_calls.cpp:122 | — | нет | Полоска уровня при открытых настройках | M | редкое |
| Выбор камеры | settings/sections/settings_calls.cpp:366 | calls/call.rs:525 | есть | – | – | повседневное |
| Предпросмотр камеры в настройках | settings/sections/settings_calls.cpp:777 | — | нет | Живая картинка выбранной камеры | M | редкое |
| Отдельные устройства для звонков | settings/sections/settings_calls.cpp:244; settings/sections/settings_calls.cpp:327 | calls/call.rs:551 | частично | Одни и те же устройства для звонков и голосовых; нет выключателя «те же устройства» и второго набора | S | редкое |
| Открыть системные настройки звука | settings/sections/settings_calls.cpp:436 | — | нет | Кнопка, открывающая настройки звука Windows | S | редкое |
| Расшифровка и диктовка: модели на устройстве, языки | settings/sections/settings_calls.cpp:389; settings/sections/settings_dictation.cpp:193 | — | нет | Локальные модели речи; в Rustgram есть только облачная расшифровка голосовых (media/speech.rs) | L | редкое |

## 14. Язык и перевод

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Выбор языка интерфейса | settings/sections/settings_main.cpp:460; boxes/language_box.cpp:1485 | — | нет | Строки зашиты в код по-русски; нужны таблица строк, облачные языковые пакеты (getLanguagePackStrings; в эталоне lang/lang_cloud_manager.cpp:601), формы множественного числа, список с поиском | L | повседневное |
| Ссылки на язык tg://setlanguage и «поделиться» | core/local_url_handlers.cpp:1894; lang/lang_cloud_manager.cpp:75 | — | нет | Окно «сменить язык?» по ссылке; имеет смысл после выбора языка | S | редкое |
| Свой языковой файл | boxes/language_box.cpp:284; settings/settings_codes.cpp:92 | — | нет | Загрузка файла .strings | M | редкое |
| Предложение перейти на язык системы на экране входа | intro/intro_widget.cpp:293 | — | нет | Ссылка «Продолжить на русском» | S | редкое |
| Перевод: показывать кнопку «Перевести» | boxes/language_box.cpp:1580 | messages/translate.rs:19 | частично | Пункт показывается для любого нерусского текста, выключателя нет | S | повседневное |
| Перевод: выбор языка, на который переводить | boxes/translate_box.cpp:437 | — | нет | Язык зашит: «ru» (messages/translate.rs:8) | S | повседневное |
| Перевод чатов целиком | boxes/language_box.cpp:1632 | — | нет | Полоса перевода над чатом и выключатель (Premium) | M | платное |
| Список языков «не переводить» | boxes/language_box.cpp:1675 | — | нет | Выбор языков, для которых перевод не предлагается | S | редкое |

## 15. Справка и прочее

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| FAQ и «Возможности Telegram» | settings/sections/settings_main.cpp:593; settings/sections/settings_main.cpp:627 | — | нет | Две строки, открывающие страницу FAQ и канал с советами | S | редкое |
| Задать вопрос поддержке | settings/sections/settings_main.cpp:635; settings/sections/settings_main.cpp:1227 | — | нет | Окно-предупреждение и чат с поддержкой (getSupportUser) | S | редкое |
| Telegram Passport | passport/passport_panel.cpp:27; core/local_url_handlers.cpp:708 | — | нет | Вся подсистема: формы документов, сканы, шифрование паролем, отправка сервису | L | редкое |
| Настройки ленты «Новости» | settings/sections/settings_news.cpp:197 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет ленты новостей; эталон: feed.getSettings (api/api_news_settings.cpp:118) | – | редкое |

## Сомнения

- **Масштаб интерфейса** поставлен «нет», хотя в Rustgram есть размер текста сообщений 12–20 (settings/window/main_page.rs:298). Это другая функция: значки, отступы и остальной текст не меняются. Можно считать и «частично».
- **Номер телефона** поставлен «есть»: в эталоне смены номера нет вообще (settings_information.cpp:609 показывает только сообщение), Rustgram умеет больше эталона.
- **День рождения** поставлен «частично» из-за ввода строкой вместо выбора колёсами. По действию (задать, убрать) функция полная.
- **Включение облачного пароля** поставлено «есть», хотя это одна форма вместо мастера из четырёх шагов.
- **Голоса в опросах, вариант «Близкие друзья», лента «Новости»** поставлены «не применимо», потому что этого нет в TDLib 1.8.61 (проверено по tl/api.tl). Это ограничение версии библиотеки, а не Windows: после обновления TDLib статус станет «нет».
- **Статистика трафика**: в эталоне её нет (поиск по lang.strings пуст), поэтому «не применимо». В списке ожидаемых пробелов она была.
- **Аппаратное декодирование видео** поставлено «нет» (S). Возможно, верно «не применимо»: я не проверял, включает ли Media Foundation в Rustgram ускорение сам.
- **Восстанавливать открытые окна** зависит от отдельных окон чатов, которых в Rustgram нет. Объём S верен только после них.
- **Кнопки ответа и реакции в углу сообщения, адаптивная вёрстка, свайп к следующему каналу**: проверено только отсутствие выключателей в настройках. Рисует ли Rustgram сами элементы, должен знать агент области сообщений.
- **Счётчик на панели задач, значок в трее, заголовок окна, темы отдельных чатов, наборы стикеров**: могут пересекаться с областями других агентов.
- **Незавершённые попытки входа**: вывод «нет пометки» сделан по коду списка (settings/window/privacy.rs:606–680), на живом аккаунте не проверено.
- **Чёрный список**: что заблокированные каналы-отправители пропадают, видно по фильтру (settings/window/privacy.rs:70–73). Сколько таких записей встречается на практике, не знаю.
- **Границы масштаба и поведение ползунков эталона** лежат в lib_ui (не скачан). Числа 100–300 % приведены по памяти.
- **Лимит аккаунтов**: в Rustgram 5 (app/accounts.rs:20), в эталоне 3 и 6 с Premium (main/main_domain.h:39–40). Отмечено «есть» с пометкой.
