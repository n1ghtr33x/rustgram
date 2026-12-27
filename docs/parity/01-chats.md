# Чаты, папки, поиск, темы групп, «Избранное»

Покрыто: строка чата и список чатов (счётчики, значки, черновики, закрепление, архив, меню по правой кнопке), папки (создание, правка, ссылки, метки, порядок, расположение), глобальный поиск и поиск в чате, темы групп, «Избранное» (разделы, метки), секретные чаты, экспорт истории, создание группы и канала, главное меню, клавиши перехода по чатам. Эталон пройден по `dialogs/*`, `window/window_peer_menu.cpp`, `window/window_main_menu.cpp`, `window/window_filters_menu.cpp`, `boxes/filters/*`, `api/api_chat_filters.cpp`, `export/view/*`, `boxes/add_contact_box.cpp`, `boxes/peers/edit_forum_topic_box.cpp`, `settings/sections/settings_folders.cpp`, `core/shortcuts.cpp` и по ключам `lng_*`. Rustgram прочитан по `chats/*`, `search/*`, `ui/chat_list.rs`, `people/profile.rs` (меню), `app/keys.rs`, `groups/manage/*` (создание, темы), `settings/window/main_page.rs`. Только чтение кода: ничего не запускалось, поэтому поведение на живом аккаунте (порядок обновлений TDLib, ошибки лимитов) не проверено. Не разбирались: сами сообщения внутри тем и разделов, содержимое HTML-экспорта эталона построчно (`export/output/export_output_html.cpp`, 6843 строки), раздел «Новости» и «Сообщества» эталона (в TDLib 1.8.61 для них нет методов), личные сообщения каналов (монофорум), доступность для экранных дикторов (`dialogs_inner_widget_accessibility.cpp`). Пути эталона даны от `Telegram/SourceFiles`, пути Rustgram от `src`.

## Строка чата в списке

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Аватар: фото или цветной круг с инициалами | dialogs/ui/dialogs_layout.cpp:543 | ui/chat_list.rs:659-668; ui/widgets.rs:22-39 | есть | – | – | вид |
| Размеры строки: высота 62, фото 46, текст с 68, строки на 10 и 34 | dialogs/dialogs.style:91-103 | ui/chat_list.rs:647-653, 706-709, 780-783 | есть | – | – | вид |
| Особые аватары и имена: «Избранное» (закладка), «Ответы», «Коды подтверждения» | dialogs/ui/dialogs_layout.cpp:508-529, 940-947 | chats/rows.rs:29-98; ui/chat_list.rs:772-783, 842 | есть | – | – | вид |
| Видео-аватар, который проигрывается в списке | dialogs/ui/dialogs_video_userpic.cpp:1 | – | нет | Анимированные фото профиля в списке не проигрываются. Не начато: chatPhotoInfo.has_animation приходит, но сам файл есть только в chatPhoto.animation (getUserFullInfo, getSupergroupFullInfo) | M | вид |
| Скруглённый квадрат вместо круга у групп с темами | boxes/moderate_messages_box.cpp:300 (значение Ui::ForumUserpicRadiusMultiplier в подмодуле lib_ui, не скачан; по памяти 0.3) | ui/chat_list.rs:662-664 | есть | – | – | вид |
| Кольцо историй вокруг аватара | dialogs/dialogs_row.cpp:697-745 | ui/chat_list.rs:360-363 | есть | – | – | вид |
| Зелёная точка «в сети» у личных чатов | dialogs/dialogs_row.cpp:673-688; dialogs/dialogs.style:185-188 | ui/chat_list.rs:670-683 | есть | – | – | вид |
| Значок идущего видеочата на аватаре группы | dialogs/dialogs_row.cpp:476; dialogs/dialogs.style:190-191 | chats/rows.rs:180-188; telegram/td/updates.rs:478, 581 | частично | Кружок с тремя полосками есть (вид покоя). Полоски не двигаются, когда в чате говорят. Среди chatAction* действия «говорит» нет (tdlib-rs tl/api.tl:5565-5607), но признак есть в звонке: groupCallRecentSpeaker.is_speaking в groupCall.recent_speakers (api.tl:6307, 6343), обновление updateGroupCall (api.tl:9870); звонок чата берётся по videoChat.group_call_id через getGroupCall. Не проверено, приходит ли обновление до входа в звонок | S | повседневное |
| Значок таймера автоудаления на аватаре | dialogs/dialogs_row.cpp:174-204, 483; dialogs/dialogs.style:202-206 | chats/rows.rs:101-153, 189-220 | частично | Кольцо и срок есть. Подложка — тёмный круг msgDateImgBg, а не размытая и затемнённая часть фото (BlurredDarkenedPart) | S | вид |
| Звезда платной подписки на канал на аватаре | dialogs/dialogs_row.cpp:165-171, 477, 584-592 | chats/rows.rs:175-179; chats/list.rs:69-92 | частично | Вместо значка звёзд с вырезом по форме стоит эмодзи ⭐ в круглом вырезе; читается только первая страница getStarSubscriptions; на настоящем аккаунте не проверено | S | платное |
| Значок типа чата перед названием: группа, канал, бот, форум | dialogs/ui/dialogs_layout.cpp:1123-1158 | ui/chat_list.rs:686-693, 819-826 | есть | – | – | вид |
| Значки после названия: проверен, Premium, эмодзи-статус, scam/fake | dialogs/ui/dialogs_layout.cpp:896-931 | ui/chat_list.rs:363, 736; kit/badges.rs:58-98 | есть | – | – | вид |
| Значок «без звука» после названия | dialogs/ui/dialogs_layout.cpp:972-1007 | ui/chat_list.rs:737-745 | есть | – | – | вид |
| Время, день недели или дата последнего сообщения | dialogs/ui/dialogs_layout.cpp:438-449 | ui/chat_list.rs:769-775; telegram/model.rs:725-737 | есть | – | – | вид |
| Галочки своего сообщения: отправляется, отправлено, прочитано, ошибка | dialogs/ui/dialogs_layout.cpp:857-884 | ui/chat_list.rs:747-768 | есть | – | – | вид |
| Текст последнего сообщения с автором («Вы:», имя в группе) | dialogs/ui/dialogs_message_view.cpp:613-640; history/history_item.cpp:5137-5150 | ui/chat_list.rs:710-725, 945-964; telegram/model.rs:380-396 | есть | – | – | повседневное |
| Мини-картинки фото и видео в тексте строки | dialogs/ui/dialogs_message_view.cpp:202-211, 337; dialogs/dialogs.style:498-502 | chats/rows.rs:338-382; ui/chat_list.rs:946-948 | есть | – | – | вид |
| Спойлеры и коды входа в строке скрыты | dialogs/ui/dialogs_message_view.cpp:195, 339-341 | chats/rows.rs:257-299, 384-465 | есть | – | – | повседневное |
| Свои (кастомные) эмодзи в тексте строки | dialogs/ui/dialogs_message_view.cpp:164-200 | ui/chat_list.rs:360, 806; ui/pictures.rs:257 | есть | – | – | вид |
| «Черновик:» с текстом вместо последнего сообщения | dialogs/ui/dialogs_layout.cpp:716-727 | ui/chat_list.rs:624, 633-638; chats/drafts.rs:231-241 | есть | – | – | повседневное |
| «печатает…» и другие действия собеседника в строке | dialogs/ui/dialogs_layout.cpp:74, 711 | ui/chat_list.rs:639-644, 808; messages/typing.rs:28-45, 80-83 | есть | – | – | повседневное |
| Счётчик непрочитанных, серый у чатов без звука | dialogs/ui/dialogs_layout.cpp:218-231 | ui/chat_list.rs:824-831 | есть | – | – | повседневное |
| Пустой кружок «помечено непрочитанным» | dialogs/ui/dialogs_layout.cpp:218-231 | ui/chat_list.rs:825; chats/chat_menu.rs:335-345 | есть | – | – | повседневное |
| Значок упоминания «@» | dialogs/ui/dialogs_layout.cpp:241-270 | ui/chat_list.rs:810-823 | есть | – | – | повседневное |
| Значок непрочитанной реакции (сердце) | dialogs/ui/dialogs_layout.cpp:241-270 | ui/chat_list.rs:886-897; chats/rows.rs:224-226 | есть | – | – | повседневное |
| Значок непрочитанного голоса в опросе | dialogs/ui/dialogs_layout.cpp:271-281 | – | невозможно | нет в TDLib 1.8.61: в TDLib нет счётчика непрочитанных голосов: у chat только unread_mention_count и unread_reaction_count (api.tl:3255); эталон: messages.getUnreadPollVotes (api/api_unread_things.cpp:205) | – | редкое |
| Булавка у закреплённого чата без непрочитанных | dialogs/ui/dialogs_layout.cpp:233-240 | ui/chat_list.rs:832-834 | есть | – | – | вид |
| Кнопка «Открыть» у ботов с главным мини-приложением | dialogs/ui/dialogs_layout.cpp:107-156; dialogs/dialogs_inner_widget.cpp:1992-2029 | chats/rows.rs:229-247; ui/chat_list.rs:902-911; chats/list.rs:57-67 | есть | – | – | редкое |
| Строка форума: последние темы и клик по теме сразу открывает её | dialogs/ui/dialogs_topics_view.cpp:195-262; dialogs/dialogs.style:119-125 | chats/forum.rs:228-313; ui/chat_list.rs:748-758, 970-988 | частично | Строка 80 с темами и переход в тему последнего сообщения есть. Вогнутый угол между плашкой темы и плашкой сообщения не скругляется, волны нажатия в плашке нет | S | повседневное |
| Метки папок под текстом строки | dialogs/ui/dialogs_layout.cpp:1040; dialogs/dialogs.style:114-118, 158-161 | chats/labels.rs:130-172; ui/chat_list.rs:679-684, 990 | частично | Высоты 72 и 96, место метки 52 и 77, шрифт 10 по эталону. Цвет метки берётся из historyPeerNNameFg, а в эталоне это color2 аватара (нужна функция в kit/theme.rs); ширина для «+N» оценивается по числу букв | S | вид |
| Подсветка открытого чата, наведение, волна при нажатии | dialogs/dialogs_row.cpp:335-382 | ui/chat_list.rs:654-659 | есть | – | – | вид |
| Метка «спонсор прокси» или «PSA» у закреплённого сверху чата и пункт «Скрыть» | dialogs/ui/dialogs_layout.cpp:592-603; window/window_peer_menu.cpp:524-538 | telegram/td/content.rs:718-725; chats/rows.rs:250-255; chats/chat_menu.rs:74-78; chats/list.rs:94-113 | частично | Метка, текст новости и пункт «Скрыть новость» есть. Свои названия видов PSA (ключи cloud_lng_badge_psa_*) не читаются; на настоящем аккаунте не проверено | S | редкое |

