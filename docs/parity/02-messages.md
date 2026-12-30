# Сообщения: виды, меню, форматирование, поле ввода, реакции

Покрыто: все виды `MessageContent` из TDLib 1.8.61 (95 конструкторов в `tdlib-rs-1.4.0/tl/api.tl`) и все файлы `history/view/media/*` эталона; пузырь и его части; контекстное меню (пройдены `history/history_inner_widget.cpp:2865–3830` и `history/view/history_view_context_menu.cpp`); выбор нескольких сообщений, пересылка, ответ и цитата, правка, удаление, закрепление, отложенные, черновики, форматирование, поле ввода и окно отправки файлов, автоподсказки, реакции, перевод, расшифровка, «кто прочитал», навигация по истории, жалобы. Rustgram читался только по коду `src/`, программа не запускалась, поэтому всё, что касается точного вида (отступы, анимации), оценено по коду, а не по экрану. Не проверено: содержимое подмодулей `lib_ui`, `lib_spellcheck` (меню оформления поля, частицы спойлера, подсветка кода, клавиши QTextEdit) — они не скачаны, такие места помечены; панель эмодзи/стикеров, инлайн-боты, плеер, просмотрщик, подарки и звонки упомянуты только как вид сообщения (подробности у других агентов). Эталон новее TDLib 1.8.61: часть его функций (эфемерные сообщения, HTML-виджеты, редактор статей, ИИ-редактор, новые сущности текста, новые опции опросов) в этой версии TDLib недоступна — такие строки помечены «не применимо» и продублированы в «Сомнениях».

## Пузырь и общий вид сообщения

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Пузырь с хвостом и скруглениями по положению в группе | ui/chat/message_bubble.cpp:37 | ui/bubble.rs:422, ui/bubble.rs:808 | есть | – | – | вид |
| Склейка подряд идущих сообщений одного автора (до 15 минут, в один день) | history/view/history_view_element.cpp:2414 | telegram/model.rs:615, ui/mod.rs:758 | есть | – | – | вид |
| Имя отправителя в группах, цвет имени по выбранному цвету профиля, клик открывает профиль | history/view/history_view_message.cpp:2534 | ui/bubble.rs:464 | частично | нет эмодзи-статуса/значка после имени в пузыре | S | вид |
| Метка справа от имени: «владелец», «админ», свой титул, «канал» у поста в обсуждении | history/view/history_view_message.cpp:1108, :1173 | — | нет | роли участников в пузыре не запрашиваются и не рисуются | M | вид |
| Аватар отправителя в группах у последнего сообщения группы | history/view/history_view_message.cpp:3463, history/history_inner_widget.cpp:1077 | messages/faces.rs:34, messages/faces.rs:60 | есть | – | – | вид |
| Блок ответа в пузыре (автор, текст оригинала), клик — переход | history/view/history_view_reply.cpp:825 | ui/bubble.rs:169, ui/bubble.rs:669, telegram/td/content.rs:570 | частично | нет миниатюры медиа оригинала; ответ на историю не показывается (разбирается только MessageReplyTo::Message); ответ на сообщение из другого чата не ведёт в тот чат; нет знака цитаты | M | повседневное |
| Строка «Переслано от …», клик по автору | history/view/history_view_message.cpp:2925 | ui/bubble.rs:477, messages/forward.rs:29 | частично | клик всегда открывает профиль, а не исходный пост канала; нет подписи автора поста и подсказки у скрытого отправителя | S | повседневное |
| «через @бота», клик подставляет бота в поле | history/view/history_view_message.cpp:3087 | ui/bubble.rs:497 | есть | – | – | повседневное |
| Время и пометка «изменено» | history/view/history_view_bottom_info.cpp:73, :266 | telegram/model.rs:413 | есть | – | – | вид |
| Статус отправки: часы, одна и две галочки, ошибка | history/view/history_view_bottom_info.cpp:284 | ui/pictures.rs:31, ui/bubble.rs:168 | есть | – | – | вид |
| Просмотры (глаз) и подпись автора у постов канала | history/view/history_view_bottom_info.cpp:158 | telegram/model.rs:416, ui/pictures.rs:22 | есть | – | – | вид |
| Значок закрепа и число ответов в строке времени | history/view/history_view_bottom_info.cpp:159, :182 | ui/bubble.rs:453, ui/bubble.rs:717 | частично | значок закрепа есть у времени в пузыре, но не у времени поверх фото (его рисует ui/pictures.rs:61); счётчика ответов ветки нет: его нет в модели | S | вид |
| Кнопка «N комментариев» под постом канала | history/view/history_view_message.cpp:2408 | messages/interact.rs:518, ui/bubble.rs:612 | частично | высота 40 как в эталоне; нет аватарок последних комментаторов и отметки непрочитанных: `recent_replier_ids` и `last_read_inbox_message_id` не доходят до telegram/model.rs | S | повседневное |
| Боковая круглая кнопка у сообщения: поделиться постом, перейти к оригиналу, комментарии у медиа без пузыря | history/view/history_view_message.cpp:6175, :6137, :6159 | — | нет | кнопки справа от пузыря нет совсем (у стикера с комментариями рисуется полоса, ui/bubble.rs:228) | M | повседневное |
| Реакции под пузырём или внутри него чипами со счётчиком | history/view/reactions/history_view_reactions.cpp:449 | messages/reactions.rs:59, 76, 128, ui/bubble.rs:222 | частично | аватарки вместо счётчика есть в личных чатах; в группах нет: `recent_sender_ids` не доходит до telegram/model.rs | S | вид |
| Кнопки бота под сообщением (все виды: ссылка, вход, callback, копия, профиль, мини-приложение, игра, оплата, inline) | history/view/history_view_message.cpp:1497, history/history_item_reply_markup.cpp:19 | messages/interact.rs:518, telegram/requests.rs:106 | есть | – | – | повседневное |
| Подсветка сообщения после перехода к нему | history/view/history_view_element.cpp:1447 | ui/bubble.rs:53, messages/history.rs:171, messages/history.rs:199 | есть | – | – | вид |
| Плашка даты между днями, клик открывает календарь | history/view/history_view_element.cpp:851 | ui/conversation.rs:354 | есть | – | – | вид |
| Плавающая дата вверху при прокрутке | history/history_inner_widget.cpp:1201 | messages/floating.rs:59, messages/floating.rs:91, messages/floating.rs:193 | есть | – | – | вид |
| Черта «Непрочитанные сообщения» | history/view/history_view_element.cpp:788 | messages/unread.rs:55 | есть | – | – | вид |
| Анимация появления нового и исчезновения удалённого сообщения | history/history_widget.cpp:8947 | ui/conversation.rs:386, kit/anim.rs:289 | есть | – | – | вид |
| Заглушка «сообщение не поддерживается» | history/view/media/history_view_unsupported_notice.cpp:29 | telegram/td/content.rs:497 | есть | – | – | редкое |
| Запрет копирования и пересылки (защищённый контент): пункты скрыты, пояснение в меню | history/history_inner_widget.cpp:2379, history/view/history_view_context_menu.cpp:3099 | telegram/td/loading.rs:351, telegram/td/content.rs:561, ui/message_menu.rs:164, ui/frame.rs:306 | частично | текст защищённого чата или сообщения не копируется ни из меню, ни по Ctrl+C, ни из перевода, выбранные нельзя ни копировать, ни переслать, если защищено хотя бы одно; выбирают в защищённом чате только те, кто может удалять; строки-пояснения «копирование запрещено» нет | S | редкое |
| Рекламные (sponsored) сообщения в каналах | data/components/sponsored_messages.cpp:54, history/history_inner_widget.cpp:3831 | — | нет | `getChatSponsoredMessages` не вызывается | M | редкое |
| Блок «Похожие каналы» в ленте после подписки | history/view/media/history_view_similar_channels.cpp:110 | messages/about.rs:358, people/profile.rs:679 | частично | есть только окно-список из профиля, блока в ленте нет | M | редкое |
| Индикатор «печатает…» в шапке и отправка своего статуса набора | history/view/history_view_send_action.cpp:57 | messages/typing.rs:65, messages/typing.rs:103, ui/conversation.rs:72 | есть | – | – | повседневное |

