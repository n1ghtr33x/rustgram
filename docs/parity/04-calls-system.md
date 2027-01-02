# Звонки, уведомления, трей, окна, системная интеграция Windows

Покрыто: личные звонки (панель, видео, показ экрана, устройства, оценка), видеочаты групп и трансляции, звонки по ссылке, уведомления и их настройки, трей и панель задач, окна и раскладка колонок, запуск и связь с Windows, прокси, код-пароль. Эталон пройден по `calls/*`, `calls/group/*`, `window/notifications_*`, `platform/win/*`, `tray*.cpp`, `window/main_window*`, `window/window_controller*`, `core/application*`, `core/launcher*`, `core/sandbox*`, `core/update_checker*`, `core/local_url_handlers*`, `mainwindow.cpp`, `window/window_lock_widgets*`, разделам настроек (`settings/sections/settings_notifications*`, `settings_advanced`, `settings_calls`, `settings_local_passcode`), `boxes/connection_box.cpp` и ключам `lang.strings` (`lng_call_*`, `lng_group_call_*`, `lng_confcall_*`, `lng_notification_*`, `lng_settings_*`, `lng_passcode_*`, `lng_proxy_*`). В Rustgram прочитаны целиком `calls/*` (кроме внутренностей `call_helper.rs`, `call_sound.rs`, `call_video.rs`, `call_clean.rs`: только поиском), `app/*`, `main.rs`, `ui/frame.rs`, `settings/window/{mod,notifications,main_page}.rs`, `settings/proxies.rs`, `settings/tunes.rs`, `telegram/deep.rs`.

Не проверено: ничего не запускалось, поэтому «есть» значит «код есть и выглядит законченным». Не разбирались `platform/win/widget_*_win.cpp` (служебные процессы), `wallet_protection_win.cpp`, `webauthn_win.cpp`, отрисовщики видео (`calls_group_viewport_{opengl,raster,rhi}.cpp`), содержимое подмодулей `lib_ui`, `lib_base`, `lib_webrtc` (не скачаны). Окно медиа и «картинка в картинке» отмечены одной строкой каждое, подробности у агента 3.

Пути эталона даны от `Telegram/SourceFiles`, пути Rustgram от `src`.

## Личные звонки

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Кнопка звонка в шапке личного чата | history/view/history_view_top_bar_widget.cpp:312 | ui/conversation.rs:272; calls/call.rs:607 | есть | – (в Rustgram сначала открывается панель с выбором «Позвонить/Видео», в эталоне вызов идёт сразу) | – | повседневное |
| Исходящий вызов и его состояния (запрос, ожидание, гудки, обмен ключами, соединение) | calls/calls_panel.cpp:1883 | calls/call.rs:625; calls/call.rs:1047 | есть | – | – | повседневное |
| Исходящий видеозвонок | calls/calls_call.cpp:454; calls/calls_panel.cpp:1916 | calls/call.rs:625; calls/call_view.rs:301 | есть | – | – | повседневное |
| Входящий звонок: принять или отклонить | calls/calls_panel.cpp:1867 | calls/call_view.rs:308; calls/call.rs:782 | есть | – | – | повседневное |
| Входящий звонок выводит окно на передний план | calls/calls_panel.cpp:213 | calls/call.rs:908 | есть | – | – | повседневное |
| Второй входящий получает «занято» | calls/calls_instance.cpp:930 | calls/call.rs:856 | есть | – | – | повседневное |
| Звуки звонка: гудки, входящий, соединение, занято, конец | calls/calls_instance.cpp:184; calls/calls_call.cpp:806 | calls/call.rs:717 | есть | – | – | повседневное |
| Эмодзи-ключ шифрования с пояснением | calls/calls_emoji_fingerprint.cpp:148; calls/calls_emoji_fingerprint.cpp:201 | calls/call_view.rs:417 | есть | – | – | повседневное |
| Таймер длительности разговора | calls/calls_panel.cpp:1883 | calls/call.rs:1056 | есть | – | – | вид |
| Выключить и включить микрофон | calls/calls_call.cpp:563 | calls/call.rs:832 | есть | – | – | повседневное |
| Включить и выключить камеру в разговоре | calls/calls_call.cpp:1529 | calls/call_view.rs:135 | есть | – | – | повседневное |
| Показ экрана или окна собеседнику | calls/calls_call.cpp:1559 | calls/call_view.rs:141; calls/call_video.rs:535 | есть | – | – | повседневное |
| Выбор источника показа с живыми превью экранов и окон | calls/group/ui/desktop_capture_choose_source.cpp:134 | calls/call_view.rs:165 | частично | Список только из названий, без миниатюр | M | вид |
| Звук компьютера при показе экрана | calls/calls_call.cpp:1607 | calls/call_view.rs:215; calls/computer_sound.rs:1 | есть | – | – | повседневное |
| Видео собеседника на всю панель, своё в углу | calls/calls_video_incoming.cpp:1164; calls/calls_video_bubble.cpp:18 | calls/call_view.rs:475; calls/call_view.rs:494 | есть | – | – | вид |
| Перетаскивание окошка своего видео по углам | calls/calls_video_bubble.cpp:95 | – | нет | Окошко стоит на месте | S | вид |
| Пометка «у собеседника выключен микрофон» | calls/calls_panel.cpp:898 | calls/call_helper.rs:313; calls/call.rs:1162; calls/call_view.rs:389 | есть | – | – | повседневное |
| Пометка «у собеседника садится батарея» | calls/calls_panel.cpp:935 | – | нет | Невозможно с ntgcalls 4.0.0-rc02: библиотека сообщает состояние только микрофона, динамика, камеры и экрана (src/enums.rs:251), батареи в ней нет | S | редкое |
| Полоски качества связи | calls/calls_signal_bars.cpp:17; calls/calls_call.cpp:1387 | – | нет | Нет индикатора | S | вид |
| Отдельное окно звонка (720×540, двигается и меняет размер само по себе) | calls/calls_window.cpp:88; calls/calls_panel.cpp:275; calls/calls.style:42 | calls/window.rs:135 | есть | – | – | вид |
| Запоминание места и размера окна звонка | calls/calls_panel.cpp:239 | calls/window.rs:229; app/layout.rs:404 | есть | – | – | вид |
| Звонок на весь экран | calls/calls_panel.cpp:230; calls/calls_panel.cpp:1310 | – | нет | Полноэкранного режима нет: окно звонка только разворачивается кнопкой заголовка (calls/window.rs:58) | M | вид |
| Закрепить окно звонка поверх всех окон | calls/calls_panel.cpp:1249 | calls/window.rs:220 | есть | – | – | вид |
| Автоскрытие кнопок поверх видео | calls/calls_panel.cpp:1328 | – | нет | Кнопки видны всегда | S | вид |
| Выбор устройств прямо из звонка | calls/calls_panel.cpp:1099; calls/ui/calls_device_menu.cpp:218 | calls/call_view.rs:366; calls/call.rs:460 | есть | – (окошко вместо выпадающего меню) | – | повседневное |
| Свернуть звонок в полоску над чатами (микрофон, имя, время, завершить) | calls/calls_top_bar.cpp:228 | calls/call.rs:1065; calls/call_view.rs:371 | есть | – | – | повседневное |
| Живой фон полоски звонка (волны, градиент по состоянию) | calls/calls_top_bar.cpp:443; calls/calls_top_bar_waves.cpp:1 | calls/call.rs:1090; у группового звонка градиент по состоянию и волны: calls/loudness.rs:438, 463, calls/group_view.rs:148, 207 | частично | Полоска личного звонка залита одним цветом | S | вид |
| Повторный вызов после «занято» или сбоя | calls/calls_call.cpp:786; calls/calls_panel.cpp:1874 | calls/call.rs:300; calls/call.rs:892; calls/call_view.rs:329 | есть | – | – | повседневное |
| Оценка звонка звёздами | calls/calls_panel.cpp:1158; calls/calls_rate_call.cpp:124 | messages/taps.rs:91; messages/taps.rs:83 | есть | – | – | редкое |
| Текстовый комментарий к низкой оценке | ui/boxes/rate_call_box.cpp:85 | messages/taps.rs:86 | частично | Вместо комментария список проблем; текст не отправляется | S | редкое |
| «Добавить людей»: перевести личный звонок в групповой | calls/calls_panel.cpp:486; calls/calls_call.cpp:469 | – | нет | Нет перехода из личного звонка в звонок по ссылке | L | редкое |
| Сообщения об ошибках: запрет в приватности, старая программа, камера, звук | calls/calls_call.cpp:1755; calls/calls_call.cpp:1780; calls/calls_panel.cpp:863 | calls/call.rs:654; calls/call.rs:937; calls/call_view.rs:60 | есть | – | – | повседневное |
| Проверка разрешения Windows на микрофон с переходом в параметры | calls/calls_instance.cpp:1205; platform/win/specific_win.cpp:625; settings/sections/settings_calls.cpp:755 | – | нет | Нет проверки и ссылки в параметры | S | редкое |
| Не давать компьютеру засыпать во время звонка | calls/calls_window.cpp:277 | calls/call.rs:159-176 | есть | – | – | повседневное |
| Музыка и голосовые ставятся на паузу на время звонка и продолжаются после | media/player/media_player_instance.cpp:223 | calls/call.rs:902; calls/call.rs:918 | есть | – | – | повседневное |
| Вопрос «завершить текущий звонок и начать другой?» | calls/calls_instance.cpp:404 | calls/call.rs:608; calls/group_call.rs:461 | частично | Только отказ с подсказкой, без предложения завершить текущий | S | редкое |
| Завершение звонка при выходе из программы | calls/calls_instance.cpp:894 | calls/call.rs:822; ui/mod.rs:519 | есть | – | – | редкое |
| Карточка звонка в чате, клик перезванивает | history/view/media/history_view_call.cpp:41 | calls/call.rs:262; calls/call.rs:306 | есть | – | – | повседневное |
| Журнал звонков | calls/calls_box_controller.cpp:556 | calls/call_log.rs:61; calls/call_log.rs:118 | есть | – | – | повседневное |
| Очистить журнал звонков | calls/calls_box_controller.cpp:975 | calls/call_log.rs:203 | есть | – | – | редкое |
| Меню записи журнала: удалить запись, перейти к сообщению | calls/calls_box_controller.cpp:644 | calls/call_log.rs:190 | частично | Клик открывает чат; удалить одну запись нельзя | S | редкое |
| Раздел «Активные видеочаты» в окне звонков | calls/calls_box_controller.cpp:199; calls/calls_box_controller.cpp:921 | – | нет | Нет списка идущих видеочатов | M | редкое |
| «Новый звонок» из окна звонков | calls/calls_box_controller.cpp:848 | people/profile.rs:1213 | есть | – (пункт главного меню) | – | повседневное |
| «Принимать звонки на этом устройстве» | settings/sections/settings_calls.cpp:418 | settings/window/privacy.rs:646; people/looks.rs:152 | есть | – | – | редкое |
| Кто может мне звонить | settings/sections/settings_privacy_security.cpp:856 | settings/window/mod.rs:117; settings/window/privacy.rs:347 | есть | – | – | редкое |
| Кому показывать мой IP в звонках (peer-to-peer) | settings/settings_privacy_controllers.cpp:892 | settings/window/privacy.rs:638; settings/window/rules.rs:105 | есть | – | – | редкое |

