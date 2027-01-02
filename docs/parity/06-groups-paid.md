# Группы, каналы, боты, платежи, подарки, звёзды, Premium, Business

Сверка только по исходникам: Rustgram (worktree parity-dd0b88, `src/`) против Telegram Desktop (коммит ee5819bf, `Telegram/SourceFiles`). Ничего не собиралось и не запускалось. Пройдены: `info/*` (профиль, участники, общие группы, похожие, подарки, статистика, бусты, доходы, партнёрские программы, сообщества), `boxes/peers/*`, `boxes/gift_*`, `boxes/star_gift_*`, `boxes/premium_*`, `boxes/send_credits_box`, `payments/*`, `settings/sections/settings_premium|credits|business`, `settings/business/*`, `inline_bots/*`, `ui/chat/attach/attach_bot_webview.cpp`, `api/api_bot.cpp`, `history/admin_log/*`, `statistics/*`, `passport/*`, рекламные сообщения, предложенные посты. Перечень функций брался по ключам `lng_*`, встреченным в этих файлах; ссылка на эталон указывает на первую строку с ключом или на функцию. В Rustgram прочитаны целиком `src/groups`, `src/people/profile.rs`, `src/bots/pay.rs`, `src/bots/webapp.rs`, `src/telegram/td/people.rs`, остальное в `src/people`, `src/bots`, `src/telegram/requests.rs` по оглавлению и выборочно; «нет» ставилось после поиска по вызовам `functions::*` (полный список из 411 вызовов), по русским и английским словам и по карте файлов.

Не проверено: как всё это выглядит и ведёт себя вживую (точность размеров, анимации); содержимое подмодулей `lib_ui`, `lib_webview` (пустые); раздел кошелька (`wallet/`, 76 тыс. строк) и HTML-виджеты (`tgw/`) пройдены только по оглавлению. Эталон новее привычного Telegram Desktop: в нём есть сообщества, метки участников, приветственные сообщения групп, создание ботов, кошелёк и HTML-виджеты, которых нет в схеме TDLib 1.8.61 (`tdlib-rs-1.4.0/tl/api.tl`). Такие строки помечены «нет в TDLib 1.8.61» и вынесены в «Сомнения».

## Профиль: шапка и поля

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Шапка профиля: фото, имя, статус «в сети», значки после имени | info/profile/info_profile_top_bar.cpp:455, info/profile/info_profile_badge.cpp:89 | people/profile.rs:361, kit/badges.rs:24 | частично | нет значка верификации ботом (info/profile/info_profile_badge.cpp:91) и значка «личные сообщения» (info/profile/info_profile_badge.cpp:102), нажатия на значок, узора из эмодзи за фото, сжатия шапки при прокрутке, копирования имени (info/profile/info_profile_top_bar.cpp:530) | M | вид |
| Кнопки шапки: сообщение, звук, звонок, ещё | info/profile/info_profile_top_bar.cpp:1156, 1174, 1222, 1346 | people/actions.rs:82, :113, gifts/shop.rs:167 | есть | «Подарок» стоит последним и виден, когда кнопок впереди меньше трёх, как и в эталоне (1459); иначе он в меню «Ещё» | – | вид |
| Просмотр фото профиля, листание всех фото | info/profile/info_profile_top_bar.cpp:1756 | people/profile.rs:502, people/loading.rs:264 | частично | нет видео-аватара и подписи «публичное фото/фото от вас» (boxes/peers/prepare_short_info_box.cpp:368) | S | повседневное |
| Телефон, копирование по клику | info/profile/info_profile_actions.cpp:1694 | people/profile.rs:239, people/profile.rs:542 | есть | – | – | повседневное |
| Имя пользователя: копирование, QR-код | info/profile/info_profile_actions.cpp:1728, info/profile/info_profile_qr_link.cpp:221 | people/fields.rs:39, people/loading.rs:579 | частично | QR простой картинкой без тем и эмодзи (info/profile/info_profile_qr_emoji.cpp:620, info/profile/info_profile_share_theme.cpp:30) | S | вид |
| Ссылка t.me группы или канала | info/profile/info_profile_actions.cpp:1843 | people/fields.rs:39, people/loading.rs:591 | есть | – | – | повседневное |
| «О себе» и описание чата | info/profile/info_profile_actions.cpp:1719 | people/fields.rs:122 | частично | нет перевода описания (info/profile/info_profile_actions.cpp:1531) | S | повседневное |
| День рождения в профиле | info/profile/info_profile_actions.cpp:981, info/profile/info_profile_values.cpp:778 | people/loading.rs:50 | частично | нет эффекта в день рождения (info/profile/info_profile_birthday_effect.cpp:1) | S | вид |
| Личный канал в профиле | info/profile/info_profile_actions.cpp:1919 | people/fields.rs:170 | есть | – | – | повседневное |
| Часы работы компании в профиле | info/profile/info_profile_actions.cpp:592 | groups/boosts.rs:54, groups/boosts.rs:101 | частично | нет разворачивания по дням, переключения «моё время / местное» (674), «откроется через…» (354) | S | платное |
| Адрес компании в профиле | info/profile/info_profile_actions.cpp:1816 | groups/boosts.rs:104 | частично | только текст: нет карты и открытия точки | S | платное |
| Заметка о контакте | info/profile/info_profile_actions.cpp:843 | telegram/td/people.rs:181, settings/account.rs:514 | есть | – | – | повседневное |
| Кнопка «Добавить в контакты» | info/profile/info_profile_actions.cpp:2368 | people/profile.rs:598 | есть | – | – | повседневное |
| Поделиться контактом | info/profile/info_profile_actions.cpp:2992 | people/profile.rs:639 | есть | – | – | повседневное |
| Изменить контакт: имя, заметка, фото | info/profile/info_profile_actions.cpp:3002, boxes/peers/edit_contact_box.cpp:284 | people/contacts.rs:126, :164 | есть | – (заметка и фото в отдельных окнах) | – | повседневное |
| Предложить фото и день рождения контакту | boxes/peers/edit_contact_box.cpp:578, boxes/peers/edit_contact_box.cpp:623 | people/names.rs:114, people/face.rs:543 | есть | – | – | редкое |
| Удалить контакт | info/profile/info_profile_actions.cpp:3018 | people/profile.rs:774, telegram/td/people.rs:75 | есть | – | – | повседневное |
| Заблокировать и разблокировать | info/profile/info_profile_actions.cpp:3159 | people/actions.rs:189, :227, :256 | есть | – | – | повседневное |
| Пожаловаться из профиля | info/profile/info_profile_actions.cpp:3144 | people/actions.rs:113, :297 | есть | – | – | редкое |
| Вступить в канал и покинуть его из профиля | info/profile/info_profile_actions.cpp:3213, 3226 | people/actions.rs:178, :297 | есть | – | – | повседневное |
| Меню «Ещё» в профиле | window/window_peer_menu.cpp:913, 1124, 1244, 1334, 1374 | people/actions.rs:297 | частично | нет автоудаления (2032), «сделать личным каналом» (2046), запрета копирования (2053), черновиков и архива историй (2043), «Добавить в группу» у бота | S | повседневное |
| Общие группы | info/profile/info_profile_shared_media_classic.cpp:50, info/common_groups/info_common_groups_inner_widget.cpp:93 | people/loading.rs:513, people/media.rs:486 | есть | – | – | повседневное |
| Общие медиа по видам | info/media/info_media_buttons.cpp:104 | people/media.rs:152, :190, :486 | частично | нет раздела опросов (info/media/info_media_buttons.cpp:112), масштаба сетки и календаря (info/media/info_media_widget.cpp:172) | S | повседневное |
| Похожие каналы и похожие боты | info/profile/info_profile_shared_media_classic.cpp:72, info/similar_peers/info_similar_peers_widget.cpp:98 | people/profile.rs:675, messages/about.rs:358 | частично | нет похожих ботов (info/profile/info_profile_shared_media_classic.cpp:73), блока «похожие» после подписки (history/view/media/history_view_similar_channels.cpp:598), пометки лимита без Premium (info/similar_peers/info_similar_peers_widget.cpp:169) | S | редкое |
| Строка «N подарков» в профиле | info/profile/info_profile_shared_media_classic.cpp:145 | people/profile.rs:662, gifts/shelf.rs:536 | есть | – | – | платное |
| Музыка в профиле | info/saved/info_saved_music_widget.cpp:338, info/profile/info_profile_music_button.cpp:1 | people/tunes_shown.rs:48, people/profile.rs:989 | частично | нет кнопки-плеера с первой песней в шапке профиля | S | редкое |
| Список участников группы в профиле | info/profile/info_profile_members.cpp:145, info/profile/info_profile_members_controllers.cpp:48 | people/profile.rs:777, people/loading.rs:408, :463 | есть | – | – | повседневное |
| Меню участника: профиль, админ, ограничить, удалить | boxes/peers/edit_participants_box.cpp:2051 | groups/manage/members.rs:111, groups/manage/rights.rs:491 | есть | с настоящим клиентом не проверялось, только в примере | – | повседневное |
| Кнопка «Добавить участников» в профиле | info/profile/info_profile_members.cpp:157 | people/profile.rs:777, people/making.rs:156 | есть | – | – | повседневное |
| Список тем форума в профиле | info/profile/info_profile_actions.cpp:2775 | — | нет | темы показаны только в колонке чатов | S | редкое |
| Профиль бота: «Открыть приложение» | info/profile/info_profile_actions.cpp:2264 | people/fields.rs:143 | есть | – | – | повседневное |
| Профиль бота: «Помощь», «Настройки», «Политика» | info/profile/info_profile_actions.cpp:3052 | — | нет | – | S | редкое |
| Профиль бота: выданные разрешения | info/profile/info_profile_actions.cpp:2330 | — | нет | – | S | редкое |
| Профиль бота: «Добавить в группу или канал» | info/profile/info_profile_values.cpp:402, boxes/peers/add_bot_to_chat_box.cpp:106 | — | нет | нет выбора чата и запроса прав админа для бота | M | повседневное |
| Профиль бота: превью-медиа (карусель) | info/profile/info_profile_bot_media_previews.cpp:233 | — | нет | – | M | редкое |
| Предупреждение «неофициальный» и описание верификации | info/profile/info_profile_inner_widget.cpp:94, info/profile/info_profile_actions.cpp:2391 | — | нет | – | S | редкое |
| Рейтинг (уровень) звёзд в профиле | ui/controls/stars_rating.cpp:199 | — | нет | – | S | платное |
| Короткая карточка профиля | boxes/peers/peer_short_info_box.cpp:708 | people/card.rs:48, people/card.rs:174 | частично | видео-аватар в ней стоит; над историей она в обычных цветах, а не в тёмных; из окон подарков и участников видеочата открывается полный профиль | S | вид |
| «Мой профиль»: кнопки правки в шапке | info/profile/info_profile_top_bar_my_profile.cpp:44 | people/actions.rs:82, :172 | есть | – | – | вид |
| Профиль темы форума: ссылка, медиа темы, звук, управление | info/profile/info_profile_actions.cpp:1822, window/window_peer_menu.cpp:2047 | people/profile.rs:263, people/loading.rs:246, people/actions.rs:113 | есть | – | – | повседневное |
| Аватар из эмодзи (конструктор) | info/userpic/info_userpic_emoji_builder_widget.cpp:429 | stickers/face_maker.rs:311 | есть | – | – | редкое |
| Коллекционное имя или номер: окно со сведениями | ui/boxes/collectible_info_box.cpp:180, core/local_url_handlers.cpp:2036 | — | нет | `getCollectibleItemInfo` не вызывается | S | редкое |
| Ссылка на сообщество в профиле | info/profile/info_profile_actions.cpp:2640 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет сообществ; эталон: makeCommunityLink (info/profile/info_profile_actions.cpp:2640) | – | редкое |