## Текст сообщения и оформление при показе

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Жирный, курсив, подчёркнутый, зачёркнутый, моноширинный | api/api_text_entities.cpp:121, :214 | messages/rich.rs:287, telegram/requests.rs:66 | есть | – | – | повседневное |
| Спойлер в тексте: скрыт, открывается кликом | history/view/history_view_element.cpp:1396 (анимация частиц в подмодуле lib_ui, не скачан) | messages/rich.rs:306, messages/rich.rs:649, messages/rich.rs:769 | частично | вместо движущихся частиц серая плашка; подробности вида у агента 8 | M | вид |
| Блок кода: язык, подсветка, копирование по клику на шапку | core/ui_integration.cpp:547 (подсветка в подмодуле lib_spellcheck, не скачан) | messages/rich.rs:585, messages/code.rs:110 | частично | подсветка своя и только для нескольких семейств языков (code.rs:38–63), остальные одним цветом | M | вид |
| Цитата и сворачиваемая цитата (3 строки, стрелка) | api/api_text_entities.cpp:251 (отрисовка в lib_ui, не скачан) | messages/rich.rs:564, messages/rich.rs:38 | есть | – | – | вид |
| Клик по моноширинному фрагменту копирует его | core/click_handler_types.cpp:879 | messages/rich.rs:777 | есть | – | – | повседневное |
| Ссылки: URL, скрытая ссылка с вопросом «открыть?», @имя, упоминание по id, /команда, e-mail, ссылки t.me внутри программы | core/click_handler_types.cpp:484, :746, :844 | messages/interact.rs:90, telegram/requests.rs:76 | есть | – | – | повседневное |
| Хештег и кештег: поиск по клику | core/click_handler_types.cpp:818, :829 | messages/interact.rs:105 | частично | клик запускает общий поиск слева, а не поиск в этом чате с вкладками «этот чат / мои / публичные» | S | повседневное |
| Телефон и номер карты в тексте | api/api_text_entities.cpp:202, :226 | messages/interact.rs:120, telegram/requests.rs:83 | частично | только копирование; нет поиска пользователя по номеру и меню карты (lang.strings:8965) | S | редкое |
| Таймкоды в тексте (0:45) перематывают видео или аудио | history/view/history_view_text_helper.cpp:23 | telegram/requests.rs:87, messages/interact.rs:121, media/playback.rs:72 | есть | – | – | редкое |
| Кастомные (Premium) эмодзи в тексте | data/stickers/data_custom_emoji.cpp:458 | telegram/requests.rs:86, ui/pictures.rs:285, messages/rich.rs:805 | есть | – | – | платное |
| Новые сущности: подстрочный, надстрочный, маркер, дата с меню «копировать дату / напомнить / в календарь» | api/api_text_entities.cpp:277, core/click_handler_types.cpp:934, :963 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет таких сущностей текста: 22 вида TextEntityType (api.tl:5143-5206), этих среди них нет; эталон: messageEntityFormattedDate (api/api_text_entities.cpp:256-281) | – | редкое |
| Выделение текста мышью, двойной клик — слово, тройной — всё, Ctrl+C | history/history_inner_widget.cpp:2257, :2772 | messages/rich.rs:668, messages/rich.rs:718, ui/frame.rs:322, messages/batch.rs:208 | частично | выделение текста не выходит за одно сообщение: протяжка в другое сообщение или за пузырь переходит в выбор сообщений, как в эталоне; нет выделения с клавиатуры (history/view/history_view_keyboard_text_selection.cpp:23); в буфер уходит только простой текст без оформления | M | повседневное |
| Текст с картинок при копировании выбранного (распознавание текста на фото) | history/view/history_view_copy_selection.cpp:95 | — | нет | распознавания текста на изображениях нет | L | редкое |
| Крупные эмодзи (1–3 штуки) без пузыря | history/view/media/history_view_large_emoji.cpp:56 | ui/pictures.rs:315, ui/bubble.rs:203 | есть | – | – | вид |
| Одиночный анимированный эмодзи и эффект по нажатию на него у обоих собеседников | history/view/media/history_view_sticker.cpp:148, history/view/history_view_emoji_interactions.cpp:59 | ui/pictures.rs:301, messages/taps.rs:130, messages/taps.rs:228 | есть | – | – | вид |
| ИИ-пересказ длинного сообщения | history/view/history_view_summary_header.cpp:102, api/api_transcribes.cpp:181 | messages/translate.rs:83, messages/about.rs:105 | частично | пересказ открывается в отдельном окне, а не заменяет текст в пузыре с шапкой «AI summary» | M | платное |
| Проверка фактов: блок под текстом | history/view/media/history_view_web_page.cpp:51, data/components/factchecks.cpp:131 | messages/hush.rs:14, ui/bubble.rs:587 | есть | – | – | редкое |