## Видеочаты групп и трансляции каналов

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Полоска видеочата под шапкой чата с кнопкой «Присоединиться» | history/view/history_view_group_call_bar.cpp:104; ui/chat/group_call_bar.cpp:193 | calls/group_view.rs:62; ui/conversation.rs:322 | частично | Нет аватаров участников в полоске | S | вид |
| Начать видеочат или трансляцию из меню чата | window/window_peer_menu.cpp:4416 | chats/chat_menu.rs:156; calls/group_call.rs:813 | есть | – | – | повседневное |
| Кнопка видеочата в шапке группы | history/view/history_view_top_bar_widget.cpp:322 | calls/group_call.rs:566; ui/conversation.rs:402 | есть | – | – | повседневное |
| Войти от имени канала или от себя | calls/group/calls_choose_join_as.cpp:185; calls/group/calls_group_menu.cpp:109 | calls/group_call.rs:608 | нет | Всегда входит от себя (participant_id не задаётся) | M | редкое |
| Запланировать видеочат на время | calls/group/calls_choose_join_as.cpp:118; window/window_peer_menu.cpp:4424 | calls/group_call.rs:823 | нет | Дата начала всегда 0 | M | редкое |
| Запланированный видеочат: «Начать сейчас» и напоминание | calls/group/calls_group_panel.cpp:541; calls/group/calls_group_panel.cpp:911 | calls/group_call.rs:862; calls/group_view.rs:68 | есть | – | – | редкое |
| Панель запланированного видеочата с обратным отсчётом | calls/group/calls_group_panel.cpp:956; calls/group/ui/calls_group_scheduled_labels.cpp:1 | calls/group_view.rs:68 | частично | Только дата в полоске; панели и отсчёта нет | S | вид |
| Отменить запланированный видеочат | calls/group/calls_group_menu.cpp:574 | – | нет | В запланированный нельзя войти, значит и отменить | S | редкое |
| Трансляция из другого приложения: адрес сервера и ключ, отзыв ключа | calls/group/calls_group_rtmp.cpp:41; calls/group/calls_group_rtmp.cpp:227; window/window_peer_menu.cpp:4430 | – | нет | Нет окна «Трансляция через…» | M | редкое |
| Просмотр трансляции (RTMP) | calls/group/calls_group_stream_join.cpp:92; calls/group/calls_group_panel.cpp:2086; calls/group/calls_group_panel.cpp:2943 | calls/group_call.rs:630; calls/group_view.rs:334 | частично | Нет заглушки «трансляция не идёт», пишет «участников» вместо «зрителей» | S | повседневное |
| Отдельное окно видеочата | calls/group/calls_group_panel.cpp:365; calls/calls_window.cpp:88 | calls/window.rs:136 | есть | – | – | вид |
| Список участников со статусами (говорит, слушает, хочет говорить, «о себе») | calls/group/calls_group_members.cpp:986; calls/group/calls_group_members_row.cpp:26 | calls/group_view.rs:192; calls/group_view.rs:31 | есть | – | – | повседневное |
| Анимация громкости голоса вокруг аватара | calls/group/calls_group_members_row.cpp:26 | calls/loudness.rs:120; calls/call_helper.rs:247; calls/group_view.rs:250 | есть | – | – | вид |
| Большая кнопка микрофона: включить, «вы в эфире», «выключен админом» | calls/group/calls_group_panel.cpp:883 | calls/group_view.rs:308; calls/group_call.rs:883 | есть | – | – | повседневное |
| Поднять и опустить руку | calls/group/calls_group_panel.cpp:920; calls/group/calls_group_call.cpp:2222 | calls/group_call.rs:889 | есть | – | – | повседневное |
| Пробел: говорить, пока нажат | calls/group/calls_group_panel.cpp:393, 927 | calls/group_call.rs:1105; app/keys.rs:1222; calls/group_view.rs:394 | есть | В эталоне подсказка о пробеле есть в каждом видеочате, а клавишу панель слушает только в трансляции; у нас работает в каждом | – | повседневное |
| Общесистемная клавиша «говорить» с задержкой отпускания | calls/group/calls_group_settings.cpp:386; calls/group/calls_group_call.cpp:3919 | – | нет | Нет глобальных клавиш (в эталоне они в подмодуле lib_base, не скачан) | M | редкое |
| Админ: выключить микрофон участнику, разрешить говорить | calls/group/calls_group_members.cpp:1557 | calls/group_view.rs:609; calls/group_call.rs:945 | есть | – | – | повседневное |
| Админ: отклонить чужую поднятую руку | calls/group/calls_group_members.cpp:1485 | calls/group_view.rs:608 | нет | Есть только «Разрешить говорить» | S | редкое |
| Не слышать участника (только для себя) | calls/group/calls_group_members.cpp:1566 | calls/group_view.rs:616 | есть | – | – | повседневное |
| Громкость участника ползунком 0–200% | calls/group/calls_volume_item.cpp:43 | calls/group_view.rs:915; calls/group_call.rs:1148 | есть | – | – | повседневное |
| Удалить участника из видеочата группы | calls/group/calls_group_panel.cpp:1851 | calls/group_view.rs:645 | частично | Работает только в звонке по ссылке | S | редкое |
| Меню участника: профиль, написать сообщение | calls/group/calls_group_members.cpp:1515; calls/group/calls_group_members.cpp:1522 | calls/group_view.rs:639 | частично | Нет «Написать сообщение» | S | редкое |
| Включить камеру в видеочате | calls/group/calls_group_call.cpp:785 | calls/group_call.rs:1042 | есть | – | – | повседневное |
| Показ экрана в видеочате отдельным потоком со звуком | calls/group/calls_group_call.cpp:794; calls/group/calls_group_panel.cpp:1667 | calls/group_call.rs:1064 | есть | – | – | повседневное |
| Сетка из нескольких видео сразу | calls/group/calls_group_viewport.cpp:525; calls/group/calls_group_viewport.cpp:737 | calls/group_view.rs:50; calls/group_view.rs:408; calls/group_call.rs:184; calls/group_call.rs:529 | частично | Не больше четырёх видео сразу; чья картинка чья, проверено только на примере без сети | S | повседневное |
| Закрепить видео или экран участника | calls/group/calls_group_members.cpp:1438; calls/group/calls_group_call.cpp:3705 | calls/group_call.rs:547; calls/group_view.rs:408 | есть | – | – | повседневное |
| Надпись «видео на паузе» | calls/group/calls_group_viewport_raster.cpp:278 | calls/group_call.rs:94 | частично | Приостановленное видео просто пропадает | S | вид |
| Широкий и узкий вид панели | calls/group/calls_group_panel.cpp:1995 | calls/group_view.rs:355 | есть | – | – | вид |
| Скрыть и показать колонку участников в широком виде | calls/group/calls_group_panel.cpp:1577 | calls/group_view.rs:674 | есть | – | – | вид |
| Видеочат на весь экран | calls/group/calls_group_panel.cpp:680 | – | нет | Полноэкранного режима нет: окно только разворачивается кнопкой заголовка | M | вид |
| Закрепить окно видеочата поверх всех окон | calls/group/calls_group_panel.cpp:1471 | calls/window.rs:220 | есть | – | – | вид |
| Подсказки у кнопок (камера выключена, вы без звука) | calls/group/calls_group_panel.cpp:2349 | – | нет | Нет подсказок | S | вид |
| Название видеочата | calls/group/calls_group_menu.cpp:494; calls/group/ui/calls_group_recording_box.cpp:262 | calls/group_view.rs:667; settings/account.rs:510 | есть | – | – | редкое |
| Запись видеочата (звук или видео, ориентация, название записи) | calls/group/calls_group_menu.cpp:515; calls/group/calls_group_call.cpp:2911; calls/group/ui/calls_group_recording_box.cpp:290 | – | нет | Нет начала и остановки записи | M | редкое |
| Пометка «идёт запись» и сообщения о начале и конце записи | calls/group/calls_group_panel.cpp:1359; calls/group/calls_group_panel.cpp:1407 | calls/group_view.rs:474; calls/group_call.rs:198; calls/group_call.rs:418-425 | есть | – | – | повседневное |
| «Новые участники без звука» | calls/group/calls_group_settings.cpp:303 | calls/group_view.rs:697; calls/group_call.rs:977 | есть | – | – | редкое |
| Разрешить или запретить сообщения в звонке | calls/group/calls_group_settings.cpp:309 | calls/group_view.rs:708; calls/room_chat.rs:104 | есть | – | – | редкое |
| Сообщения в звонке | calls/group/calls_group_messages_ui.cpp:376; calls/group/calls_group_message_field.cpp:325 | calls/room_chat.rs:44; calls/room_chat.rs:122 | частично | Только текст: нет эмодзи-панели, реакций, удаления сообщений | M | повседневное |
| Платные сообщения и реакции звёздами в трансляции | calls/group/calls_group_stars_box.cpp:40 | calls/room_chat.rs:60 | нет | Число звёзд всегда 0 | M | платное |
| Шумоподавление | calls/group/calls_group_settings.cpp:375; calls/group/calls_group_call.cpp:2210 | calls/call.rs:543; calls/call_clean.rs:35 | есть | – | – | повседневное |
| Динамик и микрофон из настроек видеочата | calls/group/calls_group_settings.cpp:322; calls/group/calls_group_settings.cpp:342 | calls/group_view.rs:689; calls/call.rs:460 | есть | – | – | повседневное |
| Проверка уровня микрофона | calls/group/calls_group_settings.cpp:1000; settings/sections/settings_calls.cpp:122 | calls/call.rs:485-491; calls/call.rs:615 | есть | – | – | повседневное |
| Ссылка-приглашение: скопировать, поделиться | calls/group/calls_group_settings.cpp:691; calls/group/calls_group_settings.cpp:149 | calls/group_call.rs:1200; calls/group_view.rs:832; calls/group_view.rs:837 | есть | – | – | повседневное |
| Отдельные ссылки «для говорящих» и «для слушателей» | calls/group/calls_group_settings.cpp:238 | calls/group_call.rs:1013 | нет | Всегда ссылка слушателя | S | редкое |
| Пригласить участников | calls/group/calls_group_invite_controller.cpp:716; calls/group/calls_group_call.cpp:3840 | calls/link_call.rs:184; calls/link_call.rs:324; calls/link_call.rs:222 | частично | Предлагаются первые 200 участников группы; нет предложения добавить в группу того, кого в ней нет | S | повседневное |
| Выйти или завершить для всех | calls/group/calls_group_menu.cpp:388 | calls/group_view.rs:341; calls/group_view.rs:715; calls/group_call.rs:850 | есть | – | – | повседневное |
| Всплывающие сообщения: «можете говорить», название изменено, видео закреплено | calls/group/calls_group_toasts.cpp:34 | calls/group_call.rs:477-481; calls/group_call.rs:425 | частично | Есть «можете говорить», «админ выключил микрофон», начало и конец записи, «завершено»; нет «название изменено» и «видео закреплено» | S | вид |
| Звуки видеочата: вход, выход, разрешили говорить, запись | calls/calls_instance.cpp:219 | calls/group_call.rs:652; calls/group_call.rs:898; calls/group_call.rs:941; calls/group_call.rs:480; calls/group_call.rs:421 | есть | – | – | повседневное |
| Полоска активного видеочата над чатами | calls/calls_top_bar.cpp:242; calls/calls_top_bar.cpp:587 | calls/group_view.rs:127 | частично | Нет аватаров участников и живого фона | S | вид |
| Переподключение при обрыве | calls/group/calls_group_call.cpp:1455 | calls/group_call.rs:679 | есть | – | – | повседневное |
| Ссылка t.me/…?videochat открывает чат со звонком | core/local_url_handlers.cpp:823 | telegram/requests.rs:649 | частично | Открывает чат, но код приглашения «для говорящих» не используется | S | редкое |