## Контакты, создание чатов, незнакомцы

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Список контактов с поиском | boxes/contacts_box.cpp:412, boxes/peer_list_controllers.cpp:707 | people/contacts.rs:79, :196, :313 | есть | – | – | повседневное |
| Новый контакт по номеру телефона | boxes/add_contact_box.cpp:282 | people/contacts.rs:73 | есть | – | – | повседневное |
| Создание группы | boxes/add_contact_box.cpp:524, boxes/peers/add_participants_box.cpp:819 | people/making.rs:143, people/making.rs:678 | есть | – | – | повседневное |
| Создание канала | boxes/add_contact_box.cpp:990, boxes/add_contact_box.cpp:1008 | people/making.rs:143, people/making.rs:678 | есть | – | – | повседневное |
| Добавление участников в существующий чат | boxes/peers/add_participants_box.cpp:889 | people/making.rs:142, people/making.rs:507, people/making.rs:555, groups/manage/members.rs:43 | есть | – | – | повседневное |
| Полоса над чатом с незнакомцем | history/view/history_view_contact_status.cpp:319 | people/strangers.rs:151, :197, :325 | частично | нет платы за сообщение (1567); сведения открываются окном по значку слева. Подарка в самой полосе нет и в эталоне: его кнопка стоит у поля ввода (gifts/shop.rs:203) | S | повседневное |
| Пояснение «вас приняли по заявке» | history/view/history_view_contact_status.cpp:1203 | — | нет | – | S | редкое |
| Вход по ссылке-приглашению: окно с названием и заявкой | api/api_chat_invite.cpp:457 | people/invite.rs:62, people/invite.rs:93, stars/topup.rs:127, bots/pay.rs:1440 | частично | нет значков верификации | S | повседневное |