## Медиа в сообщениях

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Фото: размытая заглушка, превью, открытие во весь экран | history/view/media/history_view_photo.cpp:431 | ui/pictures.rs:92, telegram/td/content.rs:303 | есть | – | – | повседневное |
| Видео: обложка, длительность, загрузка с прогрессом и отменой, просмотр | history/view/media/history_view_gif.cpp:181 | telegram/td/content.rs:193, media/playback.rs:428 | частично | нет автопроигрывания без звука в ленте (data/data_auto_download.h:29) и воспроизведения до полной загрузки файла | L | повседневное |
| GIF: играет сам в ленте | history/view/media/history_view_gif.cpp:246 | telegram/td/content.rs:65, telegram/td/content.rs:230, ui/pictures.rs:135 | есть | – | – | повседневное |
| Альбом фото и видео мозаикой | history/view/media/history_view_media_grouped.cpp:72 | media/album.rs:181, ui/bubble.rs:350 | частично | альбом с несколькими подписями распадается на отдельные сообщения (album.rs:37); альбомы файлов и музыки не собираются в один пузырь (album.rs:18) | M | повседневное |
| Файл: имя, размер, загрузка и отмена, открыть, показать в папке | history/view/media/history_view_document.cpp:478 | telegram/td/content.rs:403, media/playback.rs:574, media/playback.rs:42 | частично | нет миниатюры у файлов-картинок и видео, отправленных файлом (document.cpp:542) | S | повседневное |
| Музыка: обложка, «исполнитель – название», длительность, плеер над чатом | history/view/media/history_view_document.cpp:807 | telegram/td/content.rs:411, media/player_bar.rs:716 | есть | – | – | повседневное |
| Голосовое: волна, перемотка по волне, точка «не прослушано», скорость | history/view/media/history_view_document.cpp:312 | media/playback.rs:264, media/playback.rs:677, media/playback.rs:824, media/player_bar.rs:448, telegram/td/content.rs:385 | есть | – | – | повседневное |
| Кружок: круг, превью, звук по клику, кольцо прогресса | history/view/media/history_view_gif.cpp:581 | ui/bubble.rs:198, media/playback.rs:509, telegram/td/content.rs:280 | есть | – | – | повседневное |
| Стикер: статичный, TGS, WEBM; клик показывает набор | history/view/media/history_view_sticker.cpp:89, :507 | ui/bubble.rs:183, telegram/td/content.rs:222 | частично | нет полноэкранного эффекта Premium-стикера (sticker.cpp:92) | M | вид |
| Кубик, дартс и другие dice с анимацией результата | history/view/media/history_view_dice.cpp:35, history/view/media/history_view_slot_machine.cpp:74, api/api_sending.cpp:845 | telegram/td/content.rs:235 | частично | игровой автомат 🎰 не рисуется (content.rs:237 возвращает None, остаётся текст); нельзя отправить: одиночный 🎲 уходит обычным текстом, `inputMessageDice` не используется; ставки (messageStakeDice) только строкой | M | редкое |
| Фото и видео под спойлером, открытие кликом | history/view/media/history_view_photo.cpp:205 (частицы в lib_ui, не скачан) | ui/pictures.rs:102, ui/pictures.rs:158 | частично | плашка «Спойлер» поверх размытой картинки вместо анимированных частиц | M | вид |
| Исчезающие фото и видео (один просмотр или таймер): просмотр | history/view/media/history_view_photo.cpp:493, chat_helpers/ttl_media_layer_widget.cpp:221 | telegram/td/content.rs:155, ui/pictures.rs:191 | частично | одноразовые голосовые и кружки не отличаются от обычных; отправить исчезающее нельзя (`self_destruct_type: None`, content.rs:137) | M | редкое |
| Строка «фото/видео исчезло» | history/history_item.cpp:3142 | telegram/td/content.rs:460 | есть | – | – | редкое |
| Платные медиа за звёзды: цена, покупка, показ купленного | history/view/media/history_view_media_grouped.cpp:855, :142 | telegram/td/content.rs:253, telegram/events.rs:285 | частично | видна только первая картинка (или размытая заглушка) и текст о цене; купить нельзя, остальные медиа набора не показываются | M | платное |
| Геопозиция и место с картой, клик открывает карту | history/view/media/history_view_location.cpp:96 | messages/places.rs:193, messages/places.rs:341 | есть | – | – | повседневное |
| Трансляция геопозиции: статус «обновляется до…», остановка своей | history/view/media/history_view_location.cpp:36 | messages/places.rs:98, messages/about.rs:136 | есть | – | – | редкое |
| Контакт карточкой с кнопками | history/view/media/history_view_contact.cpp:258 | messages/places.rs:253 | частично | нет кнопки «Добавить в контакты» прямо в карточке (есть «Написать», «Профиль», «Копировать номер») | S | повседневное |
| Игра бота: картинка, описание, запуск | history/view/media/history_view_game.cpp:31 | telegram/td/content.rs:249, telegram/events.rs:278, messages/interact.rs:173 | есть | – | – | редкое |
| Счёт (invoice): карточка и оплата | history/view/media/history_view_invoice.cpp:48 | telegram/td/content.rs:480, telegram/td/content.rs:669, bots/pay.rs:176 | частично | нет картинки товара и оформленной карточки, только текст и кнопка «Заплатить» | S | платное |
| Розыгрыш и его итоги карточкой | history/view/media/history_view_giveaway.cpp:77, :223 | telegram/events.rs:298, telegram/td/content.rs:683 | частично | текст без оформления: нет стикера, списка каналов-ссылок, списка победителей | M | платное |
| Подарки (звёзды, Premium, код, обычный и уникальный подарок) карточкой с кнопкой | history/view/media/history_view_premium_gift.cpp:70, history/view/media/history_view_unique_gift.cpp:98 | telegram/events.rs:180, telegram/td/content.rs:244, ui/bubble.rs:139 | частично | служебная строка и стикер; нет карточки с фоном, цены и кнопки «Посмотреть» (подробности у агента по подаркам) | M | платное |
| Пересланная история и упоминание в истории | history/view/media/history_view_story_mention.cpp:42 | telegram/td/content.rs:545, stories/story.rs:144 | частично | упоминание в истории показано как обычная пересылка, без круглой карточки «вас упомянули» | S | редкое |
| Личный звонок карточкой с кнопкой «перезвонить» | history/view/media/history_view_call.cpp:41 | calls/call.rs:306, telegram/td/content.rs:529 | есть | – | – | повседневное |
| Групповой звонок и звонок по ссылке карточкой | history/history_item.cpp:7792 | telegram/td/content.rs:534 | есть | – | – | редкое |
| Предложение фото профиля и дня рождения карточкой с кнопкой | history/view/media/history_view_userpic_suggestion.cpp:181, history/view/media/history_view_birthday_suggestion.cpp:103 | telegram/events.rs:235 | частично | только строка по центру, нет карточки с картинкой и кнопкой «Посмотреть / Принять» | M | редкое |
| Смена обоев и темы чата карточкой с превью | history/view/media/history_view_theme_document.cpp:129, history/view/media/history_view_service_box.cpp:39 | telegram/events.rs:132 | частично | только строка, нет превью и кнопки «Установить такие же» | M | редкое |
| HTML-виджеты в сообщениях | history/view/media/history_view_html_widget.cpp:85 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет такого содержимого (в api.tl нет widget; придёт messageUnsupported, api.tl:5137); эталон: messageMediaWidget (history/history_item.cpp:563) | – | редкое |
| Эфемерные сообщения («видно только вам») | history/view/media/history_view_ephemeral_plate.cpp:28, history/view/history_view_context_menu.cpp:3139 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет эфемерных сообщений (в api.tl нет ephemeral); эталон: ephemeral.sendMessage (data/components/ephemeral_messages.cpp:1040) | – | редкое |

## Опросы и чек-листы

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Опрос: голосование, один или несколько вариантов, проценты и полосы | history/view/media/history_view_poll.cpp:3480, :799 | messages/interact.rs:715, messages/interact.rs:233 | есть | – | – | повседневное |
| Викторина: верный и неверный ответ, пояснение, таймер закрытия, аватарки голосовавших | history/view/media/history_view_poll.cpp:1198, :733, :806, :718 | messages/interact.rs:743 | частично | пояснение к ответу не показывается (в `model::Poll` его нет); нет таймера автозакрытия и аватарок последних голосовавших | M | редкое |
| Отменить голос, остановить опрос | history/view/history_view_context_menu.cpp:2215, :2523 | ui/message_menu.rs:196, messages/polls.rs:316, messages/polls.rs:327 | есть | – | – | редкое |
| Кто голосовал (по вариантам) | info/polls/info_polls_results_inner_widget.cpp:219 | messages/about.rs:240 | частично | первые 50 человек на вариант без догрузки остальных | S | редкое |
| Создание опроса и викторины | boxes/create_poll_box.cpp:1315 | messages/polls.rs:142, messages/polls.rs:256, chats/chat_menu.rs:177 | частично | есть вопрос, варианты, анонимность, несколько ответов, викторина с пояснением; нет срока действия, оформления текста, новых опций (lang.strings:7929–7947: добавление вариантов участниками, переголосование, перемешивание, скрытие результатов, ограничения). Невозможная часть (нет в TDLib 1.8.61): добавление вариантов участниками, запрет переголосования, перемешивание, скрытие результатов, только для подписчиков: этих полей нет в inputMessagePoll и pollType* (api.tl:5428, 396, 401); эталон: boxes/create_poll_box.cpp:1315 | M | редкое |
| Новое в опросах: ответ на вариант, добавить и удалить вариант, ссылка на вариант, медиа в вариантах | history/view/history_view_context_menu.cpp:2221, :2247, :2270, history/view/history_view_add_poll_option.cpp:518 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет методов для вариантов: pollOption несёт только текст (api.tl:390), есть лишь setPollAnswer, getPollVoters, stopPoll (api.tl:11722-11736); эталон: messages.addPollAnswer (api/api_polls.cpp:391) | – | редкое |
| Чек-лист: показ, отметка задач, прогресс | history/view/media/history_view_todo_list.cpp:99, :331 | messages/tasks.rs:67, messages/tasks.rs:141 | есть | – | – | платное |
| Добавить задачу в чужой или свой чек-лист | history/view/history_view_context_menu.cpp:865 | messages/about.rs:152, messages/tasks.rs:117 | есть | – | – | платное |
| Создать и изменить чек-лист | boxes/edit_todo_list_box.cpp:889 | — | нет | `inputMessageChecklist` и `editMessageChecklist` не используются, пункта меню нет | M | платное |
| Ответ на конкретную задачу чек-листа | history/view/history_view_context_menu.cpp:847 | — | нет | `checklist_task_id` в ответе не задаётся | S | редкое |