## Звонки по ссылке

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Создать звонок по ссылке | calls/group/calls_group_common.cpp:487; calls/group/calls_group_common.cpp:282 | calls/link_call.rs:117 | есть | – | – | повседневное |
| Окно ссылки: скопировать, поделиться, войти | calls/group/calls_group_common.cpp:403; calls/group/calls_group_common.cpp:407 | calls/link_call.rs:347; calls/link_call.rs:222 | есть | – | – | повседневное |
| Отозвать ссылку | calls/group/calls_group_common.cpp:345 | calls/link_call.rs:251; calls/group_view.rs:681 | есть | – | – | редкое |
| Вход по ссылке t.me/call/… с показом, кто уже в звонке | core/local_url_handlers.cpp:1774; calls/group/calls_group_common.cpp:135 | telegram/requests.rs:654; calls/link_call.rs:148 | есть | – | – | повседневное |
| Позвать людей (у них звонит) | calls/group/calls_group_invite_controller.cpp:494 | calls/link_call.rs:232 | частично | Нет выбора «звонок или видео», статусов «приглашён/вызывается» и отмены вызова | M | повседневное |
| Входящее приглашение: звонит, принять или отклонить | calls/calls_instance.cpp:1389; calls/calls_panel.cpp:1912 | calls/link_call.rs:399; calls/link_call.rs:458 | есть | – | – | повседневное |
| Эмодзи-ключ сквозного шифрования | calls/group/calls_group_members.cpp:2032; calls/calls_emoji_fingerprint.cpp:665 | calls/group_view.rs:436; calls/call_seal.rs:1 | есть | – | – | повседневное |
| Список «имеют доступ, но не в звонке» | calls/group/calls_group_members.cpp:539 | calls/group_view.rs:421 | есть | – | – | редкое |
| Удалить участника из звонка | calls/group/calls_group_call.cpp:690 | calls/group_view.rs:645; calls/link_call.rs:216 | есть | – | – | редкое |
| Карточка группового звонка в чате, клик входит | history/view/media/history_view_call.cpp:41 | calls/call.rs:284; calls/link_call.rs:174 | есть | – | – | повседневное |