## Список чатов: поведение

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Закрепить и открепить чат | window/window_peer_menu.cpp:556-596 | chats/chat_menu.rs:84-92, 313-332 | есть | – | – | повседневное |
| Порядок закреплённых чатов перетаскиванием | dialogs/dialogs_inner_widget.cpp:3129-3190 | chats/order.rs:39; chats/moving.rs:380-491; ui/chat_list.rs:802 | есть | – | – | повседневное |
| Сдвиг соседних строк при перетаскивании, плавное удаление строки | dialogs/dialogs_inner_widget.cpp:3342; dialogs/dialogs_removed_row_slide.cpp:1 | chats/moving.rs:171, 343, 414; ui/chat_list.rs:725 | есть | – | – | вид |
| Окно лимита закреплённых с предложением Premium | window/window_peer_menu.cpp:443; boxes/premium_limits_box.cpp:934 | chats/chat_menu.rs:318-323 | частично | При отказе показана только общая ошибка «Не удалось закрепить чат» | S | платное |
| Строка «Архив» вверху списка: имена чатов и счётчик | dialogs/ui/dialogs_layout.cpp:343-372 | ui/chat_list.rs:267-329, 516-518 | есть | – | – | повседневное |
| Открыть архив и вернуться | dialogs/dialogs_widget.cpp:2332 | ui/chat_list.rs:324-328, 484-506 | есть | – | – | повседневное |
| Свернуть архив в узкую строку и развернуть | window/window_peer_menu.cpp:2125-2134; dialogs/dialogs_inner_widget.cpp:2073-2110; dialogs/ui/dialogs_layout.cpp:1462 | chats/list.rs:268-342; ui/chat_list.rs:563-569; app/layout.rs:30-31, 137 | есть | – | – | повседневное |
| Убрать архив в главное меню и вернуть в список | window/window_peer_menu.cpp:2135-2152; window/window_main_menu.cpp:487-523 | people/profile.rs:1219-1226 | частично | Пункт «Архив» в меню есть всегда, строку из списка убрать нельзя | S | редкое |
| Меню архива: прочитать всё, настройки, «как это работает» | window/window_peer_menu.cpp:2154-2181; menu/menu_mark_as_read.cpp:36, 216-227 | chats/list.rs:315-356; groups/manage/sure.rs:87-95, 193-205 | частично | В меню есть «Свернуть / Показать» и «Прочитать все чаты» (с вопросом, когда непрочитанных сообщений больше 1000). Нет пунктов «Перенести в главное меню», «Настройки архива», «Как это работает» | S | редкое |
| Настройки архива: держать в архиве чаты без звука и чаты из папок, новые от незнакомых | settings/sections/settings_advanced.cpp:1936-1995; settings/sections/settings_privacy_security.cpp:472-497 | settings/window/privacy.rs:286-300, 522 | частично | Есть только «новые чаты от незнакомых в архив»; двух других переключателей нет | S | редкое |
| Архивировать чат и вернуть, с уведомлением | window/window_peer_menu.cpp:864-896, 4279-4280 | chats/chat_menu.rs:74-83, 299-311 | есть | – | – | повседневное |
| Пометить прочитанным и непрочитанным | window/window_peer_menu.cpp:743-776 | chats/chat_menu.rs:200-206, 335-359 | есть | – | – | повседневное |
| Меню чата по правой кнопке | window/window_peer_menu.cpp:1954-1989 | chats/chat_menu.rs:28-297; ui/chat_list.rs:372-377 | есть | – | – | повседневное |
| Открыть чат в отдельном окне (пункт меню, Ctrl+клик), предложение восстановить окна | window/window_peer_menu.cpp:778-849; dialogs/ui/restore_windows_offer.cpp:40-68 | – | нет | Окно одно; отдельных окон для чата, архива, темы нет | L | повседневное |
| Выбор нескольких чатов и действия над ними: папки, прочитать, звук, архив, закрепить, очистить, удалить | dialogs/dialogs_selection.cpp:391-789; window/window_peer_menu.cpp:1979-1983 | – | нет | Режима выбора чатов нет | L | повседневное |
| Быстрое действие свайпом по строке или средней кнопкой (выбирается в настройках) | dialogs/dialogs_quick_action.cpp:239-259; settings/sections/settings_chat.cpp:861-868 | chats/quick.rs:142, 222, 284, 315; chats/swipe.rs:195; app/layout.rs:287 | частично | Значки неподвижные (в эталоне `swipe_action/*.tgs`); в сообществах нет «Убрать из сообщества» | S | редкое |
| Предпросмотр чата без открытия (удержание на аватаре, Ctrl+]) | dialogs/dialogs_inner_widget.cpp:2867, 4527-4540; window/window_chat_preview.h:22 | – | нет | Окошка предпросмотра нет | L | редкое |
| Перетащить файлы, текст или сообщения на чат в списке | dialogs/dialogs_widget.cpp:3837-4023; dialogs/dialogs_inner_widget.cpp:5169 | – | нет | Файлы принимает только окно целиком в открытый чат (ui/frame.rs:328) | M | повседневное |
| Узкий список из одних аватаров со счётчиками | dialogs/ui/dialogs_layout.cpp:302-318; dialogs/dialogs_widget.cpp:4736-4755 | ui/chat_list.rs:332, 457-474, 684-702; app/layout.rs:263-275, 363-366 | есть | – | – | вид |
| Ширина списка меняется перетаскиванием границы | window/window_session_controller.cpp:3072-3097; window/window.style:42-44 | app/layout.rs:14-16, 263-275, 386 | есть | – | – | вид |
| Подгрузка чатов при прокрутке до конца | dialogs/dialogs_widget.cpp:592-606; dialogs/dialogs_inner_widget.cpp:5304-5316 | chats/list.rs:121-174; telegram/td/loading.rs:223-241 | есть | – | – | повседневное |
| Заглушка-скелет, пока список грузится | dialogs/dialogs_loading_skeleton.cpp:32 | chats/list.rs:244-266 | частично | Серые заготовки строк показаны, пока идёт loadChats. С dialogs_loading_skeleton.cpp не сверено (переливов нет); в примере без сети не видно | S | вид |
| Пустой список: текст и кнопки («Новый контакт», «Изменить папку», «Создать тему») | dialogs/dialogs_inner_widget.cpp:5654-5724 | chats/list.rs:215-242 | частично | Текст в блоке 160, «Новое сообщение» в пустом списке и «Настроить папку» в пустой папке есть. Нет движущейся картинки no_chats и кнопки «Создать тему» в пустом форуме | S | вид |
| Состояние соединения внизу списка | dialogs/dialogs_widget.cpp:1546; window/window_connecting_widget.cpp:460-484 | ui/chat_list.rs:592-639; chats/list.rs:359-384 | частично | Плашка с кольцом и словами есть. Слова «Соединение...» видны всегда, а в эталоне только под курсором; пока ждут сети, нет счёта секунд «Повтор через N сек...» и ссылки «Повторить»; нет значка прокси | S | повседневное |
| Кнопка «наверх» в списке | dialogs/dialogs_widget.cpp:1088-1100, 1504-1544 | chats/list.rs:176-213 | есть | – | – | вид |
| Полоса загрузок внизу списка | dialogs/dialogs_widget.cpp:1442 | – | нет | Есть только окно «Загрузки» из меню (media/downloads.rs:72) | S | редкое |
| Кнопка-замок рядом с поиском, когда задан код-пароль | dialogs/dialogs_widget.cpp:539-560 | ui/chat_list.rs:456-474 | частично | Кнопка в поле поиска есть. Размеры стиля dialogsLock не сверены, на экране не проверена (в примере нет код-пароля) | S | вид |
| Лента историй над списком | dialogs/dialogs_widget.cpp:1593; dialogs/ui/dialogs_stories_list.cpp:187 | ui/chat_list.rs:479-481; stories/story.rs:452 | есть | – | – | повседневное |
| Плашка «сегодня день рождения» у контактов | dialogs/suggestions/suggestion_birthday_contacts.cpp:1 | people/strangers.rs:157-221; telegram/td/updates.rs:151-159 | есть | – | – | редкое |
| Плашка «новый вход, это вы?» | dialogs/ui/dialogs_top_bar_suggestion_content.cpp:261-290; dialogs/suggestions/suggestion_unreviewed_auth.cpp:1 | people/strangers.rs:224-271; telegram/td/updates.rs:454 | есть | – | – | редкое |
| Остальные плашки: укажите день рождения, поставьте фото, предложения Premium, мало звёзд, аукционы подарков | dialogs/suggestions/suggestion_birthday_setup.cpp:1; dialogs/suggestions/suggestion_userpic_setup.cpp:1; dialogs/suggestions/suggestion_premium_offer.cpp:1; dialogs/suggestions/suggestion_low_credits_subs.cpp:1 | – | нет | Предложения Telegram (suggested actions) не читаются | M | платное |
| Смена списка при переходе между папками и в архив с анимацией | dialogs/dialogs_widget.cpp:2617-2660 | ui/chat_list.rs:583-594 | есть | – | – | вид |
| Сообщества: несколько чатов одной строкой, «Разгруппировать» | dialogs/dialogs_community_chats_list.cpp:1; window/window_peer_menu.cpp:851-862 | – | невозможно | нет в TDLib 1.8.61: в TDLib нет сообществ (в api.tl нет ничего по словам communit, chat_group); эталон: communities.toggleCommunityCollapsedInDialogs (api/api_communities.cpp:228) | – | редкое |
| Раздел «Новости» | dialogs/dialogs_news_section.cpp:1; window/window_main_menu.cpp:770 | – | невозможно | нет в TDLib 1.8.61: в TDLib нет ленты новостей (в api.tl нет news, feed, for_you); эталон: feed.getFeed (api/api_news_feed.cpp:315) | – | редкое |