## Превью ссылок

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Превью страницы над или под текстом: сайт, заголовок, описание, маленькое или большое фото | history/view/media/history_view_web_page.cpp:271, :983 | messages/previews.rs:67, messages/previews.rs:113 | есть | – | – | повседневное |
| Особые превью (канал, группа, бот, набор стикеров, тема, обои, история, сообщение, подарок, звонок) с кнопкой действия | history/view/media/history_view_web_page.cpp:167, data/data_web_page.h:26 | messages/previews.rs:70 | частично | общий вид для всех; нет кнопок «Открыть канал / Посмотреть стикеры / Написать» и вложений (стикеры набора, аудио, документ) | M | повседневное |
| Видео, GIF и коллаж в превью | history/view/media/history_view_web_page.cpp:319 | messages/previews.rs:144, messages/previews.rs:80 | частично | только значок Play и переход по ссылке, ничего не играет на месте; из альбома берётся первая картинка | M | повседневное |
| Кнопка «Быстрый просмотр» (Instant View) | history/view/media/history_view_web_page.cpp:172 | messages/previews.rs:201, messages/article.rs:326 | есть | – | – | повседневное |
| Превью ссылки над полем ввода до отправки, крестик отключает | history/view/controls/history_view_webpage_processor.cpp:135 | messages/link_bar.rs:38, messages/link_bar.rs:84 | частично | нет картинки; нет настроек (над или под текстом, крупное или мелкое медиа, выбор ссылки) — history/view/controls/history_view_draft_options.cpp:1182 | M | повседневное |

## Служебные сообщения

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Строка по центру с переходом к связанному сообщению | history/view/history_view_service_message.cpp:611 | ui/bubble.rs:117 | есть | – | – | вид |
| Группа и канал: создание, название, вход и выход, добавление и удаление, по ссылке и по заявке, смена владельца | history/history_item.cpp:6287, :6357, :6427, :6914 | telegram/events.rs:69 | есть | – | – | повседневное |
| Смена и удаление фото группы | history/history_item.cpp:6451 | telegram/events.rs:83 | частично | новое фото не показывается под строкой | S | вид |
| «Закреплено сообщение» с цитатой и переходом | history/history_item.cpp:6489 | telegram/events.rs:120 | есть | – | – | повседневное |
| Темы форума: создана, переименована, закрыта, скрыта | history/history_item.cpp:6977, :6996 | telegram/events.rs:151 | есть | – | – | редкое |
| Автоудаление, снимок экрана, тема и обои, голос за группу, «теперь в Telegram», сближение | history/history_item.cpp:6779, :6546, :6852, :7261, :6645, :6656 | telegram/events.rs:129 | есть | – | – | редкое |
| Видеочат: запланирован, начат, завершён, приглашение | history/history_item.cpp:6714, :6761, :6848 | telegram/td/content.rs:472, telegram/events.rs:250 | есть | – | – | редкое |
| Игры, оплата, возврат, данные мини-приложения, доступ бота, выбранные для бота люди | history/history_item.cpp:6493, :6501, :7286, :6953, :6569, :7092 | telegram/events.rs:168, telegram/events.rs:212, telegram/td/content.rs:490 | есть | – | – | редкое |
| Платные сообщения (цена, возврат), предложенные посты, предложение купить подарок, подарок TON, приз-звёзды | history/history_item.cpp:7685, :7715, :7761, :7815, :7318, :7331 | — | нет | восемь видов (messagePaidMessagePriceChanged, messagePaidMessagesRefunded, messageDirectMessagePriceChanged, messageSuggestedPost*, messageUpgradedGiftPurchaseOffer*, messageGiftedTon, messageGiveawayPrizeStars, messageRefundedUpgradedGift) падают в «не поддерживается» (content.rs:497) | S | платное |
| Telegram Passport: «данные отправлены» | history/history_item.cpp:6605 | — | нет | messagePassportDataSent не разбирается | S | редкое |

## Контекстное меню сообщения

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Ответить | history/history_inner_widget.cpp:3388 | ui/message_menu.rs:109 | есть | – | – | повседневное |
| Цитировать выделенное | history/history_inner_widget.cpp:3385 | ui/message_menu.rs:78, messages/quotes.rs:59 | есть | – | – | повседневное |
| Изменить | history/history_inner_widget.cpp:3103 | ui/message_menu.rs:118 | есть | – | – | повседневное |
| Закрепить и открепить | history/history_inner_widget.cpp:3139 | ui/message_menu.rs:168 | есть | – | – | повседневное |
| Копировать текст и «Копировать выделенное» | history/history_inner_widget.cpp:3764, :3482 | ui/message_menu.rs:101, ui/message_menu.rs:164 | есть | – | – | повседневное |
| Копировать ссылку, e-mail, хештег, имя под курсором | history/history_inner_widget.cpp:3628 (lang.strings:5674–5680) | ui/message_menu.rs:71, messages/rich.rs:686 | есть | – | – | повседневное |
| Копировать ссылку на сообщение или пост | history/view/history_view_context_menu.cpp:1656 | messages/about.rs:89, messages/about.rs:212 | есть | – | – | повседневное |
| Переслать | history/history_inner_widget.cpp:3552 | ui/message_menu.rs:184 | есть | – | – | повседневное |
| Удалить | history/view/history_view_context_menu.cpp:1125 | ui/message_menu.rs:246 | есть | – | – | повседневное |
| Выбрать | history/history_inner_widget.cpp:3271 | ui/message_menu.rs:301 | есть | – | – | повседневное |
| «Выбрать до этого сообщения» | history/history_inner_widget.cpp:3367 | messages/batch.rs:124, messages/batch.rs:269, ui/message_menu.rs:310 | есть | – | – | редкое |
| Пожаловаться | history/history_inner_widget.cpp:3581 | messages/about.rs:181 | есть | – | – | редкое |
| Заблокировать отправителя из меню сообщения | history/history_inner_widget.cpp:3595 | — | нет | блокировка есть только в профиле (people/profile.rs:800) | S | редкое |
| Сохранить как… и копировать изображение | history/history_inner_widget.cpp:3159, :3162 | ui/message_menu.rs:151, media/save.rs:41, media/save.rs:63 | есть | – | – | повседневное |
| Показать в папке, открыть во внешнем плеере | history/history_inner_widget.cpp:3203 | ui/message_menu.rs:225, ui/message_menu.rs:235 | есть | – | – | повседневное |
| Отменить загрузку | history/history_inner_widget.cpp:3177 | media/playback.rs:65, telegram/td/files.rs:86 | частично | отмена только кликом по значку файла, пункта меню нет | S | редкое |
| Сохранить GIF в свои | history/history_inner_widget.cpp:3197 | ui/message_menu.rs:217 | есть | – | – | повседневное |
| Стикер: посмотреть набор, в избранные | history/history_inner_widget.cpp:3700, :3711 | messages/about.rs:114, ui/bubble.rs:187 | есть | – | – | повседневное |
| Перевести (всё или выделенное) | history/history_inner_widget.cpp:3779, :3493 | ui/message_menu.rs:137 | есть | – | – | повседневное |
| Статистика поста | history/history_inner_widget.cpp:3150 | messages/about.rs:173 | есть | – | – | редкое |
| Посмотреть ответы или ветку («View N replies») | history/history_inner_widget.cpp:3084 | messages/interact.rs:681, telegram/requests.rs:755 | частично | открываются только комментарии постов канала; ветки ответов в группах пунктом меню не открываются | M | редкое |
| Неотправленное: «Отправить ещё раз», отменить отправку | history/view/history_view_context_menu.cpp:1187 | ui/message_menu.rs:87, telegram/td/sending.rs:178 | частично | нет «Отменить отправку» у загружаемого файла | S | редкое |
| Изменить подпись, пока файл ещё загружается | history/history_inner_widget.cpp:3567 | — | нет | – | S | редкое |
| Добавить или изменить проверку фактов | history/history_inner_widget.cpp:3122, ui/boxes/edit_factcheck_box.cpp:16 | — | нет | `setMessageFactCheck` не вызывается; доступно только фактчекерам | S | редкое |
| Сохранить звук для уведомлений из сообщения | history/view/history_view_context_menu.cpp:2564 | — | нет | добавление своего звука есть только в настройках (settings/tunes.rs:188) | S | редкое |
| Сведения о наборе эмодзи («в сообщении эмодзи из набора…») | history/view/history_view_context_menu.cpp:2998 | — | нет | – | S | платное |
| Строка внизу меню: когда отправлено и изменено, автор | history/view/history_view_context_menu.cpp:2602 | — | нет | – | S | редкое |
| Ответить с таймкодом (у видео и аудио) | menu/menu_timecode_action.cpp:23 | — | нет | – | S | редкое |
| Оценить расшифровку голосового | menu/menu_item_rate_transcribe.cpp:30 | — | нет | `rateSpeechRecognition` не вызывается | S | редкое |