## Устройства звука и камера

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Выбор динамика, микрофона и камеры в настройках | settings/sections/settings_calls.cpp:162; settings/sections/settings_calls.cpp:199; settings/sections/settings_calls.cpp:357 | calls/call.rs:460; settings/window/main_page.rs:202 | есть | – | – | повседневное |
| Смена устройства во время звонка без разрыва | calls/calls_call.cpp:597 | calls/call.rs:414 | есть | – | – | повседневное |
| Свои устройства для звонков, отдельные от воспроизведения | settings/sections/settings_calls.cpp:245 | calls/call.rs:551 | нет | Один набор устройств на всё | S | редкое |
| Превью камеры в настройках | settings/sections/settings_calls.cpp:777 | – | нет | Нет картинки с выбранной камеры | S | вид |
| Открыть системные параметры звука | settings/sections/settings_calls.cpp:437 | – | нет | Нет ссылки | S | редкое |

## Уведомления

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Свои окна-уведомления в углу экрана | window/notifications_manager_default.cpp:74; window/notifications_manager_default.cpp:666 | app/notify.rs:282 | есть | – | – | повседневное |
| Системные уведомления Windows (тосты и центр уведомлений) | platform/win/notifications_manager_win.cpp:484; platform/win/notifications_manager_win.cpp:768; settings/sections/settings_notifications.cpp:1398 | app/system_notes.rs:52; app/system_notes.rs:138; app/system_notes.rs:230; app/notify.rs:581 | частично | Включаются переключателем, по умолчанию свои окна. Нет активатора: нажатие на уведомление слышно, только пока программа запущена | M | повседневное |
| Выбор угла экрана | settings/sections/settings_notifications.cpp:1548; window/notifications_manager_default.cpp:61 | app/notify.rs:80; settings/window/notifications.rs:313 | есть | – | – | вид |
| Сколько уведомлений показывать сразу (1–5) | settings/sections/settings_notifications.cpp:1555; settings/settings_notifications_common.h:37 | app/notify.rs:107; settings/window/notifications.rs:300 | есть | – | – | вид |
| Выбор монитора для уведомлений | settings/sections/settings_notifications.cpp:1477 | app/notify.rs:173; app/notify.rs:186; settings/window/notifications.rs:260 | есть | – | – | редкое |
| Очередь и кнопка «Скрыть все» | window/notifications_manager_default.cpp:221; window/notifications_manager_default.cpp:1325 | app/notify.rs:305-329 | есть | – | – | повседневное |
| Ждёт, пока пользователь тронет компьютер, потом медленно гаснет; под курсором не гаснет | window/notifications_manager_default.cpp:785; window/notifications_manager_default.cpp:571; window/notifications_manager_default.cpp:1271 | app/notify.rs:250, 483-522 | есть | – | – | вид |
| Плавное появление и сдвиг окошек | window/notifications_manager_default.cpp:539; window/notifications_manager_default.cpp:556 | app/notify.rs:175, 419, 483 | есть | – | – | вид |
| Клик открывает чат на сообщении | window/notifications_manager.cpp:1496; window/notifications_manager.cpp:1561 | app/notify.rs:727; app/accounts.rs:241 | есть | – | – | повседневное |
| Ответ прямо из уведомления | window/notifications_manager_default.cpp:1139; window/notifications_manager_default.cpp:1210 | app/notify.rs:684; app/notify.rs:615 | есть | – | – | повседневное |
| «Отметить прочитанным» из уведомления | platform/win/notifications_manager_win.cpp:81; platform/win/notifications_manager_win.cpp:738 | app/notify.rs:1291; app/system_notes.rs:138 | есть | – | – | повседневное |
| Закрыть крестиком | window/notifications_manager_default.cpp:694 | app/notify.rs:806 | есть | – | – | вид |
| В окошке: аватар, чат, автор в группе, текст, эмодзи | window/notifications_manager_default.cpp:913 | app/notify.rs:719 | есть | – | – | вид |
| Какому аккаунту пришло, если аккаунтов несколько | window/notifications_manager.cpp:1464 | app/notify.rs:578; app/notify.rs:774 | есть | – | – | повседневное |
| Альбом и пачка пересланных одним уведомлением | window/notifications_manager.cpp:860; window/notifications_manager_default.cpp:1008 | app/notify.rs:241; app/notify.rs:627 | есть | – | – | повседневное |
| Уведомления о реакциях на мои сообщения и голосах в опросах | window/notifications_manager.cpp:1334; window/notifications_manager.cpp:1416 | app/notify.rs:1129; app/notify.rs:1172 | частично | Осталась только невозможная часть (нет в TDLib 1.8.61): голоса в опросах: updatePollAnswer только для ботов (api.tl:10210), в NotificationType голосов нет (api.tl:7979-7993); эталон: window/notifications_manager.cpp:1416 | S | повседневное |
| Под код-паролем не видно ни чата, ни текста | window/notifications_manager.cpp:1289 | app/notify.rs:226; app/notify.rs:1267 | есть | – | – | повседневное |
| Код входа в уведомлении скрыт | window/notifications_manager.cpp:1305 | app/notify.rs:268; app/notify.rs:1085 | есть | – | – | редкое |
| Звук уведомления | window/notifications_manager.cpp:1273; window/notifications_manager.cpp:945 | app/notify.rs:572; app/notify.rs:215 | есть | – | – | повседневное |
| Молчит при полноэкранной игре и презентации | platform/win/notifications_manager_win.cpp:444 | app/notify.rs:193 | есть | – | – | повседневное |
| Учитывает «Фокусировку внимания» Windows | platform/win/notifications_manager_win.cpp:278; settings/sections/settings_notifications.cpp:1453 | app/notify.rs:479; settings/window/notifications.rs:246 | есть | – | – | редкое |
| Без звука, пока экран Windows заблокирован | platform/win/notifications_manager_win.cpp:429; platform/win/integration_win.cpp:228 | – | нет | Блокировка сеанса не отслеживается | S | редкое |
| Мигание кнопки на панели задач | window/notifications_manager.cpp:938; settings/sections/settings_notifications.cpp:964 | app/notify.rs:1004; settings/window/notifications.rs:135 | есть | – | – | повседневное |
| Нет уведомления о чате, который открыт и на виду | window/notifications_manager.cpp:364 | app/notify.rs:526 | есть | – | – | повседневное |
| Уведомление пропадает, когда сообщение прочитано или удалено, в том числе на другом устройстве | window/notifications_manager.cpp:745 | app/notify.rs:511; app/notify.rs:468 | есть | – | – | повседневное |
| Уведомлять от всех аккаунтов или только от открытого | settings/sections/settings_notification_accounts.cpp:44; window/notifications_manager.cpp:648 | app/notify.rs:1076; settings/window/notifications.rs:122 | есть | – | – | редкое |