## Управление группой и каналом

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Окно управления: название, описание, фото | boxes/peers/edit_peer_info_box.cpp:628, 857 | groups/manage/pages.rs:184, groups/manage/pages.rs:332 | есть | с настоящим клиентом не проверялось, только в примере; фото: меню источников и редактор | – | повседневное |
| Тип чата и публичная ссылка | boxes/peers/edit_peer_type_box.cpp:582 | groups/manage/kind.rs:298, groups/manage/kind.rs:118, groups/manage/kind.rs:224, groups/manage/kind.rs:508 | есть | с настоящим клиентом не проверялось, только в примере | – | повседневное |
| Несколько имён канала: включение и порядок | boxes/peers/edit_peer_usernames_list.cpp:262 | groups/manage/kind.rs:390, groups/manage/kind.rs:476 | есть | проверено только по коду: в примере нет чата с несколькими именами | – | редкое |
| Запрет копирования и пересылки | boxes/peers/edit_peer_type_box.cpp:490 | groups/manage/kind.rs:384, groups/manage/kind.rs:601 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Кто может писать и вступление по заявке | boxes/peers/edit_peer_type_box.cpp:425 | groups/manage/kind.rs:372, groups/manage/kind.rs:540, groups/manage/kind.rs:612 | есть | «кто может писать» есть только у группы обсуждения, в примере такой нет: проверено по коду; с настоящим клиентом не проверялось, только в примере | – | редкое |
| Обсуждение: привязать и отвязать группу | boxes/peers/edit_discussion_link_box.cpp:143 | groups/manage/discussion.rs:27, groups/manage/discussion.rs:81, groups/manage/discussion.rs:120 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Личные сообщения каналу: включение и цена | boxes/peers/edit_peer_info_box.cpp:1202 | groups/manage/pages.rs:227, groups/manage/extra.rs:87 | частично | цена всегда 0 звёзд (groups/manage/extra.rs:87) | S | платное |
| Темы: включение и вид «вкладки или список» | boxes/peers/toggle_topics_box.cpp:61, boxes/peers/edit_peer_info_box.cpp:1246 | groups/manage/pages.rs:236, groups/manage/mod.rs:1013 | частично | нет выбора вида тем (вкладки/список) | S | редкое |
| Создание и правка темы: название, значок | boxes/peers/edit_forum_topic_box.cpp:414 | chats/topic_box.rs:37, chats/topic_box.rs:158 | есть | – | – | повседневное |
| Автоперевод записей канала | boxes/peers/edit_peer_info_box.cpp:1327 | groups/manage/pages.rs:265, premium/boost.rs:297 | есть | замка на строке до нужного уровня нет, уровень проверяется при нажатии; с Telegram не проверялось | – | платное |
| Подписи записей и «показывать профили авторов» | boxes/peers/edit_peer_info_box.cpp:1387 | groups/manage/pages.rs:254 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| История для новых участников | boxes/peers/edit_peer_history_visibility_box.cpp:57 | groups/manage/pages.rs:232, groups/manage/extra.rs:64 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Реакции чата: все, выбранные, никакие | boxes/peers/edit_peer_reactions.cpp:720 | groups/manage/reactions.rs:116, groups/manage/reactions.rs:168, groups/manage/reactions.rs:268 | есть | с настоящим клиентом не проверялось, только в примере | – | повседневное |
| Разрешения участников | boxes/peers/edit_peer_permissions_box.cpp:81, 1204 | groups/manage/rights.rs:364, groups/manage/rights.rs:319, groups/manage/rights.rs:232 | частично | Невозможная часть (нет в TDLib 1.8.61): права «реакции» и «метки»: в chatPermissions 14 полей, этих нет (api.tl:925); эталон: boxes/peers/edit_peer_permissions_box.cpp:96, 103 | – | повседневное |
| Медленный режим | boxes/peers/edit_peer_permissions_box.cpp:862 | groups/manage/rights.rs:416, groups/manage/rights.rs:769 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Не ограничивать тех, кто отдал голоса | boxes/peers/edit_peer_permissions_box.cpp:1049 | groups/manage/rights.rs:380, groups/manage/rights.rs:772 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Плата за сообщения в группе | boxes/peers/edit_peer_permissions_box.cpp:1275 | — | нет | `setChatPaidMessageStarCount` не вызывается | S | платное |
| Преобразование в вещательную группу | boxes/peers/edit_peer_permissions_box.cpp:1132 | — | нет | – | S | редкое |
| Список исключений (ограниченные участники) | boxes/peers/edit_peer_permissions_box.cpp:1166, boxes/peers/edit_participants_box.cpp:1493 | groups/manage/crew.rs:450, groups/manage/crew.rs:279 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Список администраторов и добавление админа | boxes/peers/edit_peer_info_box.cpp:1726, boxes/peers/edit_participants_box.cpp:1487 | groups/manage/crew.rs:450, groups/manage/crew.rs:412, groups/manage/rights.rs:804 | есть | назначение в обычной группе без превращения в супергруппу проверено только тестом | – | повседневное |
| Права администратора и должность | boxes/peers/edit_participant_box.cpp:460, boxes/peers/edit_peer_permissions_box.cpp:129 | groups/manage/rights.rs:658, groups/manage/rights.rs:608, groups/manage/rights.rs:804 | есть | права, которых нет у самого админа, сохраняются как были (тест и пример); что ответит на них сервер, не проверено | – | повседневное |
| Снять администратора | boxes/peers/edit_participant_box.cpp:709 | groups/manage/rights.rs:715, groups/manage/members.rs:200 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Передача прав владельца | boxes/peers/channel_ownership_transfer.cpp:35 | groups/manage/rights.rs:694, people/looks.rs:193 | есть | кнопка видна в примере; сама передача не проверялась: нужен пароль и настоящий владелец | – | редкое |
| Ограничение участника: права и срок | boxes/peers/edit_participant_box.cpp:907 | groups/manage/rights.rs:516, groups/manage/rights.rs:792 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Удаление участника с очисткой его сообщений | boxes/moderate_messages_box.cpp:853, boxes/peers/edit_participants_box.cpp:2306 | groups/manage/moderate.rs:170, groups/manage/moderate.rs:243, groups/manage/moderate.rs:60 | есть | с настоящим клиентом не проверялось, только в примере | – | повседневное |
| Удалённые пользователи: список, вернуть | boxes/peers/edit_participants_box.cpp:1494, 2115 | groups/manage/crew.rs:450, groups/manage/crew.rs:279, groups/manage/members.rs:111 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Скрыть список участников | boxes/peers/edit_members_visible.cpp:55 | groups/manage/extra.rs:95, groups/manage/extra.rs:64 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Усиленная защита от спама | menu/menu_antispam_validator.cpp:70 | groups/manage/extra.rs:95, groups/manage/extra.rs:127, groups/journal/view.rs:458 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Набор стикеров группы | boxes/peers/edit_peer_info_box.cpp:906 | stickers/group_set.rs:29, groups/manage/pages.rs:295 | есть | – | – | редкое |
| Набор эмодзи группы | boxes/peers/edit_peer_color_box.cpp:992 | — | нет | – | S | редкое |
| Оформление канала: цвет имени и профиля, эмодзи-статус, обои | boxes/peers/edit_peer_color_box.cpp:2399, 879, 1961 | premium/colors.rs:507, premium/colors.rs:406, groups/manage/pages.rs:259 | частично | нет набора эмодзи группы (boxes/peers/edit_peer_color_box.cpp:2001), строки «у группы N голосов» (1644) и статуса на время; обои не показаны в превью; эмодзи выбираются из сетки без поиска | S | платное |
| Удалить группу или канал | boxes/peers/edit_peer_info_box.cpp:1816, 3043 | groups/manage/pages.rs:311, groups/manage/sure.rs:24 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Пригласительные ссылки: список | boxes/peers/edit_peer_invite_links.cpp:908 | groups/manage/links.rs:414, groups/manage/links.rs:242, groups/manage/links.rs:167 | есть | с настоящим клиентом не проверялось, только в примере | – | повседневное |
| Создание и правка ссылки: срок, лимит, заявки, название | ui/boxes/edit_invite_link.cpp:99, 199, 247, 260 | groups/manage/links.rs:570, groups/manage/links.rs:645 | есть | с настоящим клиентом не проверялось, только в примере | – | повседневное |
| Платная ссылка-подписка на канал | ui/boxes/edit_invite_link.cpp:186, boxes/peers/edit_peer_invite_link.cpp:594 | — | нет | `createChatSubscriptionInviteLink` не вызывается | M | платное |
| Ссылка: копировать, поделиться, QR | boxes/peers/edit_peer_invite_link.cpp:339, 366 | groups/manage/links.rs:294, groups/manage/links.rs:242 | есть | с настоящим клиентом не проверялось, только в примере | – | повседневное |
| Кто вступил по ссылке | boxes/peers/edit_peer_invite_link.cpp:736 | groups/manage/links.rs:470, groups/manage/links.rs:532 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Отозвать, удалить ссылку, удалить все отозванные | boxes/peers/edit_peer_invite_link.cpp:383, boxes/peers/edit_peer_invite_links.cpp:1011 | groups/manage/links.rs:331, groups/manage/links.rs:366, groups/manage/links.rs:388 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Заявки на вступление: принять, отклонить, все сразу | boxes/peers/edit_peer_requests_box.cpp:250 | groups/manage/crew.rs:450, groups/manage/joining.rs:60 | есть | с настоящим клиентом не проверялось, только в примере | – | повседневное |
| Полоса заявок над чатом | history/view/history_view_requests_bar.cpp:1 | groups/manage/joining.rs:117 | есть | – | – | вид |
| Писать от имени канала или анонимно | ui/chat/choose_send_as.cpp:182 | groups/speakers.rs:46, groups/speakers.rs:105 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Метки участников (теги, ранги) | boxes/peers/tag_info_box.cpp:431, boxes/peers/edit_participants_box.cpp:3012 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет метки участника: у chatMemberStatusMember только member_until_date (api.tl:2224), custom_title только у создателя и админа (api.tl:2213, 2220); эталон: messages.editChatParticipantRank (boxes/peers/edit_participants_box.cpp:307) | – | редкое |
| Приветственные сообщения группы | boxes/peers/edit_peer_info_box.cpp:1664 | — | невозможно | нет в TDLib 1.8.61: в TDLib есть только бизнес-приветствие (api.tl:776, 13543); эталон: ephemeral.getWelcomeMessages (data/components/welcome_messages.cpp:590) | – | редкое |
| Сообщества: создание, чаты, заявки, управление | boxes/peers/community_box.cpp:462, boxes/peers/manage_community_box.cpp:119, info/community_requests/info_community_requests_widget.cpp:882 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет сообществ; эталон: communities.create (api/api_communities.cpp:91) | – | редкое |

