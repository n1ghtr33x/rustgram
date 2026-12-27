# Группы, каналы, боты, платежи, подарки, звёзды, Premium, Business

Сверка только по исходникам: Rustgram (worktree parity-dd0b88, `src/`) против Telegram Desktop (коммит ee5819bf, `Telegram/SourceFiles`). Ничего не собиралось и не запускалось. Пройдены: `info/*` (профиль, участники, общие группы, похожие, подарки, статистика, бусты, доходы, партнёрские программы, сообщества), `boxes/peers/*`, `boxes/gift_*`, `boxes/star_gift_*`, `boxes/premium_*`, `boxes/send_credits_box`, `payments/*`, `settings/sections/settings_premium|credits|business`, `settings/business/*`, `inline_bots/*`, `ui/chat/attach/attach_bot_webview.cpp`, `api/api_bot.cpp`, `history/admin_log/*`, `statistics/*`, `passport/*`, рекламные сообщения, предложенные посты. Перечень функций брался по ключам `lng_*`, встреченным в этих файлах; ссылка на эталон указывает на первую строку с ключом или на функцию. В Rustgram прочитаны целиком `src/groups`, `src/people/profile.rs`, `src/bots/pay.rs`, `src/bots/webapp.rs`, `src/telegram/td/people.rs`, остальное в `src/people`, `src/bots`, `src/telegram/requests.rs` по оглавлению и выборочно; «нет» ставилось после поиска по вызовам `functions::*` (полный список из 411 вызовов), по русским и английским словам и по карте файлов.

Не проверено: как всё это выглядит и ведёт себя вживую (точность размеров, анимации); содержимое подмодулей `lib_ui`, `lib_webview` (пустые); раздел кошелька (`wallet/`, 76 тыс. строк) и HTML-виджеты (`tgw/`) пройдены только по оглавлению. Эталон новее привычного Telegram Desktop: в нём есть сообщества, метки участников, приветственные сообщения групп, создание ботов, кошелёк и HTML-виджеты, которых нет в схеме TDLib 1.8.61 (`tdlib-rs-1.4.0/tl/api.tl`). Такие строки помечены «нет в TDLib 1.8.61» и вынесены в «Сомнения».