## Настройки уведомлений

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Общий выключатель уведомлений («не беспокоить») | settings/sections/settings_notifications.cpp:950 | settings/window/notifications.rs:107; app/notify.rs:649 | есть | – | – | повседневное |
| Показывать имя отправителя, показывать текст | settings/sections/settings_notifications.cpp:860; settings/sections/settings_notifications.cpp:863 | settings/window/notifications.rs:436-448; app/notify.rs:1267 | есть | – | – | повседневное |
| Живой пример уведомления в настройках | settings/sections/settings_notifications.cpp:519; settings/sections/settings_notifications.cpp:764 | settings/window/notifications.rs:410; app/notify.rs:1208 | есть | – | – | вид |
| Звук включён или выключен | settings/sections/settings_notifications.cpp:983 | settings/window/notifications.rs:110 | есть | – | – | повседневное |
| Громкость звука уведомлений | settings/sections/settings_notifications.cpp:995; settings/sections/settings_notifications_type.cpp:404 | settings/window/notifications.rs:382; app/layout.rs:200 | есть | – | – | редкое |
| Личные чаты, группы, каналы: включить или выключить | settings/sections/settings_notifications_type.cpp:433 | settings/window/notifications.rs:123; settings/window/notifications.rs:67 | есть | – | – | повседневное |
| Звук для каждого вида чатов, свой загруженный звук | settings/sections/settings_notifications_type.cpp:521; boxes/ringtones_box.cpp:117; boxes/ringtones_box.cpp:286 | settings/window/notifications.rs:141; settings/tunes.rs:92; settings/tunes.rs:175 | есть | – | – | повседневное |
| Удалить загруженный звук | boxes/ringtones_box.cpp:199 | – | нет | Нельзя убрать звук из сохранённых | S | редкое |
| Исключения: список, убрать одно, сбросить все | settings/sections/settings_notifications_type.cpp:351; settings/sections/settings_notifications_type.cpp:631 | settings/window/notifications.rs:497; settings/window/notifications.rs:553-585 | есть | – | – | повседневное |
| Реакции: от кого уведомлять | settings/sections/settings_notifications_reactions.cpp:141 | settings/window/notifications.rs:187-199 | частично | Осталась только невозможная часть (нет в TDLib 1.8.61): пункт «голоса в опросах»: такого поля нет в reactionNotificationSettings (api.tl:3054) | – | редкое |
| События: «контакт появился в Telegram», «закреплённые сообщения» | settings/sections/settings_notifications.cpp:1248; settings/sections/settings_notifications.cpp:1265 | settings/window/notifications.rs:204-214 | есть | – | – | редкое |
| Счётчик: считать и заглушённые чаты; считать сообщения, а не чаты | settings/sections/settings_notifications.cpp:1330; settings/sections/settings_notifications.cpp:1347 | app/tray.rs:632; settings/window/notifications.rs:225-239 | есть | – | – | редкое |
| Заглушить чат на время или навсегда | menu/menu_mute.cpp:355; menu/menu_mute.cpp:102 | messages/later.rs:412; chats/chat_menu.rs:118 | есть | – | – | повседневное |
| Заглушить до произвольного времени | menu/menu_mute.cpp:198 | chats/mute.rs:264, :300, :348 | есть | – | – | редкое |
| Свой звук для одного чата, «без звука» | menu/menu_mute.cpp:324; menu/menu_mute.cpp:339 | messages/later.rs:420; settings/tunes.rs:92 | есть | – | – | редкое |