## Меню чата (правая кнопка и «⋮»)

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Уведомления: выключить на срок, на своё время, навсегда, выбрать звук, выключить только звук | menu/menu_mute.cpp:102-367 | chats/chat_menu.rs:109-123; messages/later.rs:412-445 | частично | Сроки только готовые (час, 8 часов, день, неделя, навсегда) и выбор звука; своего срока и «без звука, но с уведомлением» нет | S | повседневное |
| «Добавить в папку» с отметками папок | window/window_peer_menu.cpp:711-741; boxes/choose_filter_box.cpp:223-224 | chats/chat_menu.rs:93-98; chats/folders.rs:398-472 | есть | – | – | повседневное |
| Заблокировать не-контакт прямо из меню списка | window/window_peer_menu.cpp:962-1020, 1972-1976 | people/profile.rs:800-801 | частично | Блокировка есть только в меню профиля | S | редкое |
| Очистить историю, с выбором «также удалить для собеседника» | window/window_peer_menu.cpp:898-916 | chats/chat_menu.rs:17-25, 269-277, 362-392; kit/boxes.rs:565-586 | есть | – | – | повседневное |
| Удалить чат | window/window_peer_menu.cpp:918-932 | chats/chat_menu.rs:278-280 | есть | – | – | повседневное |
| Покинуть группу или канал | window/window_peer_menu.cpp:934-947 | chats/chat_menu.rs:282-288, 394-415 | есть | – | – | повседневное |
| Показать профиль | window/window_peer_menu.cpp:626-668 | chats/chat_menu.rs:244-246 | есть | – | – | повседневное |
| Набор пунктов меню «⋮» открытого чата | window/window_peer_menu.cpp:2006-2029 | chats/chat_menu.rs:124-234 | частично | Есть управление, статистика, видеочат, оформление, опрос, обсуждение, экспорт, голоса. Нет «Пожаловаться» (жалоба только из меню сообщения, messages/about.rs:181), «Перевести чат», «Создать список задач», «Запретить копирование», публикации истории канала | S | повседневное |