## Профиль: шапка и поля

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Шапка профиля: фото, имя, статус «в сети», значки после имени | info/profile/info_profile_top_bar.cpp:455, info/profile/info_profile_badge.cpp:89 | people/profile.rs:361, kit/badges.rs:24 | частично | нет значка верификации ботом (info/profile/info_profile_badge.cpp:91) и значка «личные сообщения» (info/profile/info_profile_badge.cpp:102), нажатия на значок, узора из эмодзи за фото, сжатия шапки при прокрутке, копирования имени (info/profile/info_profile_top_bar.cpp:530) | M | вид |
| Кнопки шапки: сообщение, звук, звонок, ещё | info/profile/info_profile_top_bar.cpp:1156, 1174, 1222, 1346 | people/profile.rs:463 | частично | нет кнопок «Вступить» (1191), «Обсудить» (1362), «Видеочат/Трансляция» (1440), «Подарок» (1459), «Пожаловаться» (1480), «Покинуть» (1495), «Управление» (1112) | S | вид |
| Просмотр фото профиля, листание всех фото | info/profile/info_profile_top_bar.cpp:1756 | people/profile.rs:424, telegram/td/people.rs:191 | частично | только первые 50 фото, нет видео-аватара и подписи «публичное фото/фото от вас» (boxes/peers/prepare_short_info_box.cpp:368) | S | повседневное |
| Телефон, копирование по клику | info/profile/info_profile_actions.cpp:1694 | people/profile.rs:239, people/profile.rs:542 | есть | – | – | повседневное |
| Имя пользователя: копирование, QR-код | info/profile/info_profile_actions.cpp:1728, info/profile/info_profile_qr_link.cpp:221 | people/profile.rs:243, people/profile.rs:549 | частично | показано одно имя (список имён: info/profile/info_profile_actions.cpp:170), QR простой картинкой без тем и эмодзи (info/profile/info_profile_qr_emoji.cpp:620, info/profile/info_profile_share_theme.cpp:30) | S | вид |
| Ссылка t.me группы или канала | info/profile/info_profile_actions.cpp:1843 | telegram/td/people.rs:140 | частично | у ссылки нет QR и «Поделиться» (info/profile/info_profile_actions.cpp:1648, 1761): кнопка QR рисуется только для строк с `@` (people/profile.rs:524) | S | повседневное |
| «О себе» и описание чата | info/profile/info_profile_actions.cpp:1719 | telegram/td/people.rs:143, telegram/td/people.rs:165 | частично | ссылки, упоминания и хештеги в тексте не нажимаются, нет перевода описания (info/profile/info_profile_actions.cpp:1531) | S | повседневное |
| День рождения в профиле | info/profile/info_profile_actions.cpp:981, info/profile/info_profile_values.cpp:778 | telegram/td/people.rs:168 | частично | нет возраста и «сегодня» (info/profile/info_profile_values.cpp:832), эффекта в день рождения (info/profile/info_profile_birthday_effect.cpp:1) | S | вид |
| Личный канал в профиле | info/profile/info_profile_actions.cpp:1919 | people/profile.rs:142, telegram/td/people.rs:171 | частично | только название: нет превью последней записи и числа подписчиков (info/profile/info_profile_actions.cpp:1948) | S | повседневное |
| Часы работы компании в профиле | info/profile/info_profile_actions.cpp:592 | groups/boosts.rs:47, groups/boosts.rs:89 | частично | нет разворачивания по дням, переключения «моё время / местное» (674), «откроется через…» (354) | S | платное |
| Адрес компании в профиле | info/profile/info_profile_actions.cpp:1816 | groups/boosts.rs:91 | частично | только текст: нет карты и открытия точки | S | платное |
| Заметка о контакте | info/profile/info_profile_actions.cpp:843 | telegram/td/people.rs:181, settings/account.rs:514 | есть | – | – | повседневное |
| Кнопка «Добавить в контакты» | info/profile/info_profile_actions.cpp:2368 | people/profile.rs:598 | есть | – | – | повседневное |
| Поделиться контактом | info/profile/info_profile_actions.cpp:2992 | people/profile.rs:639 | есть | – | – | повседневное |
| Изменить контакт: имя, заметка, фото | info/profile/info_profile_actions.cpp:3002, boxes/peers/edit_contact_box.cpp:284 | kit/boxes.rs:301, messages/quick.rs:191 | частично | у уже добавленного контакта имя не сменить: в меню только «Удалить контакт» (people/profile.rs:772); заметка и фото в отдельных окнах | S | повседневное |
| Предложить фото и день рождения контакту | boxes/peers/edit_contact_box.cpp:578, boxes/peers/edit_contact_box.cpp:623 | people/names.rs:114, settings/account.rs:409 | есть | – | – | редкое |
| Удалить контакт | info/profile/info_profile_actions.cpp:3018 | people/profile.rs:774, telegram/td/people.rs:75 | есть | – | – | повседневное |
| Заблокировать и разблокировать | info/profile/info_profile_actions.cpp:3159 | people/profile.rs:629, telegram/td/people.rs:20 | частично | для ботов нет «Остановить/Перезапустить» (3170, 3175), при блокировке нет галочек «пожаловаться» и «удалить переписку» (window/window_peer_menu.cpp:2727) | S | повседневное |
| Пожаловаться из профиля | info/profile/info_profile_actions.cpp:3144 | — | нет | жалоба есть только из меню сообщения (messages/about.rs:182) | S | редкое |
| Вступить в канал и покинуть его из профиля | info/profile/info_profile_actions.cpp:3213, 3226 | — | нет | есть только в меню чата (chats/chat_menu.rs:284) и внизу чата (ui/conversation.rs:76) | S | повседневное |
| Меню «Ещё» в профиле | window/window_peer_menu.cpp:913, 1124, 1244, 1334, 1374 | people/profile.rs:740 | частично | в меню только копирование ID и ссылки, контакт, секретный чат, блокировка; нет очистки и удаления, экспорта, добавления участников, управления, статистики, голосов, подарка | M | повседневное |
| Общие группы | info/profile/info_profile_shared_media_classic.cpp:50, info/common_groups/info_common_groups_inner_widget.cpp:93 | people/profile.rs:850, telegram/td/people.rs:184 | частично | первые 100, без дозагрузки | S | повседневное |
| Общие медиа по видам | info/media/info_media_buttons.cpp:104 | people/profile.rs:58, people/profile.rs:841, telegram/td/people.rs:287 | частично | нет раздела опросов (info/media/info_media_buttons.cpp:112), поиска, выделения с пересылкой и удалением (info/profile/info_profile_top_bar.cpp:2556), масштаба сетки и календаря (info/media/info_media_widget.cpp:172), разбивки по месяцам; дозагрузка кнопкой «Показать ещё» | M | повседневное |
| Похожие каналы и похожие боты | info/profile/info_profile_shared_media_classic.cpp:72, info/similar_peers/info_similar_peers_widget.cpp:98 | people/profile.rs:675, messages/about.rs:358 | частично | нет похожих ботов (info/profile/info_profile_shared_media_classic.cpp:73), блока «похожие» после подписки (history/view/media/history_view_similar_channels.cpp:598), пометки лимита без Premium (info/similar_peers/info_similar_peers_widget.cpp:169) | S | редкое |
| Строка «N подарков» в профиле | info/profile/info_profile_shared_media_classic.cpp:145 | people/profile.rs:586 | частично | строка не нажимается, список подарков не открывается (см. раздел «Подарки») | S | платное |
| Музыка в профиле | info/saved/info_saved_music_widget.cpp:338, info/profile/info_profile_music_button.cpp:1 | people/tunes_shown.rs:48, people/profile.rs:989 | частично | нет кнопки-плеера с первой песней в шапке профиля | S | редкое |
| Список участников группы в профиле | info/profile/info_profile_members.cpp:145, info/profile/info_profile_members_controllers.cpp:48 | people/profile.rs:689, telegram/td/people.rs:203 | частично | только первые 200 без дозагрузки, нет поиска (info/profile/info_profile_members.cpp:164), подписи у ботов «видит сообщения» (info/profile/info_profile_members_controllers.cpp:245) | M | повседневное |
| Меню участника: профиль, админ, ограничить, удалить | boxes/peers/edit_participants_box.cpp:2051 | groups/manage/members.rs:85 | есть | – | – | повседневное |
| Кнопка «Добавить участников» в профиле | info/profile/info_profile_members.cpp:157 | people/profile.rs:695 | есть | – | – | повседневное |
| Список тем форума в профиле | info/profile/info_profile_actions.cpp:2775 | — | нет | темы показаны только в колонке чатов | S | редкое |
| Профиль бота: «Открыть приложение» | info/profile/info_profile_actions.cpp:2264 | — | нет | запуск главного приложения есть только по ссылке (bots/webapp.rs:552) | S | повседневное |
| Профиль бота: «Помощь», «Настройки», «Политика» | info/profile/info_profile_actions.cpp:3052 | — | нет | – | S | редкое |
| Профиль бота: выданные разрешения | info/profile/info_profile_actions.cpp:2330 | — | нет | – | S | редкое |
| Профиль бота: «Добавить в группу или канал» | info/profile/info_profile_values.cpp:402, boxes/peers/add_bot_to_chat_box.cpp:106 | — | нет | нет выбора чата и запроса прав админа для бота | M | повседневное |
| Профиль бота: превью-медиа (карусель) | info/profile/info_profile_bot_media_previews.cpp:233 | — | нет | – | M | редкое |
| Предупреждение «неофициальный» и описание верификации | info/profile/info_profile_inner_widget.cpp:94, info/profile/info_profile_actions.cpp:2391 | — | нет | – | S | редкое |
| Рейтинг (уровень) звёзд в профиле | ui/controls/stars_rating.cpp:199 | — | нет | – | S | платное |
| Короткая карточка профиля | boxes/peers/peer_short_info_box.cpp:708 | — | нет | – | M | вид |
| «Мой профиль»: кнопки правки в шапке | info/profile/info_profile_top_bar_my_profile.cpp:44 | people/profile.rs:1175 | частично | открывается обычный профиль без кнопок «Изменить», «Фото», «История» | S | вид |
| Аватар из эмодзи (конструктор) | info/userpic/info_userpic_emoji_builder_widget.cpp:429 | — | нет | фото только из файла (settings/account.rs:409) | M | редкое |
| Коллекционное имя или номер: окно со сведениями | ui/boxes/collectible_info_box.cpp:180, core/local_url_handlers.cpp:2036 | — | нет | `getCollectibleItemInfo` не вызывается | S | редкое |
| Ссылка на сообщество в профиле | info/profile/info_profile_actions.cpp:2640 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет сообществ; эталон: makeCommunityLink (info/profile/info_profile_actions.cpp:2640) | – | редкое |

## Контакты, создание чатов, незнакомцы

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Список контактов с поиском | boxes/contacts_box.cpp:412, boxes/peer_list_controllers.cpp:707 | people/contacts.rs:48, people/contacts.rs:127 | частично | нет переключения сортировки, выделения и удаления нескольких контактов (boxes/contacts_box.cpp:203, 322) | S | повседневное |
| Новый контакт по номеру телефона | boxes/add_contact_box.cpp:282 | people/contacts.rs:73 | есть | – | – | повседневное |
| Создание группы | boxes/add_contact_box.cpp:524, boxes/peers/add_participants_box.cpp:819 | groups/manage/pages.rs:92, groups/manage/mod.rs:817 | частично | нет фото при создании, автоудаления (boxes/add_contact_box.cpp:639); участники только из контактов и собеседников, без поиска по Telegram | S | повседневное |
| Создание канала | boxes/add_contact_box.cpp:990, boxes/add_contact_box.cpp:1008 | groups/manage/pages.rs:88, groups/manage/mod.rs:859 | частично | нет шага «публичный или частный» со ссылкой, фото, шага добавления подписчиков | M | повседневное |
| Добавление участников в существующий чат | boxes/peers/add_participants_box.cpp:889 | groups/manage/pages.rs:396, groups/manage/members.rs:49 | частично | нет поиска по всему Telegram, вопроса «показать историю» (979), окна «отправить ссылку тем, кого нельзя добавить» (459): только текст (groups/manage/members.rs:170) | M | повседневное |
| Полоса над чатом с незнакомцем | history/view/history_view_contact_status.cpp:319 | people/strangers.rs:29, people/strangers.rs:96 | частично | нет «Пожаловаться на спам» (367) и «Спам и выйти» (476), «Поделиться номером» (332), сведений о незнакомце (448), платы за сообщение (1567) | M | повседневное |
| Пояснение «вас приняли по заявке» | history/view/history_view_contact_status.cpp:1203 | — | нет | – | S | редкое |
| Вход по ссылке-приглашению: окно с названием и заявкой | api/api_chat_invite.cpp:457 | telegram/requests.rs:719, kit/boxes.rs:1011 | частично | нет фото, описания и аватарок участников; нет платной подписки (api/api_chat_invite.cpp:295) | S | повседневное |