## Журнал действий

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Недавние действия: лента событий | history/admin_log/history_admin_log_inner.cpp:739, history/admin_log/history_admin_log_section.cpp:134 | groups/journal/view.rs:22, groups/journal/deeds.rs:314, groups/journal/mod.rs:253 | есть | с настоящим клиентом не проверялось, только в примере; склейка новых событий после ошибки проверена тестом | – | редкое |
| Журнал: поиск по тексту | history/admin_log/history_admin_log_section.cpp:119 | groups/journal/view.rs:277, groups/journal/mod.rs:231 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Журнал: отбор по видам событий и по админам | history/admin_log/history_admin_log_filter.cpp:29, history/admin_log/history_admin_log_inner.cpp:742 | groups/journal/filter.rs:215, groups/journal/filter.rs:197 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Журнал: действия по событию (ограничить, удалить, вернуть) | history/admin_log/history_admin_log_inner.cpp:2598, 2759, 2863 | groups/journal/view.rs:324, groups/journal/view.rs:340 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Журнал: свёрнутые пачки удалённых сообщений | history/admin_log/history_admin_log_inner.cpp:1586 | groups/journal/rows.rs:55, groups/journal/rows.rs:15 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |

## Статистика, голоса, доходы

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Статистика канала: обзор и графики | info/statistics/info_statistics_inner_widget.cpp:201, 339 | groups/stats.rs:648, groups/stats.rs:800, groups/stats.rs:1043, groups/stats.rs:515 | есть | с настоящим клиентом не проверялось, только в примере; поздний ответ детализации отброшен по коду | – | редкое |
| Статистика группы: обзор, графики, самые активные | info/statistics/info_statistics_inner_widget.cpp:254, 759 | groups/stats.rs:748, groups/stats.rs:140 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Статистика записи и «кто поделился» | info/statistics/info_statistics_widget.cpp:102, info/statistics/info_statistics_list_controllers.cpp:1445 | groups/stats.rs:1264, groups/stats.rs:778 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Статистика истории | info/statistics/info_statistics_widget.cpp:104 | — | нет | `getStoryStatistics` не вызывается | S | редкое |
| Последние записи со счётчиками | info/statistics/info_statistics_inner_widget.cpp:844 | groups/stats.rs:692 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Экспорт статистики в файл | info/statistics/info_statistics_export.cpp:70, statistics/statistics_xlsx.cpp:1 | groups/stats.rs:582, groups/sheet.rs:162 | есть | таблица проверена тестом; окно «Сохранить как» не открывалось | – | редкое |
| Голоса: уровень, прогресс, отдать голос, ссылка | ui/boxes/boost_box.cpp:370, 455 | premium/boost.rs:512, premium/boost.rs:381, premium/boost.rs:596 | есть | нет фейерверка после голоса; с Telegram не проверялось | – | платное |
| Раздел голосов для админа: обзор, список, ссылка | info/channel_statistics/boosts/info_boosts_inner_widget.cpp:71, 511 | premium/boosters.rs:125, premium/boosters.rs:190, premium/boosters.rs:256 | частично | нет окна голоса за звёзды (settings/settings_credits_graphics.cpp:977); с Telegram не проверялось | S | платное |
| Создание розыгрыша | info/channel_statistics/boosts/create_giveaway_box.cpp:200 | premium/create.rs:235, premium/create.rs:463, premium/create.rs:304 | частично | нет «наградить выбранных» (info/channel_statistics/boosts/create_giveaway_box.cpp:441); закрытый канал в списке помечен, но отдельного вопроса о нём нет; с Telegram не проверялось | S | платное |
| Доходы канала: обзор, баланс, вывод, история | info/channel_statistics/earn/info_channel_earn_list.cpp:619, 824, 1020 | stars/earn.rs:172, stars/earn.rs:250, stars/earn.rs:404, stars/graph.rs:52, stars/ledger.rs:760 | частично | графики показывают весь срок сразу: нет полосы выбора отрезка под ними; вывод только через Fragment, вывода в кошелёк Telegram нет (кошелька нет в TDLib 1.8.61); на настоящем аккаунте не проверено | S | платное |
| Отключение рекламы в канале | info/channel_statistics/earn/info_channel_earn_list.cpp:1386 | stars/earn.rs:446 | есть | – | – | платное |
| Пункты меню «Статистика», «Голоса», «Доходы» | window/window_peer_menu.cpp:1374, 1384, 1391 | chats/chat_menu.rs:184, chats/chat_menu.rs:190 | есть | – | – | редкое |