## Выбор нескольких сообщений

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Режим выбора: клик по сообщению, протяжка по ленте, клик по времени, альбом целиком, до 100 штук, круглые галочки | history/history_inner_widget.cpp:2686, :2705, :5800, :3343 | messages/batch.rs:60, messages/batch.rs:193, messages/batch.rs:297, messages/batch.rs:372, messages/batch.rs:777 | есть | меню выбранного сообщения — messages/batch.rs:725; диапазон по Shift+клику есть только в Rustgram | – | повседневное |
| Панель вместо шапки: «Переслать N», «Удалить N», отмена | history/view/history_view_top_bar_widget.cpp:123 | messages/batch.rs:648 | есть | – | – | повседневное |
| Копировать выбранные как текст с авторами и временем | history/history_inner_widget.cpp:3481 | messages/batch.rs:172, messages/batch.rs:637 | есть | – | – | повседневное |
| Закрепить или открепить выбранные, отправить выбранные отложенные сейчас | history/history_inner_widget.cpp:3439, history/view/history_view_context_menu.cpp:639 | — | нет | – | S | редкое |
| Скачать или сохранить выбранные файлы разом | menu/menu_item_download_files.cpp:80 | — | нет | – | M | редкое |
| Esc снимает выбор | history/history_widget.cpp:11750 | ui/frame.rs:291 | есть | – | – | вид |

## Пересылка

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Окно выбора чатов с поиском, несколько получателей сразу | window/window_peer_menu.cpp:3112, boxes/share_box.cpp:253 | messages/forward.rs:54, messages/forward.rs:90, kit/boxes.rs:668 | частично | нет поля комментария к пересылке, вкладок папок, выбора темы форума у получателя | M | повседневное |
| Скрыть имя отправителя | ui/chat/forward_options_box.cpp:16 (lang.strings:7522) | kit/boxes.rs:689, messages/forward.rs:213 | есть | – | – | повседневное |
| Скрыть подписи к медиа при пересылке | ui/chat/forward_options_box.cpp:16 (lang.strings:7524) | — | нет | `messageCopyOptions.remove_caption` не задаётся (forward.rs:207) | S | редкое |
| Панель «N пересылаемых сообщений» над полем ввода: свой текст, смена получателя, отмена | history/view/controls/history_view_forward_panel.cpp:48, :251 | — | нет | пересылка уходит сразу из окна выбора, дописать сообщение нельзя | M | повседневное |
| Перетащить сообщение или выделенный текст мышью в другой чат | history/history_inner_widget.cpp:2372 | — | нет | – | M | редкое |
| Быстрая пересылка частым получателям (правый клик по кнопке «поделиться») | history/view/history_view_top_peers_selector.cpp:92, history/history_inner_widget.cpp:2902 | — | нет | – | M | редкое |
| Предложение поставить тег после пересылки в «Избранное» | history/view/history_view_self_forwards_tagger.cpp:45 | — | нет | – | S | редкое |

## Ответ и цитата

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Ответ: панель над полем ввода с отменой | history/history_widget.cpp:11140 | ui/composer.rs:84, ui/composer.rs:162 | есть | – | – | повседневное |
| Двойной клик по сообщению: ответ или быстрая реакция (настройка) | history/history_inner_widget.cpp:2772, settings/sections/settings_chat.cpp:1298 | ui/bubble.rs:259, settings/window/main_page.rs:306 | есть | – | – | повседневное |
| Ctrl+↑ и Ctrl+↓ выбирают сообщение для ответа | history/history_widget.cpp:9965 | app/keys.rs:75 | есть | – | – | вид |
| Цитата части сообщения в ответе | history/view/controls/history_view_draft_options.cpp:1464 | messages/quotes.rs:26, messages/quotes.rs:59 | есть | – | – | повседневное |
| Окно настроек ответа: обновить цитату, показать в чате, «не отвечать» | history/view/controls/history_view_draft_options.cpp:1780, :1150, :1162 | — | нет | клик по панели ответа ничего не открывает | M | редкое |
| Ответить в другом чате | history/view/controls/history_view_draft_options.cpp:1139 | — | нет | `inputMessageReplyToExternalMessage` не используется | M | редкое |
| Свайп по сообщению для ответа (тачпад, сенсорный экран) | history/history_inner_widget.cpp:566 | — | нет | – | M | редкое |
| Ответ рисунком поверх фото | history/view/history_view_draw_to_reply.cpp:22 | — | нет | нужен редактор изображений | L | редкое |

## Правка

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Правка текста и подписи с сохранением оформления | history/history_widget.cpp:11289, api/api_editing.cpp:510 | ui/composer.rs:94, telegram/td/sending.rs:200 | есть | – | – | повседневное |
| Замена фото, видео или файла при правке | boxes/edit_caption_box.cpp:238 | media/attach.rs:243, ui/composer.rs:46 | частично | нет редактора фото при замене (edit_caption_box.cpp:730) | M | редкое |
| Стрелка вверх в пустом поле открывает правку последнего своего сообщения | history/history_widget.cpp:9938 | — | нет | – | S | повседневное |
| Правка или отключение превью ссылки при правке сообщения | history/view/controls/history_view_webpage_processor.cpp:135 | messages/link_bar.rs:42 | нет | при правке панель превью нарочно выключена | S | редкое |
| Вопрос «отменить правку?», если текст изменён | history/history_widget.cpp:11769 | ui/composer.rs:111 | нет | правка отменяется без вопроса | S | редкое |
| Счётчик превышения длины сообщения или подписи | history/view/controls/history_view_characters_limit.cpp:27, history/history_widget.cpp:11042 | — | нет | длина не проверяется до ответа сервера | S | редкое |

## Удаление

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Удалить у себя или у всех (галочка), один или много | boxes/delete_messages_box.cpp:40, :113 | kit/boxes.rs:535, telegram/td/sending.rs:269, messages/batch.rs:37 | есть | – | – | повседневное |
| Удаление админом с опциями: пожаловаться на спам, удалить всё от автора, забанить | boxes/moderate_messages_box.cpp:454 | groups/manage/members.rs:142, groups/manage/sure.rs:217 | частично | эти действия есть только в меню участника, в окне удаления сообщения их нет | M | редкое |
| Удалить сообщения за выбранные дни (календарь) | window/window_session_controller.cpp:3152 | messages/dates.rs:246 | есть | – | – | редкое |
| Пометка в окне удаления про автоудаление и что удалится у собеседника | boxes/delete_messages_box.cpp:219 | kit/boxes.rs:538 | есть | – | – | вид |