## Управление группой и каналом

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Окно управления: название, описание, фото | boxes/peers/edit_peer_info_box.cpp:628, 857 | groups/manage/pages.rs:302, groups/manage/mod.rs:725 | есть | – | – | повседневное |
| Тип чата и публичная ссылка | boxes/peers/edit_peer_type_box.cpp:582 | groups/manage/pages.rs:112, groups/manage/mod.rs:753 | частично | нет выбора «частный/публичный» с показом постоянной ссылки, проверки ссылки при наборе (869), окна «слишком много публичных ссылок» (boxes/premium_limits_box.cpp:350) | M | повседневное |
| Несколько имён канала: включение и порядок | boxes/peers/edit_peer_usernames_list.cpp:262 | — | нет | для своего аккаунта есть (people/names.rs:50), для чатов нет | S | редкое |
| Запрет копирования и пересылки | boxes/peers/edit_peer_type_box.cpp:490 | groups/journal.rs:520, groups/journal.rs:556 | есть | – | – | редкое |
| Кто может писать и вступление по заявке | boxes/peers/edit_peer_type_box.cpp:425 | groups/journal.rs:514, groups/manage/pages.rs:361 | частично | переключатели разнесены и показываются по другим условиям: «по заявке» только у публичной группы; нет подтверждения с разбором накопившихся заявок (boxes/peers/edit_peer_type_box.cpp:388) | S | редкое |
| Обсуждение: привязать и отвязать группу | boxes/peers/edit_discussion_link_box.cpp:143 | groups/manage/pages.rs:268, chats/recent.rs:317 | частично | нет «Создать новую группу» (271) и предупреждений о публичности и истории (152) | S | редкое |
| Личные сообщения каналу: включение и цена | boxes/peers/edit_peer_info_box.cpp:1202 | groups/journal.rs:517, groups/journal.rs:563 | частично | цена всегда 0 звёзд (groups/journal.rs:564) | S | платное |
| Темы: включение и вид «вкладки или список» | boxes/peers/toggle_topics_box.cpp:61, boxes/peers/edit_peer_info_box.cpp:1246 | groups/manage/pages.rs:355, groups/manage/mod.rs:915 | частично | нет выбора вида тем (вкладки/список) | S | редкое |
| Создание и правка темы: название, значок | boxes/peers/edit_forum_topic_box.cpp:414 | groups/manage/pages.rs:217, groups/manage/mod.rs:931 | частично | значок: только 6 цветов, без выбора эмодзи; при правке значок не сменить | M | повседневное |
| Автоперевод записей канала | boxes/peers/edit_peer_info_box.cpp:1327 | — | нет | `toggleSupergroupHasAutomaticTranslation` не вызывается | S | платное |
| Подписи записей и «показывать профили авторов» | boxes/peers/edit_peer_info_box.cpp:1387 | groups/manage/pages.rs:367, groups/manage/mod.rs:901 | частично | второй флаг (профили авторов) всегда false (groups/manage/mod.rs:910) | S | редкое |
| История для новых участников | boxes/peers/edit_peer_history_visibility_box.cpp:57 | groups/journal.rs:505, groups/journal.rs:550 | есть | – | – | редкое |
| Реакции чата: все, выбранные, никакие | boxes/peers/edit_peer_reactions.cpp:720 | groups/journal.rs:574, groups/journal.rs:611 | частично | выбор только из 32 стандартных (нет своих эмодзи), нет ползунка «реакций на запись» (841), нет включения платных реакций (929) | M | повседневное |
| Разрешения участников | boxes/peers/edit_peer_permissions_box.cpp:81, 1204 | groups/manage/mod.rs:96, groups/manage/pages.rs:132 | частично | нет общего переключателя «Медиа» с вложенными (117), пояснений недоступных прав (1229); права «реакции» (96) и «метки» (103) отсутствуют в TDLib 1.8.61. Невозможная часть (нет в TDLib 1.8.61): права «реакции» и «метки»: в chatPermissions 14 полей, этих нет (api.tl:925); эталон: boxes/peers/edit_peer_permissions_box.cpp:96, 103 | S | повседневное |
| Медленный режим | boxes/peers/edit_peer_permissions_box.cpp:862 | groups/manage/mod.rs:136, groups/manage/mod.rs:887 | есть | – | – | редкое |
| Не ограничивать тех, кто отдал голоса | boxes/peers/edit_peer_permissions_box.cpp:1049 | — | нет | `setSupergroupUnrestrictBoostCount` не вызывается | S | редкое |
| Плата за сообщения в группе | boxes/peers/edit_peer_permissions_box.cpp:1275 | — | нет | `setChatPaidMessageStarCount` не вызывается | S | платное |
| Преобразование в вещательную группу | boxes/peers/edit_peer_permissions_box.cpp:1132 | — | нет | – | S | редкое |
| Список исключений (ограниченные участники) | boxes/peers/edit_peer_permissions_box.cpp:1166, boxes/peers/edit_participants_box.cpp:1493 | — | нет | ограничить можно (groups/manage/members.rs:116), но списка ограниченных нет | S | редкое |
| Список администраторов и добавление админа | boxes/peers/edit_peer_info_box.cpp:1726, boxes/peers/edit_participants_box.cpp:1487 | groups/manage/members.rs:112 | частично | отдельного списка нет: назначение только через меню участника в профиле; нельзя назначить не-участника (boxes/peers/add_participants_box.cpp:1476), нет «кем назначен» (boxes/peers/edit_participants_box.cpp:2587) | M | повседневное |
| Права администратора и должность | boxes/peers/edit_participant_box.cpp:460, boxes/peers/edit_peer_permissions_box.cpp:129 | groups/manage/mod.rs:113, groups/manage/pages.rs:165 | частично | нет прав на истории (boxes/peers/edit_peer_permissions_box.cpp:156) и на личные сообщения канала (boxes/peers/edit_peer_permissions_box.cpp:211), должность только в группах (groups/manage/pages.rs:194) | S | повседневное |
| Снять администратора | boxes/peers/edit_participant_box.cpp:709 | groups/manage/members.rs:130, groups/manage/sure.rs:202 | есть | – | – | редкое |
| Передача прав владельца | boxes/peers/channel_ownership_transfer.cpp:35 | groups/manage/members.rs:121, people/looks.rs:193 | есть | – | – | редкое |
| Ограничение участника: права и срок | boxes/peers/edit_participant_box.cpp:907 | groups/manage/pages.rs:132, groups/manage/mod.rs:799 | частично | нет своей даты окончания (1233); набор сроков другой (groups/manage/mod.rs:148) | S | редкое |
| Удаление участника с очисткой его сообщений | boxes/moderate_messages_box.cpp:853, boxes/peers/edit_participants_box.cpp:2306 | groups/manage/sure.rs:115, groups/manage/sure.rs:206 | частично | нет «Пожаловаться на спам» (boxes/moderate_messages_box.cpp:778), выбора «ограничить вместо удаления» в том же окне (boxes/moderate_messages_box.cpp:1306), действий сразу по нескольким авторам (boxes/moderate_messages_box.cpp:1314) | M | повседневное |
| Удалённые пользователи: список, вернуть | boxes/peers/edit_participants_box.cpp:1494, 2115 | groups/manage/pages.rs:196 | частично | первые 200, без поиска и без ручного добавления в список (1267) | S | редкое |
| Скрыть список участников | boxes/peers/edit_members_visible.cpp:55 | groups/journal.rs:508 | есть | – | – | редкое |
| Усиленная защита от спама | menu/menu_antispam_validator.cpp:70 | groups/journal.rs:511, groups/journal.rs:559 | частично | нет пометки «не спам» у удалённого антиспамом сообщения в журнале (`reportSupergroupAntiSpamFalsePositive`) | S | редкое |
| Набор стикеров группы | boxes/peers/edit_peer_info_box.cpp:906 | stickers/group_set.rs:58, groups/journal.rs:491 | есть | – | – | редкое |
| Набор эмодзи группы | boxes/peers/edit_peer_color_box.cpp:992 | — | нет | – | S | редкое |
| Оформление канала: цвет имени и профиля, эмодзи-статус, обои | boxes/peers/edit_peer_color_box.cpp:2399, 879, 1961 | — | нет | есть только для своего аккаунта (people/looks.rs:18, people/tints.rs:67) | M | платное |
| Удалить группу или канал | boxes/peers/edit_peer_info_box.cpp:1816, 3043 | groups/manage/pages.rs:374, groups/manage/sure.rs:230 | есть | – | – | редкое |
| Пригласительные ссылки: список | boxes/peers/edit_peer_invite_links.cpp:908 | groups/manage/pages.rs:459, groups/manage/mod.rs:537 | частично | только свои ссылки: нет ссылок других админов (949), первые 50 | S | повседневное |
| Создание и правка ссылки: срок, лимит, заявки, название | ui/boxes/edit_invite_link.cpp:99, 199, 247, 260 | groups/manage/joining.rs:48 | частично | нет названия ссылки (199), своей даты и своего числа (313, 323) | S | повседневное |
| Платная ссылка-подписка на канал | ui/boxes/edit_invite_link.cpp:186, boxes/peers/edit_peer_invite_link.cpp:594 | — | нет | `createChatSubscriptionInviteLink` не вызывается | M | платное |
| Ссылка: копировать, поделиться, QR | boxes/peers/edit_peer_invite_link.cpp:339, 366 | groups/manage/pages.rs:497 | частично | только копирование: нет «Поделиться» (370) и QR (374) | S | повседневное |
| Кто вступил по ссылке | boxes/peers/edit_peer_invite_link.cpp:736 | groups/manage/joining.rs:25 | частично | первые 100, нет списка подавших заявку по этой ссылке (507) | S | редкое |
| Отозвать, удалить ссылку, удалить все отозванные | boxes/peers/edit_peer_invite_link.cpp:383, boxes/peers/edit_peer_invite_links.cpp:1011 | groups/manage/sure.rs:255, chats/tidy.rs:170 | есть | – | – | редкое |
| Заявки на вступление: принять, отклонить, все сразу | boxes/peers/edit_peer_requests_box.cpp:250 | groups/manage/joining.rs:115, groups/manage/joining.rs:154 | частично | первые 100, без поиска | S | повседневное |
| Полоса заявок над чатом | history/view/history_view_requests_bar.cpp:1 | groups/manage/joining.rs:224 | частично | без аватарок заявителей | S | вид |
| Писать от имени канала или анонимно | ui/chat/choose_send_as.cpp:182 | groups/journal.rs:667, groups/journal.rs:724 | есть | – | – | редкое |
| Метки участников (теги, ранги) | boxes/peers/tag_info_box.cpp:431, boxes/peers/edit_participants_box.cpp:3012 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет метки участника: у chatMemberStatusMember только member_until_date (api.tl:2224), custom_title только у создателя и админа (api.tl:2213, 2220); эталон: messages.editChatParticipantRank (boxes/peers/edit_participants_box.cpp:307) | – | редкое |
| Приветственные сообщения группы | boxes/peers/edit_peer_info_box.cpp:1664 | — | невозможно | нет в TDLib 1.8.61: в TDLib есть только бизнес-приветствие (api.tl:776, 13543); эталон: ephemeral.getWelcomeMessages (data/components/welcome_messages.cpp:590) | – | редкое |
| Сообщества: создание, чаты, заявки, управление | boxes/peers/community_box.cpp:462, boxes/peers/manage_community_box.cpp:119, info/community_requests/info_community_requests_widget.cpp:882 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет сообществ; эталон: communities.create (api/api_communities.cpp:91) | – | редкое |