## Папки

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Полоса папок слева: значок, название, ширина 72 | window/window_filters_menu.cpp:575-700; window/window.style:237-246 | ui/chat_list.rs:45-196; ui/mod.rs:60 | есть | – | – | вид |
| Папки вкладками над списком, выбор «слева или сверху» в настройках | settings/sections/settings_folders.cpp:1136-1157; ui/widgets/chat_filters_tabs_strip.cpp:161 | ui/chat_list.rs:199-264, 477 | частично | Вкладки сверху появляются сами только в узком окне; выбрать расположение нельзя | S | вид |
| Вид кнопок папок: текст, значки, текст со значками | settings/sections/settings_folders.cpp:1179-1197; window/window.style:255-263 | – | нет | Вид один: значок с подписью слева, текст сверху | S | вид |
| Счётчик непрочитанных чатов на папке, серый если все без звука | window/window_filters_menu.cpp:670 | ui/chat_list.rs:37-43, 79-93, 225-228 | есть | – | – | повседневное |
| Меню папки: изменить, прочитать всё, удалить | window/window_filters_menu.cpp:788-843 | chats/folders.rs:154-215 | есть | – | – | повседневное |
| Порядок папок перетаскиванием в полосе и в настройках | window/window_filters_menu.cpp:484-498, 842-871 | chats/folders.rs:90-98, 170-182, 366-379 | частично | Вместо перетаскивания пункты «Переместить выше/ниже» в меню | S | повседневное |
| «Все чаты» можно поставить не первой (Premium) | window/window_filters_menu.cpp:372-390 | – | нет | «Все чаты» двигать нельзя (chats/folders.rs:90-98) | S | платное |
| Папки сверх лимита без Premium показаны с замком | window/window_filters_menu.cpp:383-430, 647-649 | – | нет | Замков нет | S | платное |
| Окно лимита папок и чатов в папке с предложением Premium | boxes/choose_filter_box.cpp:302, 370-387 | chats/folders.rs:356-363 | частично | Только общая ошибка «Не удалось сохранить папку» | S | платное |
| Создать папку: название до 12 знаков | boxes/filters/edit_filter_box.cpp:552, 615-633 | chats/folders.rs:245-269, 300-328 | есть | – | – | повседневное |
| Эмодзи в названии папки и «анимировать эмодзи» | boxes/filters/edit_filter_box.cpp:668-669 | chats/folders.rs:322-325 | частично | Свои эмодзи в названии сохраняются при правке, но вставить их или выключить анимацию нельзя | M | платное |
| Типы «в папке»: контакты, не контакты, группы, каналы, боты | boxes/filters/edit_filter_chats_list.cpp:300-307 | chats/folders.rs:47-53, 490-507 | есть | – | – | повседневное |
| Типы «кроме»: без уведомлений, прочитанные, из архива | boxes/filters/edit_filter_chats_list.cpp:308-310 | chats/folders.rs:54-58 | есть | – | – | повседневное |
| Выбор отдельных чатов «всегда» и «никогда» с поиском | boxes/filters/edit_filter_chats_list.cpp:499-532 | chats/folders.rs:67-88, 605-657 | есть | – | – | повседневное |
| Список выбранных чатов прямо в окне папки, с крестиком | boxes/filters/edit_filter_chats_preview.cpp:1 | chats/folders.rs:509-533 | частично | В окне только строка «Выбрано: N чатов», сам список открывается отдельной страницей | S | вид |
| Значок папки | boxes/filters/edit_filter_box.cpp:369-481 | chats/folders.rs:21-25, 535-561 | есть | – | – | вид |
| Цвет метки папки | boxes/filters/edit_filter_box.cpp:870-1029 | chats/folders.rs:562-584; chats/labels.rs:16 | есть | – | – | платное |
| Включить метки папок в списке чатов | settings/sections/settings_folders.cpp:1031-1109 | chats/labels.rs:32-43; settings/window/main_page.rs:367-372 | есть | – | – | платное |
| Страница настроек «Папки»: список с числом чатов, «Создать папку» | settings/sections/settings_folders.cpp:170-171, 607, 989 | settings/window/main_page.rs:328-365 | есть | – | – | повседневное |
| Рекомендованные папки с кнопкой «Добавить» | settings/sections/settings_folders.cpp:190, 873 | chats/folders.rs:218-242; settings/window/main_page.rs:373-408 | есть | – | – | редкое |
| Удаление папки в настройках кнопкой, «Восстановить» до сохранения | settings/sections/settings_folders.cpp:187, 495-500 | settings/window/main_page.rs:347-352, 364 | частично | Удаление только через правую кнопку, сразу и без «Восстановить» | S | редкое |
| Удалить папку с подтверждением | window/window_filters_menu.cpp:818-824; settings/sections/settings_folders.cpp:495 | chats/folders.rs:199-205, 381-395; kit/boxes.rs:815-816 | есть | – | – | повседневное |
| Перетащить чат из списка на папку | boxes/choose_filter_box.cpp:715-755; dialogs/dialogs_inner_widget.cpp:2385-2413 | – | нет | Чат в папку кладётся только через меню | M | редкое |
| Пометить все чаты папки прочитанными, с подтверждением | menu/menu_mark_as_read.cpp:36, 78-86, 197-235 | chats/folders.rs:185-197; chats/list.rs:344-356; groups/manage/sure.rs:87-95, 193-205 | есть | – | – | повседневное |
| Ссылка на папку: создать, выбрав чаты, с причинами, почему чат нельзя включить | boxes/filters/edit_filter_links.cpp:81-119, 769-806, 1079 | chats/folder_links.rs:97-145 | частично | В ссылку попадают все подходящие чаты разом; выбрать чаты и увидеть причины нельзя | S | редкое |
| Ссылка на папку: копировать, QR, поделиться, дать имя, удалить | boxes/filters/edit_filter_links.cpp:599-631 | chats/folder_links.rs:196-207 | частично | Есть копирование и удаление; QR, «поделиться» и имени ссылки нет | S | редкое |
| Список ссылок папки, в том числе из окна правки папки | boxes/filters/edit_filter_box.cpp:1065-1086 | chats/folder_links.rs:63-94, 166-218; chats/folders.rs:164-169 | есть | – | – | редкое |
| Чужая ссылка на папку: что внутри, выбор чатов, добавить | api/api_chat_filters.cpp:217-248, 537-540 | chats/folder_links.rs:221-293; telegram/requests.rs:703-705 | есть | – | – | редкое |
| Полоса «в общей папке N новых чатов» и их добавление | dialogs/dialogs_widget.cpp:1389-1440; api/api_chat_filters.cpp:218, 237 | – | нет | Новые чаты общей папки не запрашиваются | M | редкое |
| Удаление общей папки с выбором, из каких чатов выйти | api/api_chat_filters.cpp:220, 248, 537, 594 | chats/folders.rs:381-385 | частично | Папка удаляется, чаты всегда остаются, выбора нет | S | редкое |