## Жалобы

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Жалоба на сообщение по шагам | boxes/report_messages_box.cpp:144, api/api_report.cpp:82 | messages/about.rs:503 | есть | – | – | редкое |
| Жалоба на историю | api/api_report.cpp:82 | messages/about.rs:538, stories/story.rs:724 | есть | – | – | редкое |
| Жалоба на чат с выбором сообщений | window/window_peer_menu.cpp:1156 | — | нет | на просьбу выбрать сообщения показывается «Пожалуйтесь на конкретное сообщение» (messages/about.rs:570) | M | редкое |
| Жалоба на фото профиля | info/profile/info_profile_top_bar.cpp:1763 | — | нет | – | S | редкое |
| Жалоба на реакцию и удаление реакции админом | info/profile/info_profile_actions.cpp:2477 | — | нет | Невозможная часть (нет в TDLib 1.8.61): удаление чужой реакции: removeMessageReaction снимает только свою (api.tl:11614). Жалоба возможна: reportMessageReactions (api.tl:14351) | S | редкое |
| Жалоба на спам из полосы над чатом | history/view/history_view_contact_status.cpp:1127 | people/strangers.rs:57 | есть | – | – | повседневное |

## Боты

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Кнопки под сообщением всех видов | api/api_bot.cpp:331 | telegram/requests.rs:106, messages/interact.rs:136 | есть | – | – | повседневное |
| Ответ бота на нажатие: всплывающий текст, окно, ссылка | api/api_bot.cpp:126 | telegram/requests.rs:327, telegram/requests.rs:337 | есть | – | – | повседневное |
| Клавиатура бота под полем ввода | chat_helpers/bot_keyboard.cpp:360, api/api_bot.cpp:380 | bots/keys.rs:38, bots/keys.rs:82, messages/interact.rs:283 | есть | – | – | повседневное |
| Выбор людей или чата для бота | boxes/peers/choose_peer_box.cpp:628 | bots/asks.rs:428, bots/asks.rs:662 | есть | – | – | редкое |
| Отправка своего номера боту | api/api_bot.cpp:386 | messages/interact.rs:162 | есть | – | – | повседневное |
| Геопозиция по кнопке бота | api/api_bot.cpp:380 | messages/interact.rs:187 | есть | – | – | редкое |
| Подтверждение нажатия паролем | api/api_bot.cpp:212 | settings/account.rs:493 | есть | – | – | редкое |
| Команды бота: меню и подсказки после «/» | chat_helpers/field_autocomplete.cpp:418 | messages/hints.rs:224, bots/keys.rs:108 | есть | – | – | повседневное |
| Кнопка меню бота | history/view/controls/history_view_bot_menu_button.cpp:64 | ui/conversation.rs:521, bots/webapp.rs:637 | есть | – | – | повседневное |
| Кнопка «Начать» и start-параметр | history/history_widget.cpp:333 | telegram/requests.rs:556, ui/conversation.rs:92 | есть | – | – | повседневное |
| Описание бота в пустом чате | history/view/history_view_element.cpp:1228 | bots/about.rs:29, bots/about.rs:61 | есть | – | – | повседневное |
| Inline-режим: запрос, выдача, дозагрузка, отправка | inline_bots/inline_results_inner.cpp:231, inline_bots/inline_bot_result.cpp:1 | bots/inline.rs:496, bots/inline.rs:400 | есть | – | – | повседневное |
| Inline: кнопка «перейти к боту» | inline_bots/inline_results_inner.cpp:137 | bots/inline.rs:624 | есть | – | – | редкое |
| Inline: недавние боты в подсказках | data/components/recent_inline_bots.cpp:1 | bots/inline.rs:380 | есть | – | – | редкое |
| Кнопка «выбрать чат и спросить бота» | api/api_bot.cpp:466 | bots/asks.rs:313, bots/inline.rs:472, bots/inline.rs:495 | есть | – | – | редкое |
| Мини-приложения: запуск из кнопки, меню, ссылки | inline_bots/bot_attach_web_view.cpp:1107 | bots/webapp.rs:284, bots/webapp.rs:451, bots/menus.rs:39, people/fields.rs:143 | есть | – | – | повседневное |
| Мини-приложения: подтверждение первого запуска | inline_bots/bot_attach_web_view.cpp:379 | bots/webapp.rs:372, bots/webapp.rs:399, bots/asks.rs:612 | есть | – | – | повседневное |
| Web App API: кнопки, тема, закрытие, ссылки, счёт, телефон, данные | ui/chat/attach/attach_bot_webview.cpp:2422 | bots/events.rs:172, bots/events.rs:470, bots/storage.rs:24 | частично | невозможно: выбор чата по просьбе страницы (2520), в TDLib 1.8.61 нет аналога bots.getRequestedWebViewButton (в api.tl нет RequestedWebView), страница слышит отказ | – | повседневное |
| Web App: датчики, биометрия, геопозиция, домашний экран, QR | ui/chat/attach/attach_bot_webview.cpp:2462, 3095 | bots/events.rs:272 | есть | – | – | редкое |
| Web App: запрос права писать пользователю | ui/chat/attach/attach_bot_webview.cpp:3130 | bots/events.rs:522 | есть | – | – | редкое |
| Web App: подготовленное сообщение | inline_bots/inline_bot_confirm_prepared.cpp:185 | bots/asks.rs:682 | есть | – | – | редкое |
| Web App: скачивание файла по запросу | inline_bots/inline_bot_downloads.cpp:431 | bots/files.rs:188, bots/files.rs:147 | есть | – | – | редкое |
| Web App: установка эмодзи-статуса | inline_bots/bot_attach_web_view.cpp:608 | bots/events.rs:782 | есть | – | – | редкое |
| Web App: камера, микрофон, геопозиция страницы | ui/chat/attach/attach_bot_webview.cpp:3241 | bots/webview.rs:394, bots/events.rs:406 | есть | – | – | редкое |
| Меню окна мини-приложения | ui/chat/attach/attach_bot_webview.cpp:690 | bots/events.rs:822, bots/panel.rs:499 | есть | – | – | вид |
| Боты в меню вложений и боковом меню | inline_bots/bot_attach_web_view.cpp:3017, 3137 | bots/menus.rs:124, bots/menus.rs:158 | есть | – | – | редкое |
| Игры: карточка, запуск, счёт | history/view/media/history_view_game.cpp:144, history/history_item.cpp:8780 | bots/webapp.rs:215, bots/asks.rs:628, telegram/events.rs:168 | есть | – | – | редкое |
| Вход на сайт через кнопку бота | boxes/url_auth_box.cpp:440, boxes/url_auth_box_content.cpp:391 | messages/quick.rs:243, messages/quick.rs:285 | есть | – | – | редкое |
| Добавить бота в чат с правами админа | boxes/peers/add_bot_to_chat_box.cpp:106, boxes/peers/edit_participant_box.cpp:461 | bots/joining.rs:239, bots/joining.rs:273, bots/joining.rs:325 | есть | – | – | повседневное |
| Настройка своих ботов: имя, описание, команды, ссылки | boxes/peers/edit_peer_info_box.cpp:2199, boxes/peers/edit_bot_info_box_content.cpp:42 | bots/own.rs:51, bots/own.rs:200 | есть | – | – | редкое |
| Переводы описания бота: языки, импорт, экспорт | boxes/peers/bot_info_transfer.cpp:32, boxes/peers/translate_bot_info_box.cpp:90 | — | нет | – | L | редкое |
| Верификация чатов ботом | boxes/peers/verify_peers_box.cpp:297 | — | нет | – | M | редкое |
| Баланс и доходы своего бота | info/bot/earn/info_bot_earn_list.cpp:152, boxes/peers/edit_peer_info_box.cpp:2125 | stars/earn.rs:172, stars/mod.rs:114, chats/chat_menu.rs:190, bots/own.rs:161 | частично | страница открывается из меню чата и из окна управления ботом; там баланс не числом, а ссылкой на страницу | S | платное |
| Чат-бот компании в чате: полоса «пауза/убрать» | history/view/history_view_contact_status.cpp:1318 | business/bots.rs:404, business/bots.rs:468, business/bots.rs:502 | есть | с Telegram не проверялось | – | платное |
| Создание бота в клиенте | boxes/peers/create_managed_bot_box.cpp:135 | — | невозможно | нет в TDLib 1.8.61: в TDLib есть только список своих ботов getOwnedBots (api.tl:13458); эталон: bots.createBot (boxes/peers/create_managed_bot_box.cpp:409) | – | редкое |
| HTML-виджеты ботов в сообщениях | history/view/media/history_view_html_widget.h:36, info/profile/info_profile_bot_widget_page.cpp:540 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет виджетов (в api.tl нет widget); эталон: messages.getBotWidgetQueryAnswer (tgw/tgw_bridge.cpp:152) | – | редкое |