## Журнал действий

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Недавние действия: лента событий | history/admin_log/history_admin_log_inner.cpp:739, history/admin_log/history_admin_log_section.cpp:134 | groups/journal.rs:293, groups/journal.rs:381 | частично | события выводятся строками текста (groups/journal.rs:180), а не сообщениями с медиа и «было/стало»; редкие типы сведены к «меняет настройки» (groups/journal.rs:279) | L | редкое |
| Журнал: поиск по тексту | history/admin_log/history_admin_log_section.cpp:119 | groups/journal.rs:294 | есть | – | – | редкое |
| Журнал: отбор по видам событий и по админам | history/admin_log/history_admin_log_filter.cpp:29, history/admin_log/history_admin_log_inner.cpp:742 | — | нет | запрос идёт без отбора (groups/journal.rs:345) | M | редкое |
| Журнал: действия по событию (ограничить, удалить, вернуть) | history/admin_log/history_admin_log_inner.cpp:2598, 2759, 2863 | groups/journal.rs:432 | частично | клик только открывает профиль автора; нет меню события и копирования текста (2455) | M | редкое |
| Журнал: свёрнутые пачки удалённых сообщений | history/admin_log/history_admin_log_inner.cpp:1586 | — | нет | – | S | редкое |

## Статистика, голоса, доходы

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Статистика канала: обзор и графики | info/statistics/info_statistics_inner_widget.cpp:201, 339 | groups/stats.rs:327, groups/stats.rs:586 | частично | нет выбора отрезка времени под графиком и приближения в день (statistics/chart_widget.cpp:1322) | M | редкое |
| Статистика группы: обзор, графики, самые активные | info/statistics/info_statistics_inner_widget.cpp:254, 759 | groups/stats.rs:370, groups/stats.rs:656 | частично | нет списков «админы» (768) и «приглашавшие» (777), подробностей по участнику (info/statistics/info_statistics_list_controllers.cpp:256) | S | редкое |
| Статистика записи и «кто поделился» | info/statistics/info_statistics_widget.cpp:102, info/statistics/info_statistics_list_controllers.cpp:1445 | groups/stats.rs:881, groups/stats.rs:904 | есть | – | – | редкое |
| Статистика истории | info/statistics/info_statistics_widget.cpp:104 | — | нет | `getStoryStatistics` не вызывается | S | редкое |
| Последние записи со счётчиками | info/statistics/info_statistics_inner_widget.cpp:844 | groups/stats.rs:632 | есть | – | – | редкое |
| Экспорт статистики в файл | info/statistics/info_statistics_export.cpp:70, statistics/statistics_xlsx.cpp:1 | — | нет | – | M | редкое |
| Голоса: уровень, прогресс, отдать голос, ссылка | ui/boxes/boost_box.cpp:370, 455 | groups/boosts.rs:110, groups/boosts.rs:156 | частично | нет списка возможностей по уровням (180), окон «нужен Premium» и «уже отдан» (665, 706); голос с другого чата снимается молча (groups/boosts.rs:22) без окна выбора (boxes/peers/replace_boost_box.cpp:205) | M | платное |
| Раздел голосов для админа: обзор, список, ссылка | info/channel_statistics/boosts/info_boosts_inner_widget.cpp:71, 511 | — | нет | `getChatBoosts` не вызывается | M | платное |
| Создание розыгрыша | info/channel_statistics/boosts/create_giveaway_box.cpp:200 | — | нет | – | L | платное |
| Доходы канала: обзор, баланс, вывод, история | info/channel_statistics/earn/info_channel_earn_list.cpp:619, 824, 1020 | — | нет | `getChatRevenueStatistics` не вызывается | L | платное |
| Отключение рекламы в канале | info/channel_statistics/earn/info_channel_earn_list.cpp:1386 | — | нет | – | S | платное |
| Пункты меню «Статистика», «Голоса», «Доходы» | window/window_peer_menu.cpp:1374, 1384, 1391 | chats/chat_menu.rs:151, chats/chat_menu.rs:209 | частично | нет пункта «Доходы» | S | редкое |