## Глобальный поиск

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Поле поиска над списком и крестик очистки | dialogs/dialogs_widget.cpp:242, 4034-4045; dialogs/dialogs.style:315-318 | ui/chat_list.rs:421-456; search/global.rs:374-381 | есть | – | – | повседневное |
| Отбор своих чатов по мере ввода | dialogs/dialogs_inner_widget.cpp:4992-5057 | ui/chat_list.rs:21-35 | частично | Ищется только подстрока в названии; эталон ищет по началам слов, по имени пользователя и в другой раскладке | S | повседневное |
| Свои чаты и контакты, найденные сервером | dialogs/dialogs_widget.cpp:3805-3810 | search/global.rs:162-196, 270-273 | есть | – | – | повседневное |
| «Глобальный поиск»: публичные чаты, люди и боты по имени и @username | dialogs/dialogs_inner_widget.cpp:1750, 2140-2266 | search/global.rs:185, 282-308 | есть | – | – | повседневное |
| Сообщения из всех чатов | dialogs/dialogs_widget.cpp:3374-3414, 3632-3689 | search/global.rs:199-267, 309-334 | есть | – | – | повседневное |
| Число найденных сообщений в заголовке | dialogs/dialogs_inner_widget.cpp:1908-1910 | search/global.rs:310-316 | есть | – | – | вид |
| Новые результаты подгружаются при прокрутке | dialogs/dialogs_widget.cpp:592-598, 3469 | search/global.rs:335-357 | частично | Следующую часть надо просить кнопкой «Показать ещё» | S | повседневное |
| Переход к найденному сообщению в чате | dialogs/dialogs_inner_widget.cpp:6446-6530 | search/global.rs:326-331; people/profile.rs:1085-1092 | есть | – | – | повседневное |
| Отбор по виду чатов: все, личные, группы, каналы | dialogs/dialogs_inner_widget.cpp:256-262 | search/filters.rs:78-83, 146-152, 281-286 | есть | – | – | повседневное |
| Отбор «с архивом» и «без архива» | dialogs/dialogs_inner_widget.cpp:1934, 6549 | – | нет | Такого отбора нет | S | редкое |
| Вкладки без запроса: Чаты, Каналы, Приложения, Посты | dialogs/ui/dialogs_suggestions.cpp:1811-1814 | search/filters.rs:289-313 | частично | Есть только «В моих чатах» и «Во всех каналах», и только когда запрос уже набран; вкладок «Каналы» и «Приложения» нет | M | повседневное |
| Вкладки медиа по всем чатам: Фото, Видео, Загрузки, Ссылки, Файлы, Музыка, Голосовые | dialogs/ui/dialogs_suggestions.cpp:1815-1826 | search/filters.rs:72-77, 134-144 | частично | Тот же отбор есть как фильтр «Тип», но только вместе с текстом запроса и списком сообщений, не сеткой; «Загрузок» нет | M | повседневное |
| «Недавние» чаты под пустым полем | dialogs/ui/dialogs_suggestions.cpp:1100-1104 | chats/recent.rs:81-131, 187-209; ui/chat_list.rs:347-351, 384-386 | есть | – | – | повседневное |
| Убрать один недавний чат; «Очистить» с подтверждением | dialogs/ui/dialogs_suggestions.cpp:1067-1070 | chats/recent.rs:124-131 | частично | «Очистить» без подтверждения; убрать один чат нельзя | S | редкое |
| Лента частых контактов: открыть, убрать, показать все, скрыть ленту | dialogs/ui/top_peers_strip.cpp:89-117; dialogs/ui/dialogs_suggestions.cpp:1918-1921 | chats/recent.rs:134-185; chats/tidy.rs:200-222 | частично | Есть лента и «Убрать из частых»; нет «показать все» и выключения ленты целиком | S | редкое |
| Вкладка «Каналы»: мои каналы и похожие | dialogs/ui/dialogs_suggestions.cpp:1176, 1420 | – | нет | Вкладки нет | M | редкое |
| Вкладка «Приложения»: мои и популярные мини-приложения | dialogs/ui/dialogs_suggestions.cpp:1477, 1619 | – | нет | Вкладки нет | M | редкое |
| Поиск по постам всех открытых каналов с дневным лимитом | dialogs/dialogs_search_posts.cpp:1; dialogs/ui/posts_search_intro.cpp:142-161 | chats/labels.rs:45-130; search/global.rs:128-142, 212-228 | есть | – | – | редкое |
| Платный поиск по постам за звёзды, когда бесплатные кончились | dialogs/ui/posts_search_intro.cpp:213-233; dialogs/ui/dialogs_suggestions.cpp:2533 | – | нет | Звёзды не тратятся никогда (search/global.rs:213-214), показано только «следующий через N часов» | S | платное |
| Поиск по хештегу: вкладки «Этот чат», «Мои сообщения», «Публичные посты» | dialogs/ui/chat_search_in.cpp:63-78; dialogs/dialogs_inner_widget.cpp:214 | search/global.rs:24-27, 206-211; messages/interact.rs:105-109 | частично | Клик по хештегу сразу ищет по всем своим чатам; вкладки «Этот чат» нет, публичные посты через «Во всех каналах» | S | повседневное |
| Кештеги ($TON) | dialogs/dialogs_widget.cpp:4054-4058 | search/global.rs:24-27 | есть | – | – | редкое |
| Подсказки недавних хештегов при вводе «#», с удалением | dialogs/dialogs_inner_widget.cpp:4959-4991; dialogs/dialogs_widget.cpp:3401, 4575-4600 | – | нет | В поле поиска подсказок нет (в поле сообщения есть: messages/hints.rs:183) | S | редкое |
| Поиск в чате из левого поля: плашка «искать в …», чат можно перетащить в поле | dialogs/ui/chat_search_in.cpp:357; dialogs/dialogs_widget.cpp:493-497, 5150-5168 | search/finder.rs:126-135 | частично | Поиск в чате живёт только в шапке чата; результаты в левой колонке не показываются | M | повседневное |
| Меню найденного чата и сообщения: архив, звук, папка, перейти, переслать, новое окно | dialogs/dialogs_inner_widget.cpp:4385-4495 | – | нет | У результатов поиска нет правой кнопки | S | редкое |
| Клавиши: стрелки выбирают результат, Enter открывает, Esc очищает; печать в списке уходит в поиск | dialogs/dialogs_widget.cpp:4968-5000, 5050-5083 | ui/frame.rs:260-318 | частично | Работает только Esc; стрелок, Enter и перехвата набора нет | S | вид |
| Пустой результат: картинка, «попробуйте во всех чатах», сброс отбора | dialogs/dialogs_inner_widget.cpp:219-236; dialogs/ui/chat_search_empty.cpp:1 | ui/chat_list.rs:520-529; search/global.rs:362-371 | частично | Только строка текста | S | вид |
| Реклама в результатах поиска | dialogs/dialogs_inner_widget.cpp:1784, 4665-4730 | – | нет | Рекламы нет | S | редкое |

## Поиск в открытом чате

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Открыть поиск: Ctrl+F или лупа в шапке | core/shortcuts.cpp:577; history/view/controls/history_view_compose_search.cpp:380 | ui/frame.rs:254-258; ui/conversation.rs:268; search/finder.rs:126-135 | есть | – | – | повседневное |
| Поиск по тексту и счётчик «N из M» | history/view/controls/history_view_compose_search.cpp:592-610, 832-839 | search/finder.rs:111-121, 156-269 | есть | – | – | повседневное |
| К следующему и предыдущему: кнопки, Enter, F3, Ctrl+G | history/view/controls/history_view_compose_search.cpp:708-709, 792-803 | search/finder.rs:280-292, 355-361; ui/mod.rs:478 | частично | Есть кнопки и Enter (к более старому); F3, Ctrl+G и шага назад с клавиатуры нет | S | вид |
| Результаты списком | history/view/controls/history_view_compose_search.cpp:57-90 | search/finder.rs:344-349, 370-457 | есть | – | – | повседневное |
| Только сообщения выбранного участника | history/view/controls/history_view_compose_search.cpp:639-652, 711; dialogs/dialogs_search_from_controllers.cpp:61 | search/filters.rs:154-161, 338-342, 385-446 | есть | – | – | повседневное |
| Переход к дате через календарь | history/view/controls/history_view_compose_search.cpp:710, 847 | search/finder.rs:351-353 | есть | – | – | повседневное |
| Поиск внутри темы или раздела «Избранного» | dialogs/ui/chat_search_in.cpp:65-66; dialogs/dialogs_widget.cpp:5163 | search/finder.rs:217-222 | есть | – | – | повседневное |
| Ряд меток «Избранного» в поиске, отбор по метке | history/view/controls/history_view_compose_search.cpp:477-560; dialogs/dialogs_search_tags.cpp:86 | chats/tags.rs:98-178; search/finder.rs:224-235 | есть | – | – | платное |