## Платежи

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Сообщение-счёт: товар, цена, кнопка оплаты | history/view/media/history_view_invoice.cpp:74 | telegram/td/content.rs:282, stars/post.rs:154, stars/post.rs:169 | есть | – | – | платное |
| Окно оплаты: позиции, итог, продавец | payments/ui/payments_form_summary.cpp:84, 370 | bots/pay.rs:1152, bots/pay.rs:1286 | есть | – | – | платное |
| Ввод карты: свои формы Stripe и SmartGlocal | payments/ui/payments_edit_card.cpp:307, payments/payments_form.cpp:875, 897 | stars/card.rs:291, bots/pay.rs:920, bots/pay.rs:1134 | есть | – | – | платное |
| Данные покупателя и адрес доставки | payments/ui/payments_edit_information.cpp:132, payments/payments_form.cpp:1009 | bots/pay.rs:846, bots/pay.rs:1268 | есть | – | – | платное |
| Способы доставки | payments/ui/payments_panel.cpp:379, payments/payments_form.cpp:1341 | bots/pay.rs:1189, bots/pay.rs:846 | есть | – | – | платное |
| Чаевые | payments/ui/payments_panel.cpp:396 | bots/pay.rs:1331, bots/pay.rs:805 | есть | – | – | платное |
| Сохранённая карта и пароль для оплаты | payments/payments_checkout_process.cpp:881, payments/payments_form.cpp:1301 | bots/pay.rs:995, bots/pay.rs:1016, bots/pay.rs:1225 | есть | – | – | платное |
| Другие способы оплаты провайдера | payments/payments_form.cpp:794 | bots/pay.rs:780 | есть | – | – | платное |
| Подтверждение банка (3-D Secure) | payments/payments_checkout_process.cpp:435 | bots/pay.rs:1045 | есть | – | – | платное |
| Условия оплаты и доверие боту | payments/ui/payments_panel.cpp:730, 756 | bots/pay.rs:1413, bots/pay.rs:822 | есть | – | – | платное |
| Чек после оплаты | payments/payments_form.cpp:553, payments/ui/payments_panel.cpp:266 | bots/pay.rs:625, stars/ledger.rs:460 | есть | – | – | платное |
| Оплата звёздами: подтверждение | boxes/send_credits_box.cpp:207, 383 | stars/sheet.rs:502, bots/pay.rs:526 | есть | – | – | платное |
| Счёт по ссылке и из мини-приложения | core/local_url_handlers.cpp:1942, ui/chat/attach/attach_bot_webview.cpp:2494 | telegram/requests.rs:771, bots/pay.rs:472 | есть | – | – | платное |
| Сообщения «оплата прошла» и «возврат» | history/history_item.cpp:8820 | telegram/td/content.rs:501, telegram/events.rs:208 | есть | – | – | платное |
| Возврат платежа владельцем бота | window/window_peer_menu.cpp:4736 | stars/messages.rs:384, stars/messages.rs:362 | есть | – | – | редкое |

## Звёзды

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Раздел «Звёзды»: баланс | settings/sections/settings_credits.cpp:210, 638 | stars/ledger.rs:700, stars/mod.rs:163 | есть | – | – | платное |
| Покупка звёзд пакетами | settings/settings_credits_graphics.cpp:720 | stars/topup.rs:145, stars/topup.rs:205 | есть | – | – | платное |
| История операций и карточка операции | settings/sections/settings_credits.cpp:353, settings/settings_credits_graphics.cpp:1865 | stars/ledger.rs:760, stars/ledger.rs:875 | есть | – | – | платное |
| Подписки за звёзды: список, отмена, возобновление | settings/sections/settings_credits.cpp:273, settings/settings_credits_graphics.cpp:2474 | stars/ledger.rs:834, stars/ledger.rs:1044 | есть | – | – | платное |
| Окно «не хватает звёзд» с пополнением | settings/settings_credits_graphics.cpp:3361 | stars/topup.rs:108, stars/topup.rs:205 | есть | – | – | платное |
| Подарить звёзды | boxes/gift_credits_box.cpp:234, settings/sections/settings_credits.cpp:1082 | stars/topup.rs:133, stars/topup.rs:138 | есть | – | – | платное |
| Платные медиа: просмотр и покупка | boxes/send_credits_box.cpp:152, history/view/media/history_view_media.cpp:424 | stars/post.rs:66, stars/post.rs:103, stars/post.rs:182, stars/sheet.rs:502 | есть | – | – | платное |
| Платные медиа: отправка с ценой | menu/menu_send.cpp:865, boxes/send_files_box.cpp:1479 | stars/media.rs:105, stars/media.rs:55 | есть | – | – | платное |
| Платные реакции: отправка, топ, анонимность | payments/payments_reaction_process.cpp:209, payments/ui/payments_reaction_box.cpp:574 | stars/react.rs:138, stars/react.rs:219, stars/react.rs:281 | есть | – | – | платное |
| Платные сообщения: цена, подтверждение, отмена платы | history/history_item_helpers.cpp:440, window/window_peer_menu.cpp:2199 | stars/messages.rs:102, messages/later.rs:47, stars/messages.rs:303 | есть | – | – | платное |
| Вывод звёзд и статистика звёзд | settings/sections/settings_credits.cpp:967, 1064 | stars/earn.rs:404, stars/earn.rs:250 | частично | нет полосы выбора отрезка под графиком; вывод только через Fragment; на настоящем аккаунте не проверено | S | платное |
| Баланс TON в настройках | settings/sections/settings_credits.cpp:208, 580 | settings/window/main_page.rs:491, stars/ledger.rs:700 | есть | – | – | платное |
| Ссылки на раздел звёзд и пополнение | core/local_url_handlers.cpp:1966, 1982 | telegram/deep.rs:186, settings/window/links.rs:133, stars/topup.rs:116 | есть | – | – | платное |