## Жалобы

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Жалоба на сообщение по шагам | boxes/report_messages_box.cpp:144, api/api_report.cpp:82 | messages/about.rs:503 | есть | – | – | редкое |
| Жалоба на историю | api/api_report.cpp:82 | messages/about.rs:538, stories/story.rs:724 | есть | – | – | редкое |
| Жалоба на чат с выбором сообщений | window/window_peer_menu.cpp:1156 | — | нет | на просьбу выбрать сообщения показывается «Пожалуйтесь на конкретное сообщение» (messages/about.rs:570) | M | редкое |
| Жалоба на фото профиля | info/profile/info_profile_top_bar.cpp:1763 | — | нет | – | S | редкое |
| Жалоба на реакцию и удаление реакции админом | info/profile/info_profile_actions.cpp:2477 | — | нет | Невозможная часть (нет в TDLib 1.8.61): удаление чужой реакции: removeMessageReaction снимает только свою (api.tl:11614). Жалоба возможна: reportMessageReactions (api.tl:14351) | S | редкое |
| Жалоба на спам из полосы над чатом | history/view/history_view_contact_status.cpp:1127 | — | нет | – | S | повседневное |

## Боты

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Кнопки под сообщением всех видов | api/api_bot.cpp:331 | telegram/requests.rs:106, messages/interact.rs:136 | есть | – | – | повседневное |
| Ответ бота на нажатие: всплывающий текст, окно, ссылка | api/api_bot.cpp:126 | telegram/requests.rs:327, telegram/requests.rs:337 | есть | – | – | повседневное |
| Клавиатура бота под полем ввода | chat_helpers/bot_keyboard.cpp:360, api/api_bot.cpp:380 | telegram/requests.rs:132, messages/interact.rs:269 | частично | не учитываются подсказка для поля ввода (history/history_widget.cpp:8306), «постоянная» клавиатура и подгонка высоты (chat_helpers/bot_keyboard.cpp:364) | S | повседневное |
| Выбор людей или чата для бота | boxes/peers/choose_peer_box.cpp:628 | bots/asks.rs:100, bots/asks.rs:185 | частично | нет показа требуемых прав (173), создания новой группы или канала под запрос (516) | S | редкое |
| Отправка своего номера боту | api/api_bot.cpp:386 | messages/interact.rs:162 | есть | – | – | повседневное |
| Геопозиция по кнопке бота | api/api_bot.cpp:380 | messages/interact.rs:187 | есть | – | – | редкое |
| Подтверждение нажатия паролем | api/api_bot.cpp:212 | settings/account.rs:493 | есть | – | – | редкое |
| Команды бота: меню и подсказки после «/» | chat_helpers/field_autocomplete.cpp:418 | messages/interact.rs:323, messages/hints.rs:84 | частично | только в личном чате с ботом: в группах команды не подсказываются (telegram/requests.rs:498) | S | повседневное |
| Кнопка меню бота | history/view/controls/history_view_bot_menu_button.cpp:64 | ui/conversation.rs:521, bots/webapp.rs:518 | есть | – | – | повседневное |
| Кнопка «Начать» и start-параметр | history/history_widget.cpp:333 | telegram/requests.rs:556, ui/conversation.rs:92 | есть | – | – | повседневное |
| Описание бота в пустом чате | history/view/history_view_element.cpp:1228 | — | нет | полное описание и картинка `bot_info` не показываются | S | повседневное |
| Inline-режим: запрос, выдача, дозагрузка, отправка | inline_bots/inline_results_inner.cpp:231, inline_bots/inline_bot_result.cpp:1 | bots/inline.rs:144, bots/inline.rs:345 | частично | нет кнопки web app над выдачей (bots/inline.rs:228), запроса геопозиции; аудио, видео и файлы идут строками без проигрывания | M | повседневное |
| Inline: кнопка «перейти к боту» | inline_bots/inline_results_inner.cpp:137 | bots/inline.rs:224 | есть | – | – | редкое |
| Inline: недавние боты в подсказках | data/components/recent_inline_bots.cpp:1 | bots/inline.rs:325 | есть | – | – | редкое |
| Кнопка «выбрать чат и спросить бота» | api/api_bot.cpp:466 | bots/inline.rs:389 | частично | для «другого чата» нет окна выбора: показывается «Откройте чат, куда это отправить» (bots/inline.rs:407) | S | редкое |
| Мини-приложения: запуск из кнопки, меню, ссылки | inline_bots/bot_attach_web_view.cpp:1107 | bots/webapp.rs:223, bots/webapp.rs:530 | частично | нет запуска из профиля бота и из меню вложений | S | повседневное |
| Мини-приложения: подтверждение первого запуска | inline_bots/bot_attach_web_view.cpp:379 | bots/webapp.rs:223 | частично | доверие помнится до перезапуска (ui/mod.rs:295); нет ссылки на условия (400) | S | повседневное |
| Web App API: кнопки, тема, закрытие, ссылки, счёт, телефон, данные | ui/chat/attach/attach_bot_webview.cpp:2422 | bots/webapp.rs:395 | частично | отказом или молчанием отвечают: кнопка настроек (2434), viewport (2438), полный экран (2444), окно popup (2496), буфер обмена (2510), цвета шапки и низа (2512), switch inline (2426), история (2500), выбор чата (2520), хранилища (2526) | L | повседневное |
| Web App: датчики, биометрия, геопозиция, домашний экран, QR | ui/chat/attach/attach_bot_webview.cpp:2462, 3095 | bots/webapp.rs:150 | есть | – | – | редкое |
| Web App: запрос права писать пользователю | ui/chat/attach/attach_bot_webview.cpp:3130 | bots/webapp.rs:147 | нет | всегда отвечает «cancelled» | S | редкое |
| Web App: подготовленное сообщение | inline_bots/inline_bot_confirm_prepared.cpp:185 | bots/webapp.rs:161 | нет | всегда отказ | S | редкое |
| Web App: скачивание файла по запросу | inline_bots/inline_bot_downloads.cpp:431 | bots/webapp.rs:162 | нет | всегда отказ | S | редкое |
| Web App: установка эмодзи-статуса | inline_bots/bot_attach_web_view.cpp:608 | bots/webapp.rs:157 | нет | всегда отказ | S | редкое |
| Web App: камера, микрофон, геопозиция страницы | ui/chat/attach/attach_bot_webview.cpp:3241 | bots/webview.rs:356 | нет | любое разрешение отклоняется без вопроса | S | редкое |
| Меню окна мини-приложения | ui/chat/attach/attach_bot_webview.cpp:690 | — | нет | нет «Перезагрузить», «Настройки», «Условия», «Пожаловаться» | S | вид |
| Боты в меню вложений и боковом меню | inline_bots/bot_attach_web_view.cpp:3017, 3137 | — | нет | `getAttachmentMenuBot` не вызывается | M | редкое |
| Игры: карточка, запуск, счёт | history/view/media/history_view_game.cpp:144, history/history_item.cpp:8780 | bots/webapp.rs:183, telegram/events.rs:168 | частично | нет «поделиться счётом» из игры (ui/chat/attach/attach_bot_webview.cpp:248) | S | редкое |
| Вход на сайт через кнопку бота | boxes/url_auth_box.cpp:440, boxes/url_auth_box_content.cpp:391 | messages/quick.rs:92, messages/quick.rs:167 | частично | нет запроса номера телефона (boxes/url_auth_box.cpp:725), входа по ссылке oauth (core/local_url_handlers.cpp:1994) | S | редкое |
| Добавить бота в чат с правами админа | boxes/peers/add_bot_to_chat_box.cpp:106, boxes/peers/edit_participant_box.cpp:461 | — | нет | – | M | повседневное |
| Настройка своих ботов: имя, описание, команды, ссылки | boxes/peers/edit_peer_info_box.cpp:2199, boxes/peers/edit_bot_info_box_content.cpp:42 | — | нет | `setBotName`, `setBotInfoDescription`, `setCommands` не вызываются | M | редкое |
| Переводы описания бота: языки, импорт, экспорт | boxes/peers/bot_info_transfer.cpp:32, boxes/peers/translate_bot_info_box.cpp:90 | — | нет | – | L | редкое |
| Верификация чатов ботом | boxes/peers/verify_peers_box.cpp:297 | — | нет | – | M | редкое |
| Баланс и доходы своего бота | info/bot/earn/info_bot_earn_list.cpp:152, boxes/peers/edit_peer_info_box.cpp:2125 | — | нет | – | M | платное |
| Чат-бот компании в чате: полоса «пауза/убрать» | history/view/history_view_contact_status.cpp:1318 | — | нет | – | S | платное |
| Создание бота в клиенте | boxes/peers/create_managed_bot_box.cpp:135 | — | невозможно | нет в TDLib 1.8.61: в TDLib есть только список своих ботов getOwnedBots (api.tl:13458); эталон: bots.createBot (boxes/peers/create_managed_bot_box.cpp:409) | – | редкое |
| HTML-виджеты ботов в сообщениях | history/view/media/history_view_html_widget.h:36, info/profile/info_profile_bot_widget_page.cpp:540 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет виджетов (в api.tl нет widget); эталон: messages.getBotWidgetQueryAnswer (tgw/tgw_bridge.cpp:152) | – | редкое |