## Темы групп (форумы)

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Клик по форуму открывает список тем | dialogs/dialogs_widget.cpp:4106-4126; dialogs/dialogs_inner_widget.cpp:1049 | chats/forum.rs:249-257, 483-620; ui/opening.rs:85-92 | есть | – | – | повседневное |
| Темы рядом со списком чатов: чаты сжимаются в узкую колонку | dialogs/dialogs_widget.cpp:4127-4190; dialogs/ui/dialogs_layout.cpp:286 | chats/forum.rs:618-619; ui/chat_list.rs:333-336 | частично | Темы занимают место списка чатов целиком, назад стрелкой; узкой колонки чатов рядом нет | M | вид |
| Строка темы: значок, название, автор и текст, дата, счётчик, булавка, замок, «без звука» | dialogs/dialogs.style:745-753; dialogs/ui/dialogs_layout.cpp:1318-1425 | chats/forum.rs:623-776 | есть | – | – | вид |
| Значок темы: цветной пузырь с буквой, свой эмодзи, особый у «Общее» | data/data_forum_icons.cpp:1; boxes/peers/edit_forum_topic_box.cpp:69-125, 209 | chats/forum.rs:171-226 | есть | – | – | вид |
| Создать тему: название и цвет | boxes/peers/edit_forum_topic_box.cpp:395-456; data/data_forum.cpp:644 | groups/manage/mod.rs:931-960; groups/manage/pages.rs:217-230; chats/forum.rs:567-581 | есть | – | – | повседневное |
| Выбрать эмодзи-значок темы при создании и правке | boxes/peers/edit_forum_topic_box.cpp:241-350, 504-517 | – | нет | Тема создаётся без эмодзи (groups/manage/mod.rs:954), при правке значок не трогается (mod.rs:950) | M | повседневное |
| Новая тема как черновик: «Почти готово, отправьте сообщение» | history/view/history_view_service_message.cpp:1056 | groups/manage/mod.rs:954-957 | частично | Тема создаётся на сервере сразу по кнопке, пустой | S | вид |
| Переименовать тему | window/window_peer_menu.cpp:1311-1325; boxes/peers/edit_forum_topic_box.cpp:402 | chats/forum.rs:835-842; groups/manage/mod.rs:948-951 | есть | – | – | повседневное |
| Закрыть и открыть тему заново | window/window_peer_menu.cpp:540-554; data/data_forum_topic.cpp:475 | chats/forum.rs:827-834, 918-928 | есть | – | – | повседневное |
| В закрытой теме вместо поля ввода плашка | history/view/history_view_chat_section.cpp:1632 | ui/conversation.rs:79-80; chats/forum.rs:236-239 | есть | – | – | повседневное |
| Закрепить и открепить тему | window/window_peer_menu.cpp:556-596 | chats/forum.rs:791-798, 894-903 | есть | – | – | повседневное |
| Порядок закреплённых тем перетаскиванием | dialogs/dialogs_inner_widget.cpp:3165-3187 | chats/tidy.rs:47-105; chats/forum.rs:91-122, 507-508 | есть | – | – | редкое |
| Уведомления темы: срок, звук | window/window_peer_menu.cpp:599-610; menu/menu_mute.cpp:102-367 | chats/forum.rs:799-813, 931-943; messages/later.rs:412-445 | частично | Только готовые сроки; своего срока и выбора звука для темы нет | S | повседневное |
| Пометить тему прочитанной | window/window_peer_menu.cpp:743-776 | chats/forum.rs:823-825, 945-954 | есть | – | – | повседневное |
| Скопировать ссылку на тему | window/window_peer_menu.cpp:1283-1309 | chats/forum.rs:826; people/looks.rs:167-185 | есть | – | – | повседневное |
| Удалить тему с подтверждением | window/window_peer_menu.cpp:1264-1281, 2367-2369 | chats/forum.rs:867-875; groups/manage/sure.rs:42-43, 238-248 | есть | – | – | редкое |
| «Показать как сообщения» и «Показать как темы» | window/window_peer_menu.cpp:1792-1868 | chats/chat_menu.rs:46-64; ui/opening.rs:95-122 | частично | Выбор не запоминается в аккаунте (нет toggleChatViewAsTopics): при следующем открытии снова список тем | S | повседневное |
| В общем виде у сообщения видно, из какой оно темы; ответ пишется «в тему …» | history/history_widget.cpp:8336-8337 | – | нет | В виде «как чат» подписи темы у сообщений не найдено | S | повседневное |
| Темы вкладками над чатом (вид «вкладки» вместо списка), выбор вида в настройках группы | history/view/history_view_subsection_tabs.cpp:527-676; boxes/peers/toggle_topics_box.cpp:61-62, 186-209 | – | нет | Темы включаются всегда списком: has_forum_tabs = false (groups/manage/mod.rs:924) | L | повседневное |
| Поиск по темам форума | window/window_peer_menu.cpp:1870-1880; dialogs/dialogs_widget.cpp:3415-3468 | – | нет | В списке тем нет поля поиска (chats/forum.rs:522-600) | S | повседневное |
| Меню форума из шапки списка тем | window/window_peer_menu.cpp:1902-1929 | chats/forum.rs:582-599 | есть | – | – | повседневное |
| Пустой форум: текст и кнопка «Создать тему» | dialogs/dialogs_inner_widget.cpp:5658, 5667 | chats/forum.rs:514-518, 610-617 | частично | Только надпись «Здесь нет тем»; создать можно кнопкой «+» в шапке | S | вид |
| Черновики по темам | data/data_forum_topic.cpp:406 (поля темы); dialogs/ui/dialogs_layout.cpp:716-727 | chats/forum.rs:397-398, 431-432, 639-644; chats/drafts.rs:115-132 | есть | – | – | повседневное |
| Скрыть тему «Общее» от участников и показать снова | data/data_forum_topic.cpp:406, 494-499 (эталон только хранит признак: его никто не читает, пункта меню нет) | chats/forum.rs:498, 505, 852-865, 906-916 | не применимо | В эталоне действия нет; в Rustgram оно есть сверх эталона | – | редкое |
| Подгрузка тем при прокрутке | dialogs/dialogs_widget.cpp:599-600; data/data_forum.cpp:226 | chats/forum.rs:27-28, 336-378 | частично | Темы грузятся сразу, не больше 10 страниц по 100 | S | редкое |
| Профиль темы: сведения и медиа одной темы | window/window_peer_menu.cpp:650-651 | – | нет | Клик по шапке списка тем открывает профиль группы (chats/forum.rs:554) | M | редкое |
| Темы в личном чате с ботом | history/view/history_view_subsection_tabs.cpp:527; window/window_peer_menu.cpp:1319 | – | нет | Признак форума берётся только у групп; чаты ботов с темами открываются одной лентой | M | редкое |

## «Избранное»

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| «Избранное» из главного меню и по Ctrl+0 | window/window_main_menu.cpp:739-744; core/shortcuts.cpp:615 | people/profile.rs:1178-1184; app/keys.rs:49-50 | есть | – | – | повседневное |
| Список разделов по чатам-источникам | info/saved/info_saved_sublists_widget.cpp:148-157; dialogs/dialogs_inner_widget.cpp:1192 | chats/saved.rs:40-49, 87-104, 142-212; chats/chat_menu.rs:42-45 | частично | Список открывается окном «Разделы» из меню чата, а не вкладкой в профиле; нет дат, числа разделов, правой кнопки; грузится не больше 500 | S | повседневное |
| Раздел открывается отдельной лентой | data/data_saved_sublist.cpp:54 | chats/saved.rs:106-125 | есть | – | – | повседневное |
| Названия «Мои заметки» и «Автор скрыт» | dialogs/ui/dialogs_layout.cpp:946-947 | chats/saved.rs:51-61 | есть | – | – | вид |
| Внизу раздела кнопка «Открыть чат» или пояснение про скрытого автора | history/view/controls/history_view_bottom_controls.cpp:392, 425 | ui/conversation.rs:83-85, 458-459; chats/saved.rs:70-85 | есть | – | – | повседневное |
| Закрепить и открепить раздел | window/window_peer_menu.cpp:2184-2187 | chats/saved.rs:127-140, 163-173 | есть | – | – | редкое |
| Порядок закреплённых разделов перетаскиванием | dialogs/dialogs_inner_widget.cpp:3178-3179 | – | нет | Метод setPinnedSavedMessagesTopics не вызывается; порядок закреплённых поменять нельзя | S | редкое |
| Окно лимита закреплённых разделов | data/data_premium_limits.cpp:123-132; boxes/premium_limits_box.cpp:924-925 | chats/saved.rs:132-133 | частично | Только общая ошибка «Не удалось изменить закрепление» | S | платное |
| Удалить раздел целиком | window/window_peer_menu.cpp:927, 4363-4370; boxes/moderate_messages_box.cpp:1769-1814 | – | нет | Метод deleteSavedMessagesTopicHistory не вызывается | S | редкое |
| Метки: реакция на своей заметке становится меткой, ряд меток в поиске | dialogs/dialogs_search_tags.cpp:65-66, 86 | chats/tags.rs:26-49, 57-95, 98-178 | есть | – | – | платное |
| Имя метки | history/view/history_view_context_menu.cpp:1446 | chats/tags.rs:154-160, 180-189; settings/account.rs:503 | есть | – | – | платное |
| «Отбор по метке» и «Убрать метку» из меню метки на сообщении | history/view/history_view_context_menu.cpp:2790 | – | нет | Отбор включается только из ряда меток в поиске | S | платное |
| Замок на метках без Premium («Открыть») | dialogs/dialogs_search_tags.cpp:165-166 | – | нет | Отказ сервера не поясняется | S | платное |
| Музыка профиля («сохранённая музыка») | info/saved/info_saved_music_widget.cpp:338-339 | people/tunes_shown.rs:38-98 | есть | – | – | редкое |