## Подарки

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Сообщение о подарке в чате | history/view/media/history_view_premium_gift.cpp:102, history/view/media/history_view_unique_gift.cpp:512 | gifts/card.rs:19, gifts/words.rs, gifts/note.rs:70 | есть | карточка с лентой, подписью и «Посмотреть», окно подаренных Premium, звёзд и TON; полученная ссылка с Premium открывает окно кода (premium/code.rs); блёсток на кнопке нет | – | платное |
| Каталог подарков и выбор получателя | boxes/star_gift_box.cpp:880, 2013 | gifts/shop.rs:401, gifts/shop.rs:395 | частично | каталог с вкладками «Все» и «Коллекционные», выбор из контактов; нет вкладки «Мои» (передача своего прямо из каталога) и блока дней рождения в выборе (boxes/star_gift_box.cpp:882) | S | платное |
| Отправка подарка: текст, анонимность, оплата | boxes/star_gift_box.cpp:5047 | gifts/shop.rs:359, gifts/deal.rs:269 | есть | на настоящем аккаунте не проверено | – | платное |
| Подарить Premium | boxes/star_gift_box.cpp:1755, window/window_peer_menu.cpp:1742 | gifts/shop.rs:488, gifts/shop.rs:359, bots/pay.rs:472 | частично | только за деньги: оплата звёздами (`giftPremiumWithStars`) в TDLib 1.8.61 доступна одним ботам; нескольким сразу подарить нельзя | S | платное |
| Полученные подарки: список, отбор, порядок | info/peer_gifts/info_peer_gifts_widget.cpp:1827, 2712 | gifts/shelf.rs:536, gifts/shelf.rs:448 | частично | сетка, отбор, порядок по дате и цене, закрепление; закреплённые нельзя переставить перетаскиванием (`setPinnedGifts`) | S | платное |
| Карточка подарка: показать, скрыть, обменять на звёзды, закрепить | settings/settings_credits_graphics.cpp:212, 1196, 2331 | gifts/view.rs:378, gifts/deal.rs:600 | есть | – | – | платное |
| Коллекционный подарок: модель, фон, символ, владелец, цена | boxes/gift_premium_box.cpp:552, 1561, 2297 | gifts/view.rs:552, gifts/look.rs:89 | частично | нет строки «выпущено каналом», оценки рынка по нажатию (`getUpgradedGiftValueInfo`), вывода в блокчейн через Fragment (`getUpgradedGiftWithdrawalUrl`); узор красится по маленькой картинке символа | S | платное |
| Улучшение подарка с просмотром вариантов | boxes/star_gift_box.cpp:3494, boxes/star_gift_preview_box.cpp:1159 | gifts/rise.rs:304, gifts/rise.rs:383 | есть | смена примеров раз в три секунды без перехода; на настоящем аккаунте не проверено | – | платное |
| Передача подарка другому | boxes/transfer_gift_box.cpp:180, 1045 | gifts/trade.rs:300 | есть | на настоящем аккаунте не проверено | – | платное |
| Продажа: цена, рынок с отбором, покупка | boxes/star_gift_box.cpp:3095, boxes/star_gift_resale_box.cpp:260 | gifts/trade.rs:498, gifts/market.rs:199, gifts/trade.rs:331 | частично | порядок переключается нажатием, а не списком; нет поиска по признакам внутри фильтра. За Toncoin покупается только то, что за звёзды не продают | S | платное |
| Предложения о покупке подарка | boxes/star_gift_box.cpp:3346, boxes/transfer_gift_box.cpp:1720 | gifts/trade.rs:436, gifts/trade.rs:384, gifts/words.rs | есть | на настоящем аккаунте не проверено | – | платное |
| Аукционы подарков | boxes/star_gift_auction_box.cpp:835, core/local_url_handlers.cpp:1974 | gifts/auction.rs:437, gifts/auction.rs:560 | частично | сведения, ставка и её повышение, места, выигранное, ссылка; сумма вводится числом, а не ползунком; нет полосы идущих аукционов над чатами (`updateActiveGiftAuctions`) и вопроса о смене получателя отдельным окном: предупреждение стоит над кнопкой ставки | M | платное |
| Крафт подарков | boxes/star_gift_craft_box.cpp:1559 | gifts/craft.rs:182 | частично | выбор до четырёх своих, шанс, что останется от вида, итог; нет сцены с горном, покупки недостающих с рынка прямо в окне и списка моделей крафта | M | платное |
| Подарок как статус («носить») | boxes/star_gift_box.cpp:2838 | gifts/view.rs:493, stickers/status.rs:82, kit/badges.rs:38 | есть | – | – | платное |
| Коллекции подарков | info/peer_gifts/info_peer_gifts_widget.cpp:1042, info/peer_gifts/info_peer_gifts_collections.cpp:37 | gifts/shelf.rs:389, gifts/shelf.rs:487 | частично | создать, переименовать, удалить, переставить, добавить и убрать подарок; порядок подарков внутри коллекции не меняется, ссылкой на коллекцию не поделиться | S | платное |
| Уведомления о подарках каналу | info/peer_gifts/info_peer_gifts_widget.cpp:2651 | gifts/shelf.rs:312 | есть | на экране строка не видна: в примере свой канал с подарками не открывается | – | платное |
| Ссылка на подарок | core/local_url_handlers.cpp:1970 | telegram/deep.rs:125, gifts/view.rs:327 | частично | открывается и копируется; нет окна «Поделиться» | S | платное |
| Тема чата из подарка | settings/settings_credits_graphics.cpp:1284 | gifts/trade.rs:342, chats/wall.rs:186 | есть | узор из символов подарка на фоне не рисуется | – | платное |
| Подарки в блокчейне: покупка, продажа, вывод | boxes/star_gift_onchain_buy_box.cpp:358, boxes/star_gift_onchain_sale_box.cpp:279, boxes/transfer_gift_box.cpp:547 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет операций в блокчейне (ближайшее — обычная перепродажа sendResoldGift, api.tl:14050); эталон: payments.buyStarGiftOnchain (boxes/star_gift_onchain_buy_box.cpp:1151). Вывод по ссылке возможен: getUpgradedGiftWithdrawalUrl (api.tl:14100) | – | платное |