## Платежи

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Сообщение-счёт: товар, цена, кнопка оплаты | history/view/media/history_view_invoice.cpp:74 | telegram/td/content.rs:480, telegram/td/content.rs:669 | частично | текстом: нет фото товара и меток «тест» и «чек» | S | платное |
| Окно оплаты: позиции, итог, продавец | payments/ui/payments_form_summary.cpp:84, 370 | bots/pay.rs:87, bots/pay.rs:338 | частично | нет фото товара и строки «платёж обрабатывает…» (payments/ui/payments_panel.cpp:454) | S | платное |
| Ввод карты: свои формы Stripe и SmartGlocal | payments/ui/payments_edit_card.cpp:307, payments/payments_form.cpp:875, 897 | bots/pay.rs:127, bots/pay.rs:269 | частично | работает только страница провайдера в WebView2; счета Stripe и SmartGlocal отклоняются («Этот способ оплаты пока не поддерживается», bots/pay.rs:134) | L | платное |
| Данные покупателя и адрес доставки | payments/ui/payments_edit_information.cpp:132, payments/payments_form.cpp:1009 | bots/pay.rs:116 | нет | такие счета отклоняются | M | платное |
| Способы доставки | payments/ui/payments_panel.cpp:379, payments/payments_form.cpp:1341 | bots/pay.rs:120 | нет | такие счета отклоняются | S | платное |
| Чаевые | payments/ui/payments_panel.cpp:396 | — | нет | сумма чаевых всегда 0 (bots/pay.rs:291) | S | платное |
| Сохранённая карта и пароль для оплаты | payments/payments_checkout_process.cpp:881, payments/payments_form.cpp:1301 | — | нет | карта не сохраняется (bots/pay.rs:267) | M | платное |
| Другие способы оплаты провайдера | payments/payments_form.cpp:794 | bots/pay.rs:130, bots/pay.rs:348 | есть | – | – | платное |
| Подтверждение банка (3-D Secure) | payments/payments_checkout_process.cpp:435 | bots/pay.rs:300 | есть | – | – | платное |
| Условия оплаты и доверие боту | payments/ui/payments_panel.cpp:730, 756 | bots/pay.rs:153 | частично | условия только строкой: нет явного согласия и предупреждения о стороннем боте | S | платное |
| Чек после оплаты | payments/payments_form.cpp:553, payments/ui/payments_panel.cpp:266 | — | нет | `getPaymentReceipt` не вызывается | S | платное |
| Оплата звёздами: подтверждение | boxes/send_credits_box.cpp:207, 383 | bots/pay.rs:109, bots/pay.rs:263 | частично | нет баланса в окне и пополнения при нехватке: только «Не хватает звёзд» (bots/pay.rs:308) | M | платное |
| Счёт по ссылке и из мини-приложения | core/local_url_handlers.cpp:1942, ui/chat/attach/attach_bot_webview.cpp:2494 | telegram/requests.rs:714, bots/pay.rs:182 | есть | – | – | платное |
| Сообщения «оплата прошла» и «возврат» | history/history_item.cpp:8820 | telegram/td/content.rs:490, telegram/events.rs:212 | есть | – | – | платное |
| Возврат платежа владельцем бота | window/window_peer_menu.cpp:4736 | — | нет | – | S | редкое |

## Звёзды

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Раздел «Звёзды»: баланс | settings/sections/settings_credits.cpp:210, 638 | — | нет | обновление баланса не обрабатывается (telegram/td/updates.rs) | M | платное |
| Покупка звёзд пакетами | settings/settings_credits_graphics.cpp:720 | — | нет | – | L | платное |
| История операций и карточка операции | settings/sections/settings_credits.cpp:353, settings/settings_credits_graphics.cpp:1865 | — | нет | `getStarTransactions` не вызывается | M | платное |
| Подписки за звёзды: список, отмена, возобновление | settings/sections/settings_credits.cpp:273, settings/settings_credits_graphics.cpp:2474 | — | нет | в окне оплаты есть только пометка «это подписка» (bots/pay.rs:110) | M | платное |
| Окно «не хватает звёзд» с пополнением | settings/settings_credits_graphics.cpp:3361 | — | нет | – | S | платное |
| Подарить звёзды | boxes/gift_credits_box.cpp:234, settings/sections/settings_credits.cpp:1082 | — | нет | – | M | платное |
| Платные медиа: просмотр и покупка | boxes/send_credits_box.cpp:152, history/view/media/history_view_media.cpp:424 | telegram/td/content.rs:253, telegram/events.rs:285 | частично | видна размытая картинка и цена, купить и открыть нельзя | M | платное |
| Платные медиа: отправка с ценой | menu/menu_send.cpp:865, boxes/send_files_box.cpp:1479 | — | нет | – | M | платное |
| Платные реакции: отправка, топ, анонимность | payments/payments_reaction_process.cpp:209, payments/ui/payments_reaction_box.cpp:574 | messages/interact.rs:203, messages/interact.rs:628 | частично | значок со счётчиком виден, нажатие отвечает «Платные реакции пока не поддерживаются» | M | платное |
| Платные сообщения: цена, подтверждение, отмена платы | history/history_item_helpers.cpp:440, window/window_peer_menu.cpp:2199 | — | нет | – | M | платное |
| Вывод звёзд и статистика звёзд | settings/sections/settings_credits.cpp:967, 1064 | — | нет | – | M | платное |
| Баланс TON в настройках | settings/sections/settings_credits.cpp:208, 580 | — | нет | – | M | платное |
| Ссылки на раздел звёзд и пополнение | core/local_url_handlers.cpp:1966, 1982 | — | нет | такие ссылки уходят в «открыть в браузере» (telegram/deep.rs:100) | S | платное |