## Закрепление

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Закрепить: «также для собеседника» или «уведомить участников» | boxes/pin_messages_box.cpp:198, :86 | kit/boxes.rs:702, messages/pinned.rs:103 | есть | – | – | повседневное |
| Панель закреплённого над чатом, клик листает закрепы, номер «#N» | history/view/history_view_pinned_bar.cpp:229 | messages/pinned.rs:146 | частично | нет миниатюры медиа, сегментной полоски слева по числу закрепов, кнопки бота из закреплённого сообщения | M | повседневное |
| Скрыть панель закреплённого | window/window_peer_menu.cpp:4183 | messages/pinned.rs:212 | есть | – | – | повседневное |
| Раздел «Закреплённые сообщения» лентой (кнопка списка на панели) | history/view/history_view_pinned_section.cpp:141 | — | нет | загружаются до 50 закрепов только для панели (pinned.rs:70) | M | повседневное |
| Открепить все | history/view/history_view_pinned_section.cpp:321 | chats/chat_menu.rs:221, groups/manage/sure.rs:175 | есть | – | – | редкое |

## Отложенные и «без звука»

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Правая кнопка на «Отправить»: без звука | menu/menu_send.cpp:731 | messages/later.rs:140, messages/later.rs:151 | есть | – | – | повседневное |
| Отправить позже: выбор дня и времени | history/view/history_view_schedule_box.cpp:214, ui/boxes/choose_date_time.cpp:157 | messages/later.rs:179, messages/later.rs:193 | частично | день и время вводятся текстом (плюс три готовых кнопки), нет календаря и прокрутки времени | S | вид |
| «Отправить, когда будет в сети» | menu/menu_send.cpp:827 | messages/later.rs:343 | частично | такие сообщения показываются в списке, но выбрать этот режим нельзя (`SendWhenOnline` не используется) | S | редкое |
| Повтор отложенного (ежедневно, еженедельно…) | ui/boxes/choose_date_time.cpp:420 | — | нет | `repeat_period` всегда 0 (later.rs:52) | S | платное |
| Напоминание себе в «Избранном» | menu/menu_send.cpp:820 | messages/later.rs:157 | есть | – | – | редкое |
| Раздел отложенных сообщений лентой с правкой и меню | history/view/history_view_scheduled_section.cpp:157 | messages/later.rs:336, messages/later.rs:390 | частично | окно-список с кнопками «Отправить / Время / Удалить»; нет ленты с пузырями, правки текста и ответа | M | редкое |
| Тихие посты канала (колокольчик у поля) | history/history_widget.cpp:636 | messages/hush.rs:50 | есть | – | – | редкое |

## Черновики

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Черновик на каждый чат и тему, синхронизация с другими устройствами, ответ в черновике | history/history_widget.cpp:2491 | chats/drafts.rs:134, chats/drafts.rs:172, chats/drafts.rs:231 | есть | – | – | повседневное |
| Отложить набранное в сторону и вернуть (stash) | history/view/controls/history_view_compose_stash.cpp:85, history/view/history_view_corner_buttons.cpp:265 | — | нет | – | M | редкое |

## Оформление при вводе

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Меню поля и клавиши: жирный, курсив, подчёркнутый, зачёркнутый, моно, спойлер, цитата, без оформления | chat_helpers/message_field.cpp:567 (само меню в подмодуле lib_ui, не скачан; строки lang.strings:6445–6459) | kit/input_menu.rs:133, kit/input_menu.rs:159, kit/input.rs:52 | есть | – | – | повседневное |
| Вставить и изменить ссылку (Ctrl+K) | chat_helpers/message_field.cpp:149, :452 | messages/format.rs:20, messages/format.rs:45 | есть | – | – | повседневное |
| Блок кода с выбором языка | chat_helpers/message_field.cpp:328 | messages/format.rs:28, kit/input.rs:247 | есть | – | – | редкое |
| Markdown в набранном тексте (**жирный**, __курсив__, ```код```): в поле сообщения эталона разметка при наборе не заменяется (`instantMarkdown = false`), а применяется при отправке; замена при наборе есть только в редакторе статей (iv/editor/iv_editor_widget.cpp:6590) | chat_helpers/message_field.h:87, chat_helpers/message_field.cpp:604, lib_ui/ui/widgets/fields/input_field.cpp:4459 | telegram/written.rs:204, telegram/td/sending.rs:157 | есть | – | – | повседневное |
| Вставка из буфера с оформлением, предложение применить Markdown | chat_helpers/rich_paste_toast.cpp:36, history/history_widget.cpp:1594 | kit/input_clip.rs:238, kit/input_clip.rs:247, kit/input_clip.rs:311, kit/input.rs:722, app/hidden.rs:41 | частично | копия и вставка с оформлением есть в обе стороны с Telegram Desktop: копия кладёт в буфер и его форматы `application/x-td-field-text` и `-tags` (без метки упоминания по имени: ей нужен ключ доступа пользователя, которого TDLib не отдаёт). Невозможная часть (нет в TDLib 1.8.61): предложение применить Markdown относится к редактору статей (chat_helpers/rich_paste_toast.cpp:40-43), см. строку «Редактор „Статья“» | – | редкое |
| Отмена и повтор ввода (Ctrl+Z, Ctrl+Y) | lang/lang_translator.cpp:38 (сама отмена в QTextEdit и lib_ui, не скачан) | kit/input_history.rs:44, kit/input_body.rs:203, kit/input.rs:69 | есть | – | – | повседневное |
| Клавиши правки: Ctrl+←/→ по словам, Ctrl+Backspace, Shift+↑/↓, двойной клик по слову | в подмодуле lib_ui (не скачан), поведение QTextEdit | kit/input_words.rs:60, kit/input.rs:72, kit/input.rs:763 | есть | – | – | повседневное |
| Проверка орфографии с подсказками в меню | chat_helpers/message_field.cpp:207, chat_helpers/spellchecker_common.cpp:235, settings/sections/settings_advanced.cpp:992 | — | нет | поиск spell и «орфограф» в src/ пуст | L | повседневное |
| Кастомные эмодзи в поле ввода | chat_helpers/message_field.cpp:595 | ui/composer.rs:225 | есть | – | – | платное |
| Редактор «Статья»: заголовки, списки, таблицы, кнопки в сообщении | history/history_widget.cpp:369, iv/editor/iv_editor_box.cpp:138 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет «богатых» сообщений: messageText и inputMessageText несут только formattedText (api.tl:4637, 5295); эталон: флаг rich_message (apiwrap.cpp:4983) | – | редкое |
| ИИ-редактор текста: перевод, стиль, исправление | boxes/compose_ai_box.cpp:2265, menu/menu_send.cpp:886 | — | невозможно | нет в TDLib 1.8.61: в TDLib нет ИИ-правки текста (в api.tl нет compose, tone, proofread; ближайшее summarizeMessage, api.tl:11066); эталон: messages.composeMessageWithAI (api/api_compose_with_ai.cpp:107). Обычный перевод есть отдельно: translateText (api.tl:11054) | – | платное |