## Секретные чаты

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Начать секретный чат с человеком | api/api_updates.cpp:2383-2393 (эталон пропускает все обновления секретных чатов) | chats/secret.rs:95-101, 204-229; chats/chat_menu.rs:252-256 | не применимо | В Telegram Desktop секретных чатов нет; в Rustgram функция есть сверх эталона | – | редкое |
| Замок перед названием и состояние под названием | api/api_updates.cpp:2383-2393 | ui/chat_list.rs:598-603, 719-722; chats/secret.rs:42-49 | не применимо | В эталоне нет | – | редкое |
| Ключ шифрования картинкой и числами | api/api_updates.cpp:2383-2393 | chats/secret.rs:82-93, 169-194 | не применимо | В эталоне нет | – | редкое |
| Таймер удаления и завершение секретного чата | api/api_updates.cpp:2383-2393 | chats/secret.rs:60-71, 142-164, 231-252; chats/chat_menu.rs:257-266 | не применимо | В эталоне нет | – | редкое |

## Экспорт истории

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| «Экспорт истории чата» из меню чата | window/window_peer_menu.cpp:1109-1127 | chats/chat_menu.rs:228-234; chats/export.rs:398-433 | есть | – | – | редкое |
| Формат HTML со страницами | export/view/export_view_settings.cpp:273-275; export/output/export_output_html.cpp:1 | chats/export.rs:210-381 | частично | Свои простые страницы по 1000 сообщений: без аватаров, стикеров, картинок для звонков и подарков, без общего оглавления | M | редкое |
| Формат JSON и «HTML и JSON» | export/view/export_view_settings.cpp:276-277; export/output/export_output_json.cpp:1 | – | нет | Только HTML | M | редкое |
| Что сохранять: фото, видео, голосовые, кружки, стикеры, GIF, файлы | export/view/export_view_settings.cpp:738-762 | chats/export.rs:28-41, 63-86, 494-509 | частично | Четыре галочки (фото; видео с GIF и кружками; голосовые; файлы с музыкой); стикеры не сохраняются никогда | S | редкое |
| Предел размера файла | export/view/export_view_settings.cpp:819-820 | chats/export.rs:25, 510-528 | есть | – | – | редкое |
| Период «с даты по дату» | export/view/export_view_settings.cpp:367-525 | – | нет | Сохраняется вся история | S | редкое |
| «Только мои сообщения» | export/view/export_view_settings.cpp:710 | – | нет | Отбора нет | S | редкое |
| Выбор папки на диске | export/view/export_view_settings.cpp:299, 910 | chats/export.rs:419-432, 446 | есть | – | – | редкое |
| Ход экспорта: что сейчас делается, «Остановить», «Пропустить файл» | export/view/export_view_progress.cpp:308-328; export/view/export_view_content.cpp:74-130 | chats/export.rs:402-407, 479-487, 581, 601 | частично | Есть строка состояния и «Остановить»; полосы и пропуска файла нет | S | редкое |
| Экспорт идёт в фоне, полоса над чатом | export/view/export_view_top_bar.cpp:89 | chats/export.rs:485-486 | частично | Окно можно закрыть, экспорт продолжится, но полосы хода в главном окне нет | S | редкое |
| Итог: число файлов, размер, кнопка «Показать мои данные» | export/view/export_view_progress.cpp:408-411; export/view/export_view_content.cpp:176-189 | chats/export.rs:449-471 | частично | Только всплывающая строка «Чат сохранён, сообщений: N»; открыть папку нельзя | S | редкое |
| Экспорт одной темы форума | window/window_peer_menu.cpp:1115-1120 | – | нет | Сохраняется весь чат | S | редкое |
| Чат с запретом копирования не экспортируется | window/window_peer_menu.cpp:1109-1112; data/data_peer.cpp:799-801 | chats/export.rs:549-552, 457-459 | есть | – | – | редкое |
| Полный экспорт данных аккаунта: сведения, контакты, истории, все чаты по видам, сеансы | settings/sections/settings_advanced.cpp:1313; export/view/export_view_settings.cpp:155-246 | – | нет | В настройках такого пункта нет | L | редкое |
| Отсрочка экспорта на сутки для новых сеансов | export/view/export_view_panel_controller.cpp:53-67, 239-243 | – | невозможно | нет в TDLib 1.8.61: в TDLib нет режима takeout (в api.tl нет takeout); эталон: account.initTakeoutSession (export/export_api_wrap.cpp:1151) | – | редкое |

## Создание группы и канала

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Новая группа: название и участники | boxes/add_contact_box.cpp:524-623, 725-790; window/window_session_controller.cpp:3685 | groups/manage/pages.rs:89-106; groups/manage/mod.rs:826-880 | есть | – | – | повседневное |
| Фото группы или канала при создании | boxes/add_contact_box.cpp:559-600 | – | нет | Фото ставится уже после, в управлении (groups/manage/pages.rs:342) | S | повседневное |
| Автоудаление сообщений при создании группы | boxes/add_contact_box.cpp:639 | – | нет | Таймер при создании не задаётся (groups/manage/mod.rs:854, 861: ноль) | S | редкое |
| Сообщение о тех, кого не удалось добавить | boxes/add_contact_box.cpp:157-277 | groups/manage/mod.rs:855-857, 873; groups/manage/members.rs:170-177 | есть | – | – | редкое |
| Новый канал: название и описание | boxes/add_contact_box.cpp:573, 591, 847-930 | groups/manage/pages.rs:85-88; groups/manage/mod.rs:859-862 | есть | – | – | повседневное |
| Канал: шаг «публичный или частный» и ссылка с проверкой | boxes/add_contact_box.cpp:1008-1036, 1199-1212, 1356-1420 | groups/manage/pages.rs:88 | частично | Канал всегда создаётся закрытым; публичная ссылка задаётся потом в управлении | S | повседневное |
| Канал: добавить подписчиков сразу после создания | boxes/add_contact_box.cpp:1097 | – | нет | После создания открывается пустой канал; людей добавляют из управления | S | редкое |
| Список «мои группы» и «мои каналы» по правой кнопке на пункте меню | window/window_main_menu_helpers.cpp:60 | – | нет | У пунктов меню нет правой кнопки | S | редкое |