## Подарки

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Сообщение о подарке в чате | history/view/media/history_view_premium_gift.cpp:102, history/view/media/history_view_unique_gift.cpp:512 | telegram/events.rs:180, telegram/td/content.rs:244 | частично | строка текста и стикер: нет карточки с лентой, подписью и кнопкой «Посмотреть» (history/view/media/history_view_premium_gift.cpp:280) | M | платное |
| Каталог подарков и выбор получателя | boxes/star_gift_box.cpp:880, 2013 | — | нет | `getAvailableGifts` не вызывается | L | платное |
| Отправка подарка: текст, анонимность, оплата | boxes/star_gift_box.cpp:5047 | — | нет | `sendGift` не вызывается | M | платное |
| Подарить Premium | boxes/star_gift_box.cpp:1755, window/window_peer_menu.cpp:1742 | — | нет | – | M | платное |
| Полученные подарки: список, отбор, порядок | info/peer_gifts/info_peer_gifts_widget.cpp:1827, 2712 | — | нет | `getReceivedGifts` не вызывается; в профиле только счётчик (people/profile.rs:586) | L | платное |
| Карточка подарка: показать, скрыть, обменять на звёзды, закрепить | settings/settings_credits_graphics.cpp:212, 1196, 2331 | — | нет | – | M | платное |
| Коллекционный подарок: модель, фон, символ, владелец, цена | boxes/gift_premium_box.cpp:552, 1561, 2297 | telegram/events.rs:199 | нет | в чате только название и номер текстом | L | платное |
| Улучшение подарка с просмотром вариантов | boxes/star_gift_box.cpp:3494, boxes/star_gift_preview_box.cpp:1159 | — | нет | – | L | платное |
| Передача подарка другому | boxes/transfer_gift_box.cpp:180, 1045 | — | нет | – | M | платное |
| Продажа: цена, рынок с отбором, покупка | boxes/star_gift_box.cpp:3095, boxes/star_gift_resale_box.cpp:260 | — | нет | – | L | платное |
| Предложения о покупке подарка | boxes/star_gift_box.cpp:3346, boxes/transfer_gift_box.cpp:1720 | — | нет | – | M | платное |
| Аукционы подарков | boxes/star_gift_auction_box.cpp:835, core/local_url_handlers.cpp:1974 | — | нет | – | L | платное |
| Крафт подарков | boxes/star_gift_craft_box.cpp:1559 | — | нет | – | L | платное |
| Подарок как статус («носить») | boxes/star_gift_box.cpp:2838 | kit/badges.rs:38, people/status.rs:85 | частично | чужой такой статус показывается, свой поставить нельзя (подарки убраны из списка статусов) | S | платное |
| Коллекции подарков | info/peer_gifts/info_peer_gifts_widget.cpp:1042, info/peer_gifts/info_peer_gifts_collections.cpp:37 | — | нет | – | M | платное |
| Уведомления о подарках каналу | info/peer_gifts/info_peer_gifts_widget.cpp:2651 | — | нет | – | S | платное |
| Ссылка на подарок | core/local_url_handlers.cpp:1970 | — | нет | уходит в «открыть в браузере» (telegram/deep.rs:100) | S | платное |
| Тема чата из подарка | settings/settings_credits_graphics.cpp:1284 | chats/wall.rs:153 | нет | такая тема показывается как обычный чат | S | платное |
| Подарки в блокчейне: покупка, продажа, вывод | boxes/star_gift_onchain_buy_box.cpp:358, boxes/star_gift_onchain_sale_box.cpp:279, boxes/transfer_gift_box.cpp:547 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет операций в блокчейне (ближайшее — обычная перепродажа sendResoldGift, api.tl:14050); эталон: payments.buyStarGiftOnchain (boxes/star_gift_onchain_buy_box.cpp:1151). Вывод по ссылке возможен: getUpgradedGiftWithdrawalUrl (api.tl:14100) | – | платное |

## Premium

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Страница Premium: функции, цены, подписка | settings/sections/settings_premium.cpp:273, 742, 1580 | — | нет | `getPremiumState`, `getPremiumFeatures` не вызываются | L | платное |
| Показ функции Premium (карусель) | boxes/premium_preview_box.cpp:105, 1256 | — | нет | – | L | платное |
| Окна лимитов: каналы, закрепы, ссылки, папки, подпись, файл, аккаунты | boxes/premium_limits_box.cpp:535, 573, 666, 987, 1060, 1140 | groups/manage/mod.rs:303, chats/labels.rs:39 | частично | вместо окна с ползунком лимита и кнопкой Premium показывается строка текста | M | платное |
| Подсказки «нужен Premium» на месте | ui/boxes/show_or_premium_box.cpp:83, boxes/premium_preview_box.cpp:1256 | groups/journal.rs:779, media/speech.rs:39, stories/post.rs:199 | частично | только текст, без перехода к оформлению | S | платное |
| Значок Premium у имён | info/profile/info_profile_badge.cpp:96 | kit/badges.rs:93 | есть | – | – | вид |
| Эмодзи-статус: выбор и снятие | info/profile/info_profile_emoji_status_panel.cpp:40, window/window_main_menu.cpp:115 | people/status.rs:72, people/status.rs:109 | частично | нет срока действия (people/status.rs:115), полной панели эмодзи с поиском (только недавние и стандартные) | S | платное |
| Подарочный код Premium: окно, активация, ссылка | boxes/gift_premium_box.cpp:882, 954, core/local_url_handlers.cpp:667 | telegram/events.rs:188 | нет | в чате только строка «Код на Telegram Premium»; `checkPremiumGiftCode` не вызывается | M | платное |
| Розыгрыш: карточка в чате | history/view/media/history_view_giveaway.cpp:104 | telegram/events.rs:298, telegram/td/content.rs:683 | частично | текстом: нет оформления, каналов, стран, списка победителей (252) | S | платное |
| Розыгрыш: «участвую ли я» | boxes/gift_premium_box.cpp:1123 | people/status.rs:16, people/status.rs:45 | есть | – | – | платное |
| Расшифровка голосовых: бесплатные попытки и Premium | history/view/history_view_transcribe_button.cpp:411 | media/speech.rs:39, media/speech.rs:63 | есть | – | – | платное |
| Перевод целого чата (полоса сверху) | history/view/history_view_translate_bar.cpp:1 | messages/translate.rs:49 | частично | переводятся отдельные сообщения из меню; полосы перевода всего чата нет | M | платное |
| Ссылки на предложение Premium и подарок нескольким | core/local_url_handlers.cpp:1946, 1950 | — | нет | уходят в «открыть в браузере» (telegram/deep.rs:100) | S | платное |