## Поле ввода и отправка

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Отправка по Enter или Ctrl+Enter (настройка), Shift+Enter — новая строка | settings/sections/settings_chat.cpp:892 | kit/input.rs:66, kit/input.rs:846, settings/window/main_page.rs:302 | есть | – | – | повседневное |
| Поле растёт по тексту до предела высоты | history/history_widget.cpp:9756 | ui/conversation.rs:492 | есть | – | – | вид |
| Вставка картинки или файлов из буфера обмена | history/history_widget.cpp:687 | media/attach.rs:223, ui/mod.rs:490 | есть | – | – | повседневное |
| Перетаскивание файлов в окно | history/history_drag_area.cpp:111, :240, :278 | ui/frame.rs:328 | частично | нет двух зон «как фото» и «как файл» и подсветки при наведении; файлы сразу попадают в окно отправки | M | повседневное |
| Скрепка: выбор файлов (и Ctrl+O) | history/history_widget.cpp:6943, :9987 | ui/conversation.rs:484, media/attach.rs:206 | частично | Ctrl+O не привязан | S | повседневное |
| Меню скрепки: фото или видео, файл, опрос, чек-лист, геопозиция, музыка, боты | inline_bots/bot_attach_web_view.cpp:3146 | chats/chat_menu.rs:177, chats/chat_menu.rs:183 | частично | у скрепки меню нет; опрос и геопозиция лежат в меню чата, чек-листа и музыки нет | M | повседневное |
| Окно отправки файлов: превью, подпись с оформлением, отправить или отменить | boxes/send_files_box.cpp:714, :2400 | media/attach.rs:295, ui/mod.rs:508 | есть | – | – | повседневное |
| Сжать или отправить как файл | boxes/send_files_box.cpp:1019 | media/attach.rs:423, telegram/td/content.rs:115 | есть | – | – | повседневное |
| Группировать в альбом или отправлять по одному | boxes/send_files_box.cpp:1379 | telegram/td/sending.rs:166 | нет | несколько файлов всегда уходят альбомом | S | редкое |
| Добавить ещё, убрать один файл, изменить порядок | boxes/send_files_box.cpp:1266, :496 | media/attach.rs:253 | частично | добавить можно вставкой или перетаскиванием, убрать отдельный файл и поменять порядок нельзя | M | повседневное |
| Спойлер на медиа при отправке | boxes/send_files_box.cpp:600 | media/attach.rs:429 | частично | один флажок на все файлы, а не на каждый | S | редкое |
| Редактор фото перед отправкой (обрезка, рисование) | boxes/send_files_box.cpp:1754, :1987 | — | нет | нужен редактор изображений | L | повседневное |
| Подпись над медиа | menu/menu_send.cpp:756 | — | нет | `show_caption_above_media` всегда false (content.rs:136) | S | редкое |
| Высокое качество фото, обложка видео, цена за медиа | menu/menu_send.cpp:852, :767, :865 | — | нет | – | M | платное |
| Кнопка эмодзи в поле подписи | boxes/send_files_box.cpp:1639 | — | нет | – | S | редкое |
| Подсказки после @: участники группы и инлайн-боты | chat_helpers/field_autocomplete.cpp:109 | messages/hints.rs:73, messages/hints.rs:124 | есть | – | – | повседневное |
| Подсказки после /: команды бота | chat_helpers/field_autocomplete.cpp:111 | messages/hints.rs:84, telegram/requests.rs:495 | частично | команды берутся только у бота в личном чате; в группах с несколькими ботами списка нет | S | повседневное |
| Подсказки после #: недавние хештеги | chat_helpers/field_autocomplete.cpp:110 | messages/hints.rs:156 | есть | – | – | редкое |
| Подсказки эмодзи после двоеточия и слова | chat_helpers/emoji_suggestions_widget.cpp:718, settings/sections/settings_stickers.cpp:751 | messages/hints.rs:193 | есть | – | – | повседневное |
| Подсказка стикеров по набранному эмодзи | chat_helpers/field_autocomplete.cpp:112 | — | нет | `getStickers`/`searchStickers` вызываются только в панели (stickers/panel_find.rs:360) | M | повседневное |
| Автозамена смайликов вроде :) на эмодзи (настройка) | chat_helpers/message_field.cpp:600, settings/sections/settings_stickers.cpp:739 | kit/input_replaces.rs:8, kit/input_replaces.rs:26, kit/input_body.rs:226 | частично | есть знаки (`--`, `<<`, `>>`, `:o`, `xD`) и эмодзи по `:имени:` из emoji_autocomplete.json, с откатом по Backspace; нет пар вроде `:)` (их список в codegen, не скачан) и настройки: замены включены всегда | S | повседневное |
| Кнопка команд бота, кнопка мини-приложения, клавиатура бота под полем | history/history_widget.cpp:346, history/view/controls/history_view_bot_menu_button.cpp:55 | ui/conversation.rs:521, messages/interact.rs:269, messages/interact.rs:323 | есть | – | – | повседневное |
| Отправка от имени канала или анонимно (кнопка-аватар) | ui/chat/choose_send_as.cpp:172 | groups/journal.rs:724 | есть | – | – | редкое |
| Медленный режим: таймер на кнопке отправки | history/history_widget.cpp:1416 | ui/conversation.rs:595, chats/recent.rs:272, ui/composer.rs:135 | есть | – | – | редкое |
| Запись голосового и кружка | history/view/controls/history_view_voice_record_bar.cpp:2525 | media/record_bar.rs:450, media/record_bar.rs:1308, media/record_trim.rs:67, media/record.rs:533, media/record.rs:962 | есть | – | – | повседневное |
| Диктовка: голос в текст на устройстве | settings/sections/settings_dictation.cpp:141, history/view/controls/history_view_voice_live_text.cpp:236 | — | нет | нужна своя модель распознавания | L | редкое |
| Кнопки вместо поля: «Подписаться», «Вступить», «Начать», уведомления, «Обсудить» | history/history_widget.cpp:327 | ui/conversation.rs:76 | частично | нет «Разблокировать» в чате с заблокированным (есть только в профиле, people/profile.rs:632) | S | повседневное |
| Пояснение, что в чате нельзя слать текст или отдельные виды медиа | chat_helpers/message_field.cpp:1346 | ui/composer.rs:73 | частично | проверяется только право писать вообще; запреты на медиа, стикеры, опросы узнаются по ошибке сервера | M | редкое |
| Эффект сообщения: выбор в меню кнопки отправки | menu/menu_send.cpp:43 | messages/effects.rs:119, messages/later.rs:143 | частично | только бесплатные эмодзи-эффекты; нет Premium-эффектов и поиска | S | платное |
| Эффект сообщения: значок у времени и проигрывание при отправке и получении | history/view/history_view_bottom_info.cpp:89, history/view/history_view_emoji_interactions.cpp:157 | messages/effects.rs:179, messages/effects.rs:94 | есть | – | – | вид |
| Платные сообщения: цена за сообщение и подтверждение | history/history_widget.cpp:6037, :6572 | — | нет | `paid_message_star_count` не задаётся, цена чата не читается | M | платное |
| Предложить пост каналу (цена, время) | history/view/controls/history_view_suggest_options.cpp:308 | — | нет | – | L | платное |

## Реакции

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Поставить и снять реакцию кликом по чипу | history/view/reactions/history_view_reactions.cpp:449 | messages/interact.rs:201, messages/interact.rs:671 | есть | – | – | повседневное |
| Полоса реакций над контекстным меню | history/view/reactions/history_view_reactions_selector.cpp:205, :1411 | messages/reactions.rs:591, 609, 732 | частично | полоса над меню и раскрытие во весь список есть; панель всех кастомных эмодзи с поиском в эталоне только у Premium (`customAllowed`, history_view_reactions_selector.cpp:221, 1046), её нет | S | повседневное |
| Кнопка реакции, всплывающая у сообщения при наведении | history/view/reactions/history_view_reactions_button.cpp:67, settings/sections/settings_chat.cpp:919 | messages/corner.rs:284, 337, 521 | частично | нет выключателя `lng_settings_chat_corner_reaction` в настройках чатов | S | вид |
| Быстрая реакция двойным кликом и её выбор в настройках | settings/sections/settings_chat.cpp:900, :1301 | messages/quick.rs:48, messages/quick.rs:53, settings/window/main_page.rs:308 | есть | – | – | повседневное |
| Анимация поставленной реакции (эффект вокруг чипа) | ui/effects/reaction_fly_animation.cpp:66 | messages/interact.rs:404, telegram/requests.rs:462 | есть | – | – | вид |
| Показ кастомных эмодзи-реакций | history/view/reactions/history_view_reactions.cpp:41 | messages/interact.rs:630 | есть | – | – | платное |
| Список отреагировавших с вкладками по реакциям | history/view/reactions/history_view_reactions_list.cpp:670, history/view/reactions/history_view_reactions_tabs.cpp:130 | messages/reacted.rs:73, 148, 242 | есть | – | – | повседневное |
| Платные реакции звёздами: отправка, сумма, топ отправителей, анонимность | payments/ui/payments_reaction_box.cpp:454, history/view/history_view_paid_reaction_toast.cpp:138 | messages/interact.rs:203, messages/interact.rs:628 | частично | счётчик звёзд показан, но нажатие отвечает «пока не поддерживаются»; `addPendingPaidMessageReaction` не вызывается | M | платное |
| Теги в «Избранном»: реакция-тег, ряд тегов над чатом, имя тега | history/view/history_view_context_menu.cpp:2777, :1446 | chats/tags.rs:57, chats/tags.rs:98, chats/tags.rs:185 | частично | чип не в форме ярлыка; нет меню тега на самом сообщении («фильтровать по тегу», «удалить тег») | S | платное |
| Кнопка перехода к непрочитанным реакциям, правый клик читает все | history/view/history_view_corner_buttons.cpp:223, :348 | messages/unread.rs:196, messages/unread.rs:235 | есть | – | – | повседневное |
| Админ: удалить чужую реакцию, пожаловаться на неё | history/view/reactions/history_view_reactions_list.cpp:521 | — | нет | `reportMessageReactions` не вызывается. Невозможная часть (нет в TDLib 1.8.61): удаление чужой реакции: removeMessageReaction снимает только свою (api.tl:11614); эталон: messages.deleteParticipantReaction (apiwrap.cpp:1710). Жалоба возможна: reportMessageReactions (api.tl:14351) | S | редкое |