## Premium

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Страница Premium: функции, цены, подписка | settings/sections/settings_premium.cpp:273, 742, 1580 | premium/page.rs:333, premium/page.rs:194, premium/page.rs:256 | есть | звезда без частиц и бликов; функции, которых TDLib 1.8.61 не называет (запрет копирования, теги папок), не перечислены; оплата на настоящем аккаунте не проверялась | – | платное |
| Показ функции Premium (карусель) | boxes/premium_preview_box.cpp:105, 1256 | premium/page.rs:399 | частично | листается стрелками, но вместо роликов телефона показан знак функции; нет отдельных показов стикеров и реакций (boxes/premium_preview_box.cpp:147) | S | платное |
| Окна лимитов: каналы, закрепы, ссылки, папки, подпись, файл, аккаунты | boxes/premium_limits_box.cpp:535, 573, 666, 987, 1060, 1140 | premium/limits.rs:228, premium/limits.rs:194, premium/limits.rs:218 | частично | нет окна про число аккаунтов: предел остаётся пять для всех; большой файл проверяется при отправке, а не при выборе | S | платное |
| Подсказки «нужен Premium» на месте | ui/boxes/show_or_premium_box.cpp:83, boxes/premium_preview_box.cpp:1256 | premium/page.rs:389 | есть | в расшифровке голосовых остаётся строка текста | – | платное |
| Значок Premium у имён | info/profile/info_profile_badge.cpp:96 | kit/badges.rs:93 | есть | – | – | вид |
| Эмодзи-статус: выбор и снятие | info/profile/info_profile_emoji_status_panel.cpp:40, window/window_main_menu.cpp:115 | stickers/status.rs:82, stickers/status.rs:180 | есть | свои коллекционные подарки стоят первыми в списке; на настоящем аккаунте не проверено | – | платное |
| Подарочный код Premium: окно, активация, ссылка | boxes/gift_premium_box.cpp:882, 954, core/local_url_handlers.cpp:667 | premium/code.rs:209, premium/code.rs:134, telegram/deep.rs:253 | есть | нет фейерверка после активации; отправка ссылки через окно выбора чата; с Telegram не проверялось | – | платное |
| Розыгрыш: карточка в чате | history/view/media/history_view_giveaway.cpp:104 | premium/giveaway.rs:431, premium/giveaway.rs:387 | есть | подарок и хлопушка картинкой, а не анимацией | – | платное |
| Розыгрыш: «участвую ли я» | boxes/gift_premium_box.cpp:1123 | premium/giveaway.rs:321, premium/giveaway.rs:367 | есть | – | – | платное |
| Расшифровка голосовых: бесплатные попытки и Premium | history/view/history_view_transcribe_button.cpp:411 | media/speech.rs:39, media/speech.rs:63 | есть | – | – | платное |
| Перевод целого чата (полоса сверху) | history/view/history_view_translate_bar.cpp:1 | messages/translate_chat.rs:230, messages/translate_chat.rs:308, messages/translate_chat.rs:370 | есть | каналы с автопереводом сами не переводятся, только по нажатию; в сообщении о скрытии нет кнопки «Отменить», полоса возвращается из меню чата; с Telegram не проверялось | – | платное |
| Ссылки на предложение Premium и подарок нескольким | core/local_url_handlers.cpp:1946, 1950 | telegram/deep.rs:252 | частично | ссылка на подарок нескольким (premium_multigift) уходит в браузер: окна подарка нескольким нет | S | платное |

## Telegram Business

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Страница Telegram Business | settings/sections/settings_business.cpp:102, 627 | business/mod.rs:701, settings/window/main_page.rs:537 | есть | вместо монеты звезда страницы Premium | – | платное |
| Часы работы: настройка | settings/business/settings_working_hours.cpp:591 | business/hours.rs:374, business/hours.rs:454, business/hours.rs:429 | есть | сохраняет кнопка, а не уход со страницы; с Telegram не проверялось | – | платное |
| Местоположение: настройка | settings/business/settings_location.cpp:100 | business/place.rs:69, business/place.rs:49 | частично | точка задаётся координатами или ссылкой на карту, выбора на карте нет; с Telegram не проверялось | M | платное |
| Приветственное сообщение | settings/business/settings_greeting.cpp:112 | business/auto.rs:136, business/recipients.rs:200, business/recipients.rs:90 | есть | с Telegram не проверялось | – | платное |
| Сообщение об отсутствии | settings/business/settings_away_message.cpp:208 | business/auto.rs:136, business/auto.rs:92 | есть | с Telegram не проверялось | – | платное |
| Быстрые ответы: список, правка, отправка | settings/business/settings_quick_replies.cpp:59, settings/business/settings_shortcut_messages.cpp:432 | business/replies.rs:702, business/replies.rs:842, business/replies.rs:683, messages/hints.rs:230 | частично | файл уходит в ответ сразу, без окна с подписью; вставки картинки из буфера и перетаскивания нет; с Telegram не проверялось | S | платное |
| Чат-боты компании: подключение и права | settings/business/settings_chatbots.cpp:660 | business/bots.rs:272, business/bots.rs:37, business/bots.rs:73 | есть | группы прав не сворачиваются; с Telegram не проверялось | – | платное |
| Ссылки на чат: создание, счётчик переходов, QR | settings/business/settings_chat_links.cpp:713 | business/links.rs:106, business/links.rs:235, business/links.rs:175 | есть | у окна QR общий заголовок; с Telegram не проверялось | – | платное |
| Переход по бизнес-ссылке с готовым текстом | core/local_url_handlers.cpp:1726 | telegram/deep.rs:58 | есть | – | – | платное |
| Вступление в пустом чате: настройка | settings/business/settings_chat_intro.cpp:515 | business/intro.rs:82, business/intro.rs:47 | есть | с Telegram не проверялось | – | платное |
| Вступление компании в пустом чате: показ | history/view/history_view_about_view.cpp:275 | chats/greet.rs:140, chats/greet.rs:172, chats/greet.rs:132 | есть | – | – | платное |
| Реклама в чатах: выключатель для Business | settings/sections/settings_business.cpp:307 | ads/mod.rs:465, business/mod.rs:781 | есть | с настоящим клиентом не проверялось, только в примере | – | платное |

## Предложенные посты и личные сообщения каналов

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Написать каналу (читатель) | window/window_peer_menu.cpp:1102, history/history_widget.cpp:3171 | groups/letters.rs:108, chats/chat_menu.rs:164 | есть | – | – | редкое |
| Диалоги с читателями для админа канала | history/view/history_view_chat_section.cpp:1617, history/view/history_view_subsection_tabs.cpp:1 | groups/letters.rs:116, groups/letters.rs:162 | частично | окно со списком вместо вкладок сбоку; нет блокировки автора (window/window_peer_menu.cpp:1041), отметки непрочитанным, удаления диалога | M | редкое |
| Предложить пост: цена и дата | history/view/controls/history_view_suggest_options.cpp:353, 935 | suggest/sheet.rs:146, :406, suggest/mod.rs:413 | есть | с настоящим клиентом не проверялось, только в примере | – | платное |
| Принять, отклонить, изменить предложенный пост | api/api_suggest_post.cpp:156, 324, 636 | suggest/sheet.rs:297, :346, suggest/mod.rs:462, :574 | есть | с настоящим клиентом не проверялось, только в примере | – | платное |
| Сообщения о решении по предложенному посту | history/view/media/history_view_suggest_decision.cpp:146 | suggest/said.rs:25, suggest/view.rs:28 | есть | с настоящим клиентом не проверялось, только в примере | – | платное |

## Реклама и партнёрские программы

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Рекламные сообщения в каналах и ботах | data/components/sponsored_messages.cpp:338, 752 | ads/mod.rs:263, ads/view.rs:145, :279 | есть | нет узора из эмодзи на фоне; с настоящим клиентом не проверялось, только в примере | – | платное |
| Меню рекламы: о рекламе, пожаловаться, скрыть | menu/menu_sponsored.cpp:506, boxes/about_sponsored_box.cpp:27 | ads/menu.rs:70, :181 | есть | с настоящим клиентом не проверялось, только в примере | – | платное |
| Реклама в поиске и в видео | data/components/sponsored_messages.cpp:362, 498 | ads/found.rs:45, media/viewer_ads.rs:131 | есть | с настоящим клиентом не проверялось, только в примере | – | редкое |
| Партнёрская программа: настройка владельцем | info/bot/starref/info_bot_starref_setup_widget.cpp:542 | — | нет | – | M | платное |
| Партнёрские программы: каталог, участие, своя ссылка | info/bot/starref/info_bot_starref_join_widget.cpp:344, info/bot/starref/info_bot_starref_common.cpp:428 | — | нет | – | M | платное |

## TON, кошелёк, Passport, импорт

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Занятое имя: подсказка о покупке на Fragment | boxes/username_box.cpp:430 | groups/manage/mod.rs:302 | частично | только строка «Это имя продаётся на fragment.com», без ссылки на покупку | S | редкое |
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