## Telegram Business

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Страница Telegram Business | settings/sections/settings_business.cpp:102, 627 | — | нет | – | M | платное |
| Часы работы: настройка | settings/business/settings_working_hours.cpp:591 | — | нет | чужие часы в профиле видны (groups/boosts.rs:47), свои задать нельзя | M | платное |
| Местоположение: настройка | settings/business/settings_location.cpp:100 | — | нет | – | S | платное |
| Приветственное сообщение | settings/business/settings_greeting.cpp:112 | — | нет | – | M | платное |
| Сообщение об отсутствии | settings/business/settings_away_message.cpp:208 | — | нет | – | M | платное |
| Быстрые ответы: список, правка, отправка | settings/business/settings_quick_replies.cpp:59, settings/business/settings_shortcut_messages.cpp:432 | — | нет | `loadQuickReplyShortcuts` не вызывается | L | платное |
| Чат-боты компании: подключение и права | settings/business/settings_chatbots.cpp:660 | — | нет | – | M | платное |
| Ссылки на чат: создание, счётчик переходов, QR | settings/business/settings_chat_links.cpp:713 | — | нет | – | M | платное |
| Переход по бизнес-ссылке с готовым текстом | core/local_url_handlers.cpp:1726 | telegram/deep.rs:58 | есть | – | – | платное |
| Вступление в пустом чате: настройка | settings/business/settings_chat_intro.cpp:515 | — | нет | – | M | платное |
| Вступление компании в пустом чате: показ | history/view/history_view_about_view.cpp:275 | chats/greet.rs:107, chats/greet.rs:146 | частично | заголовок и текст показываются, стикер компании нет | S | платное |
| Реклама в чатах: выключатель для Business | settings/sections/settings_business.cpp:307 | — | нет | – | S | платное |

## Предложенные посты и личные сообщения каналов

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Написать каналу (читатель) | window/window_peer_menu.cpp:1102, history/history_widget.cpp:3171 | groups/letters.rs:106, chats/chat_menu.rs:134 | есть | – | – | редкое |
| Диалоги с читателями для админа канала | history/view/history_view_chat_section.cpp:1617, history/view/history_view_subsection_tabs.cpp:1 | groups/letters.rs:113, groups/letters.rs:156 | частично | окно со списком вместо вкладок сбоку; нет блокировки автора (window/window_peer_menu.cpp:1041), отметки непрочитанным, удаления диалога | M | редкое |
| Предложить пост: цена и дата | history/view/controls/history_view_suggest_options.cpp:353, 935 | — | нет | черновик всегда без предложения (chats/drafts.rs:76) | M | платное |
| Принять, отклонить, изменить предложенный пост | api/api_suggest_post.cpp:156, 324, 636 | — | нет | `approveSuggestedPost` не вызывается | M | платное |
| Сообщения о решении по предложенному посту | history/view/media/history_view_suggest_decision.cpp:146 | — | нет | показывается «Это сообщение пока не поддерживается» (telegram/td/content.rs:497) | S | платное |

## Реклама и партнёрские программы

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Рекламные сообщения в каналах и ботах | data/components/sponsored_messages.cpp:338, 752 | — | нет | `getChatSponsoredMessages` не вызывается | M | платное |
| Меню рекламы: о рекламе, пожаловаться, скрыть | menu/menu_sponsored.cpp:506, boxes/about_sponsored_box.cpp:27 | — | нет | – | S | платное |
| Реклама в поиске и в видео | data/components/sponsored_messages.cpp:362, 498 | — | нет | – | M | редкое |
| Партнёрская программа: настройка владельцем | info/bot/starref/info_bot_starref_setup_widget.cpp:542 | — | нет | – | M | платное |
| Партнёрские программы: каталог, участие, своя ссылка | info/bot/starref/info_bot_starref_join_widget.cpp:344, info/bot/starref/info_bot_starref_common.cpp:428 | — | нет | – | M | платное |

## TON, кошелёк, Passport, импорт

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Занятое имя: подсказка о покупке на Fragment | boxes/username_box.cpp:430 | groups/manage/mod.rs:302 | частично | только строка «Эта ссылка продаётся на аукционе», без ссылки на покупку | S | редкое |
| Кошелёк: баланс, получение, отправка | wallet/wallet_panel.cpp:1, window/window_main_menu.cpp:746 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет кошелька; эталон: wallet.getState, wallet.sendTransfer (wallet/wallet_session.cpp:2459, 10077) | – | платное |
| Кошелёк: стейкинг, подключение приложений, резервная фраза | wallet/wallet_staking.cpp:1, wallet/wallet_ton_connect.cpp:1 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет кошелька; эталон: wallet.stake (wallet/wallet_session_staking.cpp:151), wallet.exportSecretPhrase (wallet/wallet_session.cpp:3662) | – | платное |
| Passport: запрос сервиса и согласие | passport/passport_panel_form.cpp:38, core/local_url_handlers.cpp:1918 | — | нет | ссылка уходит в «открыть в браузере» (telegram/deep.rs:100) | L | редкое |
| Passport: пароль и личные данные | passport/passport_panel_password.cpp:38, passport/passport_panel_controller.cpp:202 | — | нет | – | L | редкое |
| Passport: сканы документов | passport/passport_panel_edit_scans.cpp:227 | — | нет | – | L | редкое |
| Метка «импортировано» у сообщения | history/view/history_view_bottom_info.cpp:552 | — | нет | – | S | редкое |
| Импорт истории чата из файла | history/view/history_view_send_action.cpp:125 | — | не применимо | в Telegram Desktop импорта нет: есть только метка у сообщений и статус «импортирует» | – | редкое |

## Сомнения

- Строки с пометкой «нет в TDLib 1.8.61» (сообщества, метки участников, приветственные сообщения группы, создание бота в клиенте, HTML-виджеты, кошелёк, подарки в блокчейне): поставлено «нет» с объёмом L, но сделать их нельзя, пока в TDLib нет методов. Проверено только поиском слов в `tl/api.tl`; возможно, правильнее «не применимо».
- «Кто может писать и вступление по заявке»: условия показа переключателей в эталоне (boxes/peers/edit_peer_type_box.cpp:425–457) прочитаны по ключам строк, а не по логике; расхождение с Rustgram описано приблизительно.
- «Статистика записи» и «Последние записи» отмечены «есть» по набору данных; вид графиков вживую не сравнивался.
- «Меню участника» отмечено «есть» без пункта про метки, который вынесен в отдельную строку.
- «Геопозиция по кнопке бота»: в эталоне на ПК показывается «недоступно» (api_bot.cpp:383), Rustgram даёт ввести координаты вручную; отмечено «есть», хотя поведение другое.
- «Web App: датчики, биометрия…»: отмечено «есть», потому что эталон на ПК отвечает тем же отказом (attach_bot_webview.cpp:2462–2488); ответ на запрос QR-сканера в Rustgram другой по форме (закрытие вместо окна «недоступно»).
- «Клавиатура бота»: что подсказка поля и «постоянная» клавиатура не учитываются, выведено из того, что `keyboard()` (telegram/requests.rs:132) читает только ряды и `one_time`.
- «Ввод карты»: вывод, что Stripe и SmartGlocal не работают, сделан по ветке `PaymentProvider::Other` (bots/pay.rs:127); в живом счёте не проверялось.
- «Общие медиа», «Музыка в профиле», «Перевод целого чата», «Создание и правка темы» пересекаются с областями других агентов; здесь они оценены только со стороны профиля и управления.
- «Усиленная защита от спама»: ссылка на эталон указывает на проверку в меню (menu/menu_antispam_validator.cpp:70); место самого переключателя в окне управления не найдено по ключу.
- Раздел «Подарки»: файлы `star_gift_*` пройдены по ключам строк, без чтения логики; дробление на строки условное.
- README Rustgram в одном месте говорит «Игры в ботах не поддерживаются», в другом что игры открываются в окне мини-приложений; по коду верно второе (bots/webapp.rs:183).