## Трей и панель задач

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Значок возле часов | platform/win/tray_win.cpp:163 | app/tray.rs:338 | есть | – | – | повседневное |
| Число непрочитанного на значке | platform/win/tray_win.cpp:104 | app/counter.rs:180; app/counter.rs:231; app/tray.rs:309 | есть | – | – | повседневное |
| Серый счётчик, когда непрочитанное только в заглушённых | platform/win/tray_win.cpp:319 | app/tray.rs:597; app/counter.rs:27 | есть | – | – | вид |
| Одноцветный значок | settings/sections/settings_advanced.cpp:541; platform/win/tray_win.cpp:66 | app/tray.rs:878; app/counter.rs:165 | есть | – | – | вид |
| Меню: открыть или свернуть, уведомления, выход | tray.cpp:80 | app/tray.rs:213; app/tray.rs:239 | есть | – | – | повседневное |
| Аккаунты в меню значка | tray_accounts_menu.cpp:43 | app/tray.rs:227-236 | есть | – | – | редкое |
| Клик по значку показывает окно, второй клик прячет | tray.cpp:66 | app/tray.rs:268 | есть | – | – | повседневное |
| Крестик прячет окно в трей | window/main_window.cpp:504; mainwindow.cpp:746 | app/tray.rs:651 | есть | – | – | повседневное |
| Что делает крестик: в трей, на панель задач или выход | settings/sections/settings_advanced.cpp:450 | app/tray.rs:839 | есть | – | – | редкое |
| Только значок в трее без кнопки на панели задач, и наоборот | settings/sections/settings_advanced.cpp:519; settings/sections/settings_advanced.cpp:532; platform/win/main_window_win.cpp:514 | app/tray.rs:860 | есть | – | – | редкое |
| Подсказка «программа ещё работает» при сворачивании | platform/win/tray_win.cpp:271 | – | нет | Нет всплывающей подсказки | S | редкое |
| Пункт «уведомления» пропадает из меню под код-паролем | tray.cpp:98 | app/tray.rs:219 | есть | – | – | редкое |
| Счётчик поверх значка на панели задач | platform/win/main_window_win.cpp:592; platform/win/main_window_win.cpp:652 | app/counter.rs:241; app/tray.rs:327 | есть | – | – | повседневное |
| Jump list с задачей «Выйти» | platform/win/integration_win.cpp:116 | – | нет | Нет списка переходов | S | редкое |
| Кнопки плеера на миниатюре в панели задач | platform/win/windows_taskbar_buttons.cpp:115 | – | нет | Нет кнопок | M | редкое |
| Миниатюра окна скрыта под код-паролем | platform/win/main_window_win.cpp:395; platform/win/main_window_win.cpp:214 | – | нет | Миниатюра не подменяется (под блокировкой видна только страница кода) | S | редкое |

## Окна

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Своя строка заголовка с кнопками «свернуть», «развернуть», «закрыть» | window/main_window.cpp:724 (сами кнопки в подмодуле lib_ui, не скачан) | ui/frame.rs:374 | есть | – | – | вид |
| Системная рамка окна по желанию | settings/sections/settings_advanced.cpp:414 | – | нет | Нет переключателя | S | редкое |
| Заголовок окна: имя чата, аккаунт, число непрочитанного, и настройки этого | window/main_window.cpp:971; settings/sections/settings_advanced.cpp:353 | app/tray.rs:433; app/tray.rs:605; app/tray.rs:685 | есть | – | – | повседневное |
| Наименьший размер окна 380×480 | window/window.style:13; window/main_window.cpp:698 | main.rs:96 | есть | – | – | вид |
| Запоминание места, размера, развёрнутости и монитора | window/main_window.cpp:1031; window/main_window.cpp:1202; window/main_window.cpp:1346 | app/layout.rs:244; app/layout.rs:291; app/layout.rs:333 | есть | – | – | повседневное |
| Одна колонка в узком окне | window/window_adaptive.h:14; window/window_session_controller.cpp:2918 | app/layout.rs:78; ui/frame.rs:100 | есть | – | – | вид |
| Две колонки, ширина списка чатов тянется мышью | mainwidget.cpp:3089 | app/layout.rs:401; app/layout.rs:272 | есть | – | – | вид |
| Узкий список чатов из одних аватаров | window/window_session_controller.cpp:2906 | app/layout.rs:12; app/layout.rs:273 | есть | – | – | вид |
| Третья колонка: профиль рядом с чатом | window/window_session_controller.cpp:3012; window/window_session_controller.cpp:3028; mainwidget.cpp:2665 | ui/frame.rs:42 | частично | Ширина третьей колонки не тянется, окно не расширяется при её открытии | S | вид |
| Чат в отдельном окне | core/application.cpp:1646; dialogs/dialogs_inner_widget.cpp:4475; window/window_separate_id.h:32 | app/rooms.rs:314; ui/chat_list.rs:894 | есть | – | – | повседневное |
| Отдельные окна для архива, форума, «Избранного», общих медиа | window/window_separate_id.h:32 | app/rooms.rs:45 | частично | Нет окна общих медиа (SeparateType::SharedMedia) | S | редкое |
| Восстановление открытых окон при запуске | settings/sections/settings_advanced.cpp:785; window/window_saved_windows.cpp:533 | app/rooms.rs:463, :504, :531; app/tray.rs:828 | есть | – | – | редкое |
| Закрыть другие окна, вернуть закрытое (Ctrl+Shift+W, Ctrl+Shift+T) | core/shortcuts.cpp:567 | app/keys.rs:1051; app/rooms.rs:708; app/rooms.rs:729 | есть | – | – | редкое |
| Клавиши окна: Ctrl+W закрыть, Ctrl+M свернуть, Ctrl+Q выйти | core/shortcuts.cpp:562 | app/keys.rs:302-306, 988-1006 | есть | – | S | вид |
| Просмотр медиа отдельным окном | media/view/media_view_overlay_widget.cpp:662 | media/viewer_window.rs:165 | частично | Окно двигается только за заголовок, а в эталоне за любое место без кнопок; остальное есть: место и размер помнятся, кнопка заголовка переводит на весь экран и обратно | S | вид |
| Видео поверх всех окон (картинка в картинке) | media/view/media_view_pip.cpp:910 | media/pip.rs:267 | есть | – | – | повседневное |
| Индикатор «Соединение…» с отсчётом, «Повторить сейчас» и входом в прокси | window/window_connecting_widget.cpp:462; window/window_connecting_widget.cpp:483 | ui/chat_list.rs:1053 | частично | Кольцо, слова под курсором и щит прокси, который ведёт в настройки прокси, есть; нет отсчёта и «Повторить сейчас» | S | повседневное |
| Вопрос перед выходом, если идёт отправка, загрузка или экспорт | core/application.cpp:1237 | app/tray.rs:640 | нет | Выход сразу | S | редкое |
| Сообщения читаются, только когда окно на виду и активно | mainwindow.cpp:609 | app/notify.rs:633 | есть | – | – | повседневное |
| Защита окна от снимков экрана | platform/win/specific_win.cpp:514; core/core_screenshot_protection.cpp:19 | media/viewer.rs:394, :1457; media/pip.rs:530 | частично | Из записи убраны только окна просмотра и видео поверх окон, когда показано исчезающее или защищённое; главное окно не защищается | S | редкое |