## Перевод, расшифровка, «кто прочитал»

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Перевод сообщения или выделенного в окне | boxes/translate_box.cpp:447 | messages/translate.rs:30, messages/translate.rs:113 | частично | только на русский (язык зашит), нет выбора языка (:491) и определения исходного языка; «иностранность» текста угадывается по буквам (translate.rs:19) | S | повседневное |
| Панель «Перевести весь чат» над лентой | history/view/history_view_translate_bar.cpp:224 | — | нет | – | M | платное |
| Настройки перевода: язык, «не переводить», скрыть кнопку | ui/boxes/choose_language_box.cpp:380 | — | нет | – | S | редкое |
| Расшифровка голосовых и кружков | history/view/history_view_transcribe_button.cpp:77, api/api_transcribes.cpp:158 | media/speech.rs:47, ui/message_menu.rs:98 | частично | вызывается из меню и показывает текст в окне; нет кнопки у самого сообщения и текста под ним | M | платное |
| Кто прочитал (малые группы) и когда прочитано (личный чат) | api/api_who_reacted.cpp:594, history/view/history_view_context_menu.cpp:2651 | messages/seen.rs:68, messages/seen.rs:149 | есть | – | – | повседневное |

## Навигация по истории

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Кнопка «вниз» со счётчиком непрочитанных | history/view/history_view_corner_buttons.cpp:182 | messages/history.rs:882, messages/history.rs:898, messages/unread.rs:227, messages/unread.rs:322 | есть | – | – | повседневное |
| Возврат «вниз» к сообщению, с которого перешли по ответу | history/view/history_view_corner_buttons.cpp:308 | messages/history.rs:619, messages/history.rs:826, messages/history.rs:835 | есть | – | – | повседневное |
| Кнопка перехода к непрочитанным упоминаниям | history/view/history_view_corner_buttons.cpp:220 | messages/unread.rs:196, messages/unread.rs:257 | есть | – | – | повседневное |
| Чат открывается на первом непрочитанном, прочитанным помечается видимое | history/history_widget.cpp:3476 | messages/unread.rs:74, messages/unread.rs:156 | есть | – | – | повседневное |
| Переход к дню через календарь | window/window_session_controller.cpp:3152 | messages/dates.rs:72, messages/dates.rs:277 | есть | – | – | редкое |
| Подгрузка истории вверх и вниз, прыжок к сообщению по ссылке или ответу | history/history_widget.cpp:3476 | messages/history.rs:387, messages/history.rs:528, messages/history.rs:637, messages/history.rs:779 | есть | – | – | повседневное |
| Прокрутка ленты клавишами: PageUp, PageDown, стрелки | history/history_widget.cpp:9930 | app/keys.rs:1249 | есть | – | – | вид |
| «Потянуть» к следующему непрочитанному каналу, автопрокрутка средней кнопкой | history/history_view_pull_to_next_channel.cpp:238, history/history_inner_widget.cpp:160 | — | нет | – | M | редкое |

## Жалобы

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Жалоба на сообщение: вопросы сервера по шагам, комментарий | boxes/report_messages_box.cpp:215 | messages/about.rs:503, messages/about.rs:552 | есть | – | – | редкое |
| Выбор нескольких сообщений для жалобы | history/history_widget.cpp:343, history/history_inner_widget.cpp:6428 | messages/about.rs:568 | частично | на ответ сервера «нужны сообщения» показывается только подсказка, режима выбора для жалобы нет; из панели выбора пожаловаться нельзя | S | редкое |

## Сомнения

- **«Не применимо» из-за TDLib 1.8.61** (новые сущности текста, HTML-виджеты, эфемерные сообщения, новые опции опросов, редактор статей, ИИ-редактор): проверено по `tdlib-rs-1.4.0/tl/api.tl`, там нет ни сущностей, ни методов. Если мерило — «всё, что видит пользователь Telegram Desktop», эти шесть строк надо читать как «нет, L, после обновления TDLib».
- **Аватар «едет» за прокруткой**: в эталоне аватары рисуются отдельным проходом (`history/history_inner_widget.cpp:1077`, enumerateUserpics) и прилипают к видимой части группы; само прилипание записано по памяти, расчёт позиции не разбирал.
- **Клавиши правки поля и отмена ввода, меню оформления, автозамены, частицы спойлера, подсветка кода**: реализация в эталоне лежит в подмодулях `lib_ui` и `lib_spellcheck`, которые не скачаны. Наличие функций подтверждено косвенно (вызовы `setInstantReplaces`, `setMarkdownReplacesEnabled`, `InitSpellchecker` в `chat_helpers/message_field.cpp:600–619`, строки lang.strings), детали поведения — по памяти.
- **Видео в ленте**: что эталон играет видео без звука прямо в ленте и до полной загрузки, записано по `data/data_auto_download.h:29` (тип AutoPlayVideo) и по памяти; сам потоковый плеер в `media/streaming` не читал.
- **Команды ботов в группах**: `chat.commands` заполняется в `telegram/requests.rs:495–520` по боту-собеседнику; не проверял до конца, попадают ли туда команды ботов группы. Статус «частично» может оказаться «есть».
- **Подсказки хештегов и поиск по хештегу**: в эталоне клик по хештегу открывает поиск с вкладками; поведение записано по памяти, код `HashtagClickHandler::onClick` (core/click_handler_types.cpp:818) подробно не разбирал.
- **Текст с картинок** (`history_view_copy_selection.cpp:95`, класс ImageTextCopy): понял как распознавание текста на фото при копировании выбранных сообщений; сама система распознавания в `media/view` не изучена.
- **Быстрая пересылка частым получателям**: вызывается из `history_inner_widget.cpp:2902` при правом клике по боковой кнопке «поделиться»; вид окна не изучал.
- **Трансляция геопозиции**: поставил «есть» за показ и остановку; начать трансляцию нельзя ни в Rustgram, ни (насколько помню) в эталоне на Windows — не проверено.
- **Анимация реакции и появления сообщений**: «есть» поставлено по наличию кода (`messages/interact.rs:402`, `kit/anim.rs:289`); совпадение с эталоном по виду не проверялось, программа не запускалась.
- **Цвет имени отправителя**: `kit/theme.rs:125` берёт индекс из цвета профиля; фоновый узор и эмодзи в блоке ответа (цвет профиля с эмодзи) не рисуются — это не вынесено в отдельную строку, учтено в строке про блок ответа лишь частично.
- **Раздел отложенных и раздел закреплённых**: в Rustgram это окна-списки, а не ленты; оценка «частично» и «нет» соответственно — граница условная.