## Главное меню

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Кнопка-бургер, меню выезжает слева с затемнением | dialogs/dialogs_widget.cpp:1562-1590; window/window.style:120-122 | ui/chat_list.rs:146-159, 404-418; ui/frame.rs:183-196; people/profile.rs:1107-1148 | есть | – | – | вид |
| Значок непрочитанного других аккаунтов на бургере | dialogs/dialogs_widget.cpp:1581-1588 | app/accounts.rs:560-563 | частично | Счётчик виден только в строке аккаунта внутри меню, на самой кнопке его нет | S | вид |
| Шапка: аватар и имя | window/window_main_menu.cpp:590, 953-978 | people/profile.rs:1149-1166 | есть | – | – | вид |
| Эмодзи-статус в шапке: поставить и сменить | window/window_main_menu.cpp:115-116, 631, 899-908 | – | нет | Статус меняется только в настройках аккаунта (settings/window/account_page.rs:252) | S | платное |
| Аккаунты: список, переключение, «Добавить аккаунт» | window/window_main_menu.cpp:602-630; settings/sections/settings_information.cpp:822-1040 | app/accounts.rs:533-613; people/profile.rs:1174 | частично | Список нельзя свернуть, у аккаунта нет меню по правой кнопке; предел 5 (в эталоне 3, с Premium 6: main/main_domain.h:39-40) | S | повседневное |
| «Мой профиль» | window/window_main_menu.cpp:694-700 | people/profile.rs:1175-1177 | есть | – | – | повседневное |
| Боты, добавленные в меню | window/window_main_menu.cpp:702; window/window_main_menu_helpers.cpp:281 | – | нет | Ботов в меню нет | M | редкое |
| «Создать группу» и «Создать канал» | window/window_main_menu.cpp:709-725 | people/profile.rs:1188-1201 | есть | – | – | повседневное |
| «Контакты» | window/window_main_menu.cpp:727-732 | people/profile.rs:1202-1204; people/contacts.rs:48 | есть | – | – | повседневное |
| «Звонки» | window/window_main_menu.cpp:733-738 | people/profile.rs:1205-1207 | есть | – | – | повседневное |
| «Кошелёк» | window/window_main_menu.cpp:746-761 | – | невозможно | нет в TDLib 1.8.61: в TDLib нет кошелька (в api.tl слова wallet нет; есть только баланс Toncoin на стороне Telegram, api.tl:10067, 14377); эталон: wallet.getState (wallet/wallet_session.cpp:2459) | – | платное |
| «Настройки» | window/window_main_menu.cpp:812-817 | people/profile.rs:1237-1243 | есть | – | – | повседневное |
| Переключатель «Ночной режим» | window/window_main_menu.cpp:819-855 | settings/window/main_page.rs:265-271, 291-293 | частично | Тема выбирается только в «Настройках чатов», в меню переключателя нет | S | вид |
| Низ меню: версия и «О программе» | window/window_main_menu.cpp:386-411 | settings/window/main_page.rs:213 | частично | Версия написана внизу настроек; окна «О программе» нет | S | вид |
| Кнопка сброса масштаба интерфейса | window/window_main_menu.cpp:274, 980 | – | нет | Кнопки нет | S | редкое |

## Клавиши перехода по чатам

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Следующий и предыдущий чат: Alt+↓/↑, Ctrl+PgDn/PgUp, Ctrl+Tab/Ctrl+Shift+Tab | core/shortcuts.cpp:581-584, 1015-1042 | app/keys.rs:43-46, 66-72 | частично | Нет Ctrl+PgDn и Ctrl+PgUp | S | вид |
| Первый и последний чат: Ctrl+Alt+Home/End | core/shortcuts.cpp:586-587; dialogs/dialogs_inner_widget.cpp:6954-6959 | – | нет | Клавиш нет | S | вид |
| Ctrl+1…8: папка по номеру, без папок закреплённый чат по номеру | core/shortcuts.cpp:595-610; dialogs/dialogs_inner_widget.cpp:6980-7037 | app/keys.rs:51-59 | частично | Папки переключаются; закреплённый чат по номеру не открывается | S | вид |
| Соседняя папка: Ctrl+Shift+↓/↑ | core/shortcuts.cpp:612-613; dialogs/dialogs_inner_widget.cpp:7039-7047 | – | нет | Клавиш нет | S | вид |
| Ctrl+9 открывает архив | core/shortcuts.cpp:617; dialogs/dialogs_inner_widget.cpp:6967-6978 | – | нет | Ctrl+9 выбирает девятую папку (app/keys.rs:54) | S | вид |
| Ctrl+J открывает контакты | core/shortcuts.cpp:618 | – | нет | Клавиши нет | S | вид |
| Ctrl+R помечает выбранный чат прочитанным | core/shortcuts.cpp:621; dialogs/dialogs_inner_widget.cpp:7049-7058 | – | нет | Клавиши нет | S | вид |
| Ctrl+\ открывает меню чата | core/shortcuts.cpp:623 | – | нет | Клавиши нет | S | вид |
| Esc: очистить поиск, выйти из списка тем | dialogs/dialogs_widget.cpp:4969-4983 | ui/frame.rs:260-318 | есть | – | – | вид |
| Ctrl+L блокирует программу | core/shortcuts.cpp:564 | app/keys.rs:25-32 | есть | – | – | вид |

## Сомнения

- Спойлеры в строке чата: вывод «нет» сделан по тому, что `Message::preview` (telegram/model.rs:380-396) отдаёт текст без учёта оформления. Если где-то раньше текст под спойлером заменяется, строка должна быть «есть». На экране не проверялось.
- Значок непрочитанного голоса в опросе: в эталоне он новый, и неясно, отдаёт ли TDLib 1.8.61 такой счётчик. Если нет, статус должен быть «не применимо».
- Подгрузка чатов: при запуске берётся до 500 чатов на список (цикл «5 раз по 100», telegram/td/loading.rs:234-239), дальше список растёт при прокрутке к концу (chats/list.rs:121-174), пока loadChats не ответит ошибкой 404. На настоящем аккаунте с большим списком не проверено.
- Темы в виде «как чат»: подписи темы у сообщений искались по `forums.topic(` и `thread` в `ui/` и `messages/` и не нашлись, но разметку пузыря целиком я не читал (это область сообщений).
- Темы в личном чате с ботом: поддержки не нашёл по `forum`, но тип бота в `telegram/td/people.rs` подробно не разбирал.
- «Темы рядом со списком чатов» и «Клик по форуму открывает список тем» описывают одно поведение с двух сторон; вторая строка про вид и может считаться придиркой.
- «Кошелёк» в главном меню поставлен «нет, L»: возможно, вернее «не применимо», потому что это отдельная подсистема TON, а не Telegram API. Вероятно, его же опишет агент платных функций.
- «Сообщества» и «Новости» отмечены «не применимо» по отсутствию слов community и news в `tl/api.tl` tdlib-rs 1.4.0. Если проект перейдёт на более новую TDLib, это станут крупные пробелы (L каждый).
- Импорт чатов (назван в задаче как вероятный пробел): в эталоне импорта нет вовсе, есть только пометка «импортировано» у сообщений (`lng_forwarded_imported`), поэтому строки в таблицах нет. В TDLib методы `importMessages` есть, но сравнивать не с чем.
- Секретные чаты: все четыре строки «не применимо», потому что эталон их не умеет (api/api_updates.cpp:2383-2393). Это функции Rustgram сверх эталона, не пробелы.
- Радиус аватара форума и точные размеры значков кнопок берутся из подмодуля lib_ui, который не скачан; число 0.3 дано по памяти.
- Строка «Набор пунктов меню открытого чата» пересекается с областями групп и сообщений: список недостающих пунктов там может быть уточнён.
- HTML-экспорт: «частично» поставлено по сравнению перечня настроек и общего устройства; построчно выгрузку эталона (аватары, служебные сообщения, оформление) я не сверял.