## Системная интеграция Windows

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Запуск вместе с Windows | platform/win/specific_win.cpp:433; settings/sections/settings_advanced.cpp:714 | app/tray.rs:488; app/tray.rs:673 | есть | – | – | повседневное |
| Видит, что автозапуск выключили в Диспетчере задач | platform/win/specific_win.cpp:423; platform/win/windows_autostart_task.cpp:84 | app/tray.rs:474 | есть | – | – | редкое |
| Запуск свёрнутым в трей | settings/sections/settings_advanced.cpp:721; core/launcher.cpp:608 | app/tray.rs:466; main.rs:112 | есть | – | – | повседневное |
| Протокол tg:// зарегистрирован в Windows | core/application.cpp:2266; core/application.cpp:508 | app/protocol.rs:75; app/protocol.rs:105; app/protocol.rs:184 | есть | – | – | повседневное |
| Ссылка в аргументах запуска передаётся работающей копии | core/sandbox.cpp:400; core/application.cpp:1278 | app/outside.rs:37; app/outside.rs:63; app/tray.rs:113; app/tray.rs:167; main.rs:71 | есть | – | – | повседневное |
| Разбор ссылок tg:// и t.me внутри программы | core/local_url_handlers.cpp:1871 | telegram/requests.rs:647; telegram/deep.rs:50; telegram/deep.rs:161 | частично | Нет passport, confirmphone, premium_offer, stars, ton, nft, oauth. Невозможная часть (нет в TDLib 1.8.61): темы addtheme (api.tl:8757 «TDLib has no theme support yet»), о них говорит окошко | S | повседневное |
| Один экземпляр программы | core/sandbox.cpp:127; core/sandbox.cpp:386 | app/tray.rs:104; app/tray.rs:167 | есть | – | – | повседневное |
| Ключ запуска «выйти» для работающей копии | core/launcher.cpp:609; core/sandbox.cpp:223 | main.rs:57; app/tray.rs:172 | есть | – | – | редкое |
| Ключи -workdir (несколько установок) и -scale | core/launcher.cpp:610; core/launcher.cpp:612 | kit/scale.rs:62 | частично | Ключ -scale есть, -workdir нет: папка данных ключом не задаётся | S | редкое |
| Отправка файлов через «Отправить» в Проводнике | platform/win/specific_win.cpp:834; settings/sections/settings_advanced.cpp:808 | app/tray.rs:549, :888; app/outside.rs:59 | есть | – | – | редкое |
| Файлы в аргументах запуска открывают окно отправки | mainwindow.cpp:801; core/application.cpp:1319 | app/outside.rs:59, :107; main.rs:73 | есть | – | – | редкое |
| Перетаскивание файлов из Проводника в окно | history/history_widget.cpp:739 | messages/dropping.rs:47, 72, 90, ui/frame.rs:325 | есть | – | – | вид |
| Перетаскивание фото и файлов из чата в Проводник | window/main_window.cpp:1309; history/history_inner_widget.cpp:2508 | – | нет | GPUI не умеет отдавать файлы наружу, нужен свой источник перетаскивания | M | повседневное |
| Автообновление программы | core/update_checker.cpp:2050; core/update_checker.cpp:2378; settings/sections/settings_advanced.cpp:1178 | settings/window/main_page.rs:213 | нет | Только номер версии; нет проверки, загрузки и установки | L | повседневное |
| «Проверить обновления», бета-версии, кнопка «Обновить» в списке чатов | settings/sections/settings_advanced.cpp:1230; settings/sections/settings_advanced.cpp:1222; dialogs/dialogs_widget.cpp:2677 | – | нет | Зависит от автообновления | S | редкое |
| Тёмный системный заголовок окна | platform/win/main_window_win.cpp:685 | ui/frame.rs:374 | не применимо | Системного заголовка у главного окна нет, он рисуется самой программой; у окна мини-приложений тёмный заголовок есть (bots/webview.rs:181) | – | вид |
| Следовать тёмной теме Windows | platform/win/specific_win.cpp:380; core/application.cpp:588; settings/sections/settings_chat.cpp:779 | main.rs:128-130; settings/window/themes.rs:209, 274-277; kit/theme.rs:228-231 (режим «Авто-ночной») | есть | – | S | вид |
| Высокое DPI и смена масштаба между мониторами | core/launcher.cpp:361; core/sandbox.cpp:319 | kit/icons.rs:1; app/notify.rs:166 (WM_DPICHANGED ведёт GPUI: gpui_platform_windows-0.3.0/src/events.rs:107) | есть | – | – | вид |
| Свой масштаб интерфейса | settings/sections/settings_main.cpp:1068 | settings/window/scale.rs:26 | есть | – | – | вид |
| Ввод через IME | platform/win/main_window_win.cpp:570 | kit/input.rs:533 | есть | – | – | повседневное |
| Сон компьютера и смена времени: переподключение | platform/win/integration_win.cpp:224; platform/win/integration_win.cpp:238 | – | нет | После пробуждения вызвать setNetworkType (tdlib-rs tl/api.tl:14450), он заново открывает соединения, как requestConnectionCheck в эталоне (platform/win/integration_win.cpp:252, 263); по смене времени пересчитать автоблокировку (:224-226) | S | редкое |
| AppUserModelID и проверка закреплённого ярлыка | platform/win/windows_app_user_model_id.cpp:469; platform/win/windows_app_user_model_id.cpp:354 | app/system_notes.rs:30; app/system_notes.rs:108 | частично | Имя есть только у системных уведомлений; ярлык не проверяется, у процесса имя не задано | S | редкое |
| Меню «Открыть с помощью» для файла | platform/win/file_utilities_win.cpp:171 | ui/message_menu.rs:230 | частично | Открывает только программой по умолчанию | S | редкое |
| Пометка «файл из интернета» у скачанного | platform/win/file_utilities_win.cpp:306 | bots/files.rs:177 | частично | Помечаются только файлы мини-приложений, остальные скачанные файлы нет | S | редкое |
| Окно сбоя и отправка отчёта | core/crash_report_window.cpp:292 | app/tray.rs:504 | нет | Ошибки только пишутся в rustgram.log | M | редкое |

## Прокси и соединение

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Список прокси с проверкой и временем ответа | boxes/connection_box.cpp:1016 | settings/proxies.rs:156; settings/proxies.rs:310 | есть | – | – | повседневное |
| Добавить SOCKS5, HTTP или MTProto | boxes/connection_box.cpp:1873 | settings/proxies.rs:235; settings/proxies.rs:65 | есть | – | – | повседневное |
| Включить, выключить, удалить прокси | boxes/connection_box.cpp:1377; boxes/connection_box.cpp:1239 | settings/proxies.rs:191; settings/proxies.rs:208 | есть | – | – | повседневное |
| Прокси доступен ещё до входа в аккаунт | window/window_connecting_widget.cpp:132 | app/login.rs:250 | есть | – | – | повседневное |
| Изменить сохранённый прокси | boxes/connection_box.cpp:1213 | settings/proxies.rs:383; settings/proxies.rs:410 | есть | – | – | редкое |
| Вернуть только что удалённый | boxes/connection_box.cpp:1235 | – | нет | Удаление сразу | S | редкое |
| Поделиться прокси: ссылка, QR, весь список | boxes/connection_box.cpp:1227; boxes/connection_box.cpp:262; boxes/connection_box.cpp:1493 | settings/proxies.rs:255; settings/proxies.rs:274 | есть | – | – | редкое |
| Добавить прокси из буфера обмена | boxes/connection_box.cpp:1328 | settings/proxies.rs:290 | есть | – | – | редкое |
| Системные настройки прокси | boxes/connection_box.cpp:1384 | settings/proxies.rs:248; settings/proxy_ways.rs:124 | частично | Читается только явный адрес прокси Windows; сценарий настройки (PAC) не выполняется, тогда соединение остаётся прежним и об этом сказано | S | редкое |
| Автопереключение между прокси | boxes/connection_box.cpp:1398 | settings/proxy_ways.rs:181 | есть | – | – | редкое |
| Пробовать IPv6 | boxes/connection_box.cpp:1366 | settings/proxies.rs:346 | есть | – | – | редкое |
| Ссылка на прокси открывает окно «Подключить» | core/local_url_handlers.cpp:388; core/local_url_handlers.cpp:405; boxes/connection_box.cpp:2510 | telegram/requests.rs:708; kit/boxes.rs:967 | частично | В окне нет проверки доступности и времени ответа | S | редкое |
| Строка «Тип соединения» (какой транспорт используется) | settings/sections/settings_advanced.cpp:124 | – | невозможно | нет в TDLib 1.8.61: TDLib не сообщает транспорт: есть только ConnectionState (api.tl:9025-9037); эталон: mtp().dctransport() (settings/sections/settings_advanced.cpp:119-130) | – | редкое |

## Код-пароль и автоблокировка

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Включить, сменить, выключить код-пароль | settings/sections/settings_local_passcode.cpp:458; settings/sections/settings_local_passcode.cpp:1322 | app/lock.rs:535; app/lock.rs:692 | есть | – | – | повседневное |
| Страница блокировки с полем кода | window/window_lock_widgets.cpp:120 | app/lock.rs:368 | есть | – | – | повседневное |
| Заблокировать сейчас: Ctrl+L | core/shortcuts.cpp:564 | app/keys.rs:25; app/lock.rs:518 | есть | – | – | повседневное |
| Значок замка над списком чатов | dialogs/dialogs_widget.cpp:250; dialogs/dialogs_widget.cpp:540 | ui/chat_list.rs:529, 605 | есть | – | S | вид |
| Автоблокировка при простое: 1 и 5 минут, 1 и 5 часов | boxes/auto_lock_box.cpp:22; core/application.cpp:1558 | app/lock.rs:32; app/lock.rs:155 | есть | – | – | повседневное |
| Своё время автоблокировки | boxes/auto_lock_box.cpp:21 | app/lock.rs:32 | нет | Только готовые сроки (зато есть «Никогда») | S | редкое |
| Заблокировано с самого запуска | window/window_controller.cpp:396 | app/lock.rs:141 | есть | – | – | повседневное |
| Задержка после неверных попыток | window/window_lock_widgets.cpp:40; window/window_lock_widgets.cpp:297 | app/lock.rs:74; app/lock.rs:265 | есть | – | – | редкое |
| Выход из аккаунтов со страницы блокировки | window/window_lock_widgets.cpp:126 | app/lock.rs:311 | есть | – | – | редкое |
| Под блокировкой закрываются медиа, уведомления, окна ботов; звонок не прерывается | core/application.cpp:1432 | app/lock.rs:167; app/lock.rs:514 | есть | – | – | повседневное |
| Разблокировка через Windows Hello | window/window_lock_widgets.cpp:187; settings/sections/settings_local_passcode.cpp:1619 | app/lock.rs:236; app/hello.rs:56 | есть | Живьём не проверено: настоящее окно Windows вызывать было нельзя | – | редкое |
| Код-пароль шифрует данные на диске | storage/storage_domain.cpp:914 | app/vault.rs:123; app/lock.rs:578; telegram/td/signing.rs:49 | частично | Включается отдельным вопросом. Скачанные файлы не шифрует сам TDLib; на настоящей базе не проверено | S | повседневное |
| Оценка надёжности кода при вводе | ui/widgets/passcode_strength_meter.cpp:80 | – | нет | Нет подсказки | S | вид |

## Сомнения

- **Просмотр трансляции (RTMP)**: код получения кусков потока есть (calls/group_call.rs:630–662), но без запуска нельзя сказать, показывает ли он картинку. Статус «частично» поставлен только за подписи.
- **Кнопка звонка**: в Rustgram перед вызовом открывается панель с выбором «Позвонить/Видео», в эталоне вызов идёт сразу. Посчитано как «есть».
- **«Принимать звонки на этом устройстве»**: в эталоне это переключатель для текущего компьютера, в Rustgram переключатель у каждого сеанса в списке устройств (settings/window/privacy.rs:646). Есть ли он у текущего сеанса, не проверено.
- **Пометки «микрофон выключен» и «батарея»**: ntgcalls 4.0.0-rc02 отдаёт состояние микрофона собеседника (StreamDevice::Microphone), батареи не отдаёт. На настоящем звонке пометка не проверена.
- **Уведомления о реакциях**: TDLib не присылает их в `updateNotificationGroup`, они собираются из updateMessageUnreadReactions (app/notify.rs:1129), не чаще одного окошка в час на сообщение.
- **«Отметить прочитанным»**: кнопка есть только у системных уведомлений Windows, как в эталоне.
- **Спойлеры в уведомлении**: скрытый текст в уведомлении закрыт (`message.covered()`, app/notify.rs:1095), как и код входа (app/notify.rs:268).
- **Счётчик в трее**: считаются чаты основного списка (app/tray.rs:632) с учётом настроек счётчика; сравнение чисел с эталоном не делалось.
- **Запуск свёрнутым**: README обещает, что `--tray` запускает свёрнутой, но в main.rs:68 этот ключ лишь включает значок в примере; свёрнутый запуск зависит от `--autostart` и настройки (main.rs:112).
- **Третья колонка**: в эталоне её включает пользователь, в Rustgram профиль встаёт рядом сам, если хватает места. Оценено как «частично» из-за ширины.
- **Тёмный заголовок** и **сон компьютера** помечены «не применимо»; если считать строго по видимому результату, первое можно назвать «есть», второе «нет».
- **Ссылки tg://**: сверял только список обработчиков `LocalUrlHandlers` с веткой `open_telegram_link` и `deep.rs`; поведение каждой ссылки в отдельности у других агентов.
- **Перетаскивание из Проводника**: окно отправки и зоны сброса относятся к области вложений; здесь оценена только сама возможность.
- **Подмодули**: кнопки заголовка, тени окна, глобальные клавиши, Windows Hello и запрет сна живут в `lib_ui`/`lib_base` (не скачаны); для них ссылка дана на место вызова в основном коде.
- **Качество видео в видеочате** (эталон calls/group/calls_group_viewport.cpp:862) не сверялось: в Rustgram оно решается в помощнике звонков, строки в таблице нет.
