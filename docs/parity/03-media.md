# Медиа, просмотр, истории, стикеры

Сверка Rustgram (worktree parity-dd0b88, только чтение кода) с Telegram Desktop (коммит ee5819bf). Покрыто: просмотр фото и видео во весь экран, управление видео, воспроизведение в ленте чата, плеер музыки и голосовых, запись голосовых и кружков, редактор фото и видео, общие медиа профиля, загрузки и автозагрузка, истории (лента, просмотр, ответ, свои истории, публикация, альбомы), панель эмодзи/стикеров/GIF, наборы стикеров, эмодзи-статус, эффекты, отрисовка TGS/WEBM. Ничего не собиралось и не запускалось: статусы выведены из чтения кода, поведение на экране не проверялось. Пути эталона даны от `Telegram/SourceFiles`, пути Rustgram от `src`. Не проверены: содержимое подмодулей lib_ui, lib_lottie (не скачаны), точные значения стилей `*.style`, окно отправки файлов (кроме входа в редактор), настройки камеры и микрофона (область звонков), подарки и платные медиа.

## Просмотр фото и видео во весь экран

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Открыть фото из чата во весь экран | media/view/media_view_overlay_widget.cpp:4809, :4953 | media/viewer.rs:116, ui/pictures.rs:202 | есть | – | – | повседневное |
| Листание соседних фото и видео чата (стрелки на экране, клавиши ←/→), счётчик «N из M» | media/view/media_view_overlay_widget.cpp:4208, :7914, :7939 | media/viewer.rs:720, :1870; media/viewer_list.rs:57, :78, :144 | есть | – | – | повседневное |
| Колесо мыши листает, Ctrl+колесо меняет масштаб | media/view/media_view_overlay_widget.cpp:7985 | media/viewer.rs:1279 | есть | – | – | вид |
| Масштаб: Ctrl «+»/«−», к точке под курсором | media/view/media_view_overlay_widget.cpp:3098, :3115, :7947 | media/viewer.rs:821, :1007; app/keys.rs:359-364; media/viewer_place.rs:21, :33, :113 | есть | – | – | вид |
| Перетаскивание увеличенной картинки | media/view/media_view_overlay_widget.cpp:8568 | media/viewer.rs:85, :359 | есть | – | – | вид |
| Поворот на 90° (кнопка) | media/view/media_view_overlay_widget.cpp:5848, :1803 | media/viewer.rs:79, :854, :899; media/player.rs:144 | частично | фото и видео поворачиваются, поворот помнится до выхода из программы; GIF не поворачивается, и кнопки у него нет: его показывает то же, что играет его в чате | S | вид |
| Отражение по горизонтали и вертикали (клавиши H, V) | media/view/media_view_overlay_widget.cpp:7919, :7929 | media/viewer.rs:864, :992 | есть | – | – | редкое |
| Сохранить в папку загрузок (кнопка) | media/view/media_view_overlay_widget.cpp:3683, :1006 | media/viewer.rs:1158, :1191, :1542; media/save.rs:22 | частично | настройки пути загрузок нет: папку «Загрузки» называет Windows | S | повседневное |
| «Сохранить как…» (Ctrl+S, меню просмотра) | media/view/media_view_overlay_widget.cpp:3496 | media/viewer_menu.rs:348; app/keys.rs:358; ui/message_menu.rs:160; media/save.rs:87 | есть | – | – | повседневное |
| Копировать фото (Ctrl+C) | media/view/media_view_overlay_widget.cpp:7900, :4003 | ui/frame.rs:322; media/viewer.rs:1085 | есть | – | – | повседневное |
| Копировать кадр видео | media/view/media_view_overlay_widget.cpp:2420 | media/viewer.rs:1085; media/player.rs:154, :311; media/viewer_menu.rs:173 | есть | – | – | редкое |
| Контекстное меню просмотра (правая кнопка, кнопка «⋮») | media/view/media_view_overlay_widget.cpp:2249 | media/viewer_menu.rs:188, :232, :244, :356; media/viewer.rs:1615 | есть | – | – | повседневное |
| «Показать в чате» из просмотра | media/view/media_view_overlay_widget.cpp:3474, :2324 | media/viewer_menu.rs:292 | есть | – | – | повседневное |
| Переслать из просмотра | media/view/media_view_overlay_widget.cpp:3815 | media/viewer_menu.rs:327 | есть | – | – | повседневное |
| Удалить из просмотра | media/view/media_view_overlay_widget.cpp:3834 | media/viewer_menu.rs:334 | есть | – | – | повседневное |
| «Показать все фото/файлы» (переход в общие медиа) | media/view/media_view_overlay_widget.cpp:3896 | media/viewer_menu.rs:302 | частично | открывается профиль чата, а не сразу его раздел «Фото» или «Файлы»: `open_section` в people/profile.rs:277 не виден из других папок | S | редкое |
| «Показать в папке» из просмотра | media/view/media_view_overlay_widget.cpp:3803 | media/viewer_menu.rs:320 | есть | – | – | редкое |
| Поделиться видео с отметкой времени | media/view/media_view_overlay_widget.cpp:3670 | – | нет | пункт «Поделиться с {время}»: пересылке (messages/forward.rs, `Parcel`) нужна отметка времени; в TDLib она есть (inputMessageForwarded.new_video_start_timestamp) | S | редкое |
| Стикеры, прикреплённые к фото | media/view/media_view_overlay_widget.cpp:4027 | – | нет | пункт и окно наборов; в `Media` (telegram/model.rs:103) нет признака, что у фото есть стикеры | S | редкое |
| Создать стикер из открытого фото | media/view/media_view_overlay_widget.cpp:2456, boxes/sticker_creator_box.cpp:912 | – | нет | пункт меню и редактор стикера | M | редкое |
| Подпись под медиа | media/view/media_view_overlay_widget.cpp:4484, :7701 | media/viewer.rs:1472 | частично | оформление, ссылки и кастомные эмодзи есть; там, где подпись обрезана по четверти высоты окна, нет многоточия. Раскрыть её нельзя и в эталоне: ссылка «ещё» есть только у историй (media/view/media_view_overlay_widget.cpp:2017) | S | повседневное |
| Имя отправителя и дата внизу; клик по ним | media/view/media_view_overlay_widget.cpp:1865, :1881, :4466 | media/viewer.rs:1814, :1835, :1849 | есть | – | – | вид |
| Полоса миниатюр альбома | media/view/media_view_group_thumbs.cpp:40, media/view/media_view_overlay_widget.cpp:4634 | media/viewer_thumbs.rs:76, :137, :154 | есть | – | – | вид |
| Просмотр фото профиля с листанием | media/view/media_view_overlay_widget.cpp:4284 | people/profile.rs:425, telegram/td/people.rs:191 | частично | нет «Сделать основной», удаления, жалобы; берутся первые 50. В `Shot` нет номера фото (telegram/td/people.rs:237), а для удаления нужен вопрос в kit/boxes.rs | S | повседневное |
| Фото из превью ссылки и Instant View в просмотре | media/view/media_view_overlay_widget.cpp:4343, :4416 | – (messages/previews.rs:224 открывает ссылку) | нет | открытие картинки превью и листание картинок страницы: `view` (media/viewer.rs:515) их примет, звать его надо из messages/previews.rs | S | редкое |
| Картинка, отправленная файлом, открывается в просмотре | media/view/media_view_overlay_widget.cpp:5058 | media/viewer.rs:455, :71; media/playback.rs:416 | частично | пределы эталона есть (не больше 12032×9024, на экране не длиннее 4096); листаются только скачанные картинки-файлы загруженной части чата; нескачанную открывает второй клик, после загрузки | S | повседневное |
| GIF во весь экран | media/view/media_view_overlay_widget.cpp:5058 | media/viewer.rs:269, :423, :1078; media/playback.rs:538 | есть | – | – | редкое |
| Исчезающие фото и видео (с таймером) | media/view/media_view_overlay_widget.cpp:1331, :1408 | media/viewer.rs:159, :661, :1699 | частично | значок с обратным отсчётом и значок «один просмотр» есть; у второго нет подсказки (lng_ttl_photo_tooltip_in) | S | редкое |
| Индикатор загрузки (кольцо) | media/view/media_view_overlay_widget.cpp:6976 | media/viewer.rs:1678; media/playback.rs:585 | есть | – | – | вид |
| Автоскрытие элементов управления при бездействии | media/view/media_view_overlay_widget.cpp:990, :3400 | media/viewer.rs:741, :756 | есть | – | – | вид |
| Отдельное окно просмотра: оконный режим, свернуть, другой монитор | media/view/media_view_overlay_widget.cpp:1051, :1170, :3342 | media/viewer.rs:515 | частично | просмотр рисуется в главном окне и переводит его в полный экран; своего окна и оконного режима нет (окно создаётся в app/, не в media/) | M | вид |
| Предзагрузка соседних медиа | media/view/media_view_overlay_widget.cpp:4252 | media/viewer.rs:640 | есть | – | – | вид |
| Защита от снимков экрана для защищённого контента | media/view/media_view_overlay_widget.cpp:957, :4964 | media/viewer.rs:376, :1366, :1390 | есть | – | – | редкое |
| Листание жестом тачпада | media/view/media_view_overlay_widget.cpp:8006 | media/viewer.rs:1279 | частично | жест листает после 80px; нет кружка-индикатора жеста (Ui::Controls::SetupSwipeBack); на настоящем тачпаде не проверено | S | редкое |
| Кнопка голосования и список голосов для опроса с медиа | media/view/media_view_overlay_widget.cpp:2097, :2158 | – | невозможно | нет в TDLib 1.8.61: в TDLib нет медиа в вариантах опроса: pollOption и poll без медиа (api.tl:390, 586); эталон: PollAnswerMediaItem (media/view/media_view_overlay_widget.cpp:2073-2090) | – | редкое |
| Распознавание текста на фото | platform/win/text_recognition_win.h:15 | – | не применимо | на Windows в эталоне выключено (IsAvailable возвращает false) | – | редкое |

## Управление видео

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Панель: пуск/пауза, полоса перемотки, текущее и полное время | media/view/media_view_playback_controls.cpp:39, :109, :141, :417 | media/viewer_film.rs:570, :177 | есть | – | – | повседневное |
| Громкость ползунком | media/view/media_view_playback_controls.cpp:43, :252, media/view/media_view_overlay_widget.cpp:6058 | media/viewer_film.rs:529, :631, :678 | частично | ползунок и кнопка есть; громкость помнится до выхода из программы: в app/layout.rs для неё нет строки | S | повседневное |
| Скорость видео 0,5–2,5× | media/view/media_view_playback_controls.cpp:44, media/player/media_player_dropdown.cpp:179, media/media_common.h:42 | media/viewer_film.rs:540, :696, :758 | частично | кнопка, меню и ползунок есть; скорость помнится до выхода из программы: в app/layout.rs для неё нет строки | S | повседневное |
| Выбор качества видео | media/view/media_view_overlay_widget.cpp:6103, :6153, media/player/media_player_dropdown.cpp:984 | – | нет | чтение alternative_videos и меню; в `Media` (telegram/model.rs:103) других качеств нет | M | редкое |
| Полноэкранный режим видео: кнопка, двойной клик | media/view/media_view_playback_controls.cpp:47, :116, media/view/media_view_overlay_widget.cpp:8585 | media/viewer.rs:841, :1214; media/viewer_film.rs:722 | есть | – | – | вид |
| Видео поверх окон (картинка в картинке) | media/view/media_view_pip.cpp:965, :1238, media/view/media_view_overlay_widget.cpp:6208 | – | нет | отдельное окно поверх всех, перетаскивание и размер, кнопки, возврат в просмотр | L | повседневное |
| Клавиши видео: K, J/L, ←/→ на 5 с, 0–9 | media/view/media_view_overlay_widget.cpp:7814, :7823, :7877, :7884 | media/viewer.rs:949, :956, :965, :969 | есть | – | – | вид |
| Ускорение 2× при удержании пробела или мыши | media/view/media_view_overlay_widget.cpp:7366 | media/viewer_film.rs:300, :328, :347, :367 | есть | – | – | редкое |
| Покадровый шаг клавишами «,» и «.» | media/view/media_view_overlay_widget.cpp:5907 | media/viewer.rs:1054, :1007; app/keys.rs:365-366; media/player.rs:171 | частично | клавиши есть, удержанная шагает не чаще раза в 150 мс, как в эталоне; назад Media Foundation шагает не на каждое нажатие | S | редкое |
| Главы (отметки времени) на полосе, Alt+←/→ | media/view/media_view_playback_controls.cpp:294, media/view/media_view_overlay_widget.cpp:4583, :7845 | media/viewer_film.rs:91, :435, :467, :643; app/keys.rs:367-368 | частично | разрывы на полосе, название главы под ней, плашка при переходе и Alt+←/→ есть; название меняется без сдвига; в примере нет видео с главами | S | редкое |
| Переход по отметке времени из текста сообщения | history/view/media/history_view_media.cpp:75, history/history_item.cpp:5471 | media/playback.rs:72, messages/interact.rs:123 | есть | – | – | редкое |
| Потоковое воспроизведение (играет во время загрузки) | media/streaming/media_streaming_loader_mtproto.cpp:24, media/streaming/media_streaming_reader.cpp:29, media/streaming/media_streaming_player.cpp:85 | – (telegram/td/files.rs:103: файл качается целиком, потом играет) | нет | чтение частично загруженного файла, перемотка в незагруженное место, полоса загруженного | L | повседневное |
| Набор форматов видео и звука | media/streaming/media_streaming_file.cpp (свой ffmpeg) | media/player.rs:1, media/video.rs:41 | частично | играет только то, что умеет Media Foundation в Windows; свой декодер не встроен | L | повседневное |
| Системная панель мультимедиа Windows (SMTC) | media/system_media_controls_manager.cpp:278, media/view/media_view_overlay_widget.cpp:6517 | – | нет | регистрация и кнопки; нужны возможности `Media` крейта windows в Cargo.toml | M | редкое |
| Реклама в видео | media/view/media_view_playback_sponsored.cpp:8 | – | нет | запрос и показ | M | редкое |
| Настройка аппаратного декодирования | settings/sections/settings_advanced.cpp:956 | – | не применимо | декодирует Media Foundation, выбор делает система | – | редкое |

## Воспроизведение в ленте чата

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| GIF играют сами в ленте | history/view/media/history_view_gif.cpp:246, :216 | ui/pictures.rs:135, media/motion.rs:332 | есть | – | – | повседневное |
| Кружки: играют без звука, клик включает звук, кольцо прогресса | history/view/media/history_view_gif.cpp:617, :898 | media/playback.rs:362, media/playback.rs:509, ui/bubble.rs:198 | есть | – | – | повседневное |
| Перемотка кружка | history/view/media/history_view_video_message_seek.cpp:20 | media/playback.rs:509 | есть | – | – | редкое |
| Плавающий кружок, когда сообщение ушло с экрана | media/player/media_player_float.cpp:87, mainwidget.cpp:348 | – | нет | плавающее окно в углу с перетаскиванием | M | вид |
| Голосовые и кружки играют подряд | media/player/media_player_instance.cpp:544, :599 | media/playback.rs:177, media/playback.rs:228 | есть | – | – | повседневное |
| Обычное видео в ленте само играет без звука | data/data_auto_download.cpp:356, history/view/media/history_view_gif.cpp:674 | – (media/playback.rs:454: только кнопка) | нет | автопроигрывание и переключатель; сейчас видео играет в пузыре со звуком по кнопке | M | вид |
| Голосовое: волна, пуск/пауза, перемотка по волне, точка «не прослушано» | history/view/media/history_view_document.cpp:36, :2231 | media/playback.rs:677, media/playback.rs:264, media/playback.rs:824, media/voice.rs:100 | есть | – | – | повседневное |
| Расшифровка голосовых и кружков | history/view/history_view_transcribe_button.cpp:77 | media/speech.rs:47, ui/message_menu.rs:102 | частично | через меню и отдельное окошко; нет кнопки у сообщения и текста под ним | S | платное |
| Одноразовые голосовые и кружки | chat_helpers/ttl_media_layer_widget.cpp:507 | media/playback.rs:123, telegram/td/content.rs:463 | частично | играют как обычные, без отдельного слоя и пояснения | M | редкое |
| Музыка: карточка с обложкой, длительностью и размером | history/view/media/history_view_document.cpp:546 | media/playback.rs:594, :605, :640 | есть | – | – | повседневное |
| Спойлер на фото и видео | history/view/media/history_view_media_spoiler.h:19 | ui/pictures.rs:114, 173, kit/particles.rs:170, ui/message_menu.rs:106 | есть | – | – | вид |
| Альбом мозаикой | history/view/media/history_view_media_grouped.cpp:72 | media/album.rs:181 | есть | – | – | повседневное |
| Стикер в ленте: клик открывает набор | history/view/media/history_view_sticker.cpp:507 | ui/bubble.rs:183, people/strangers.rs:277 | есть | – | – | повседневное |

## Плеер музыки и голосовых

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Панель над чатом: название, пуск/пауза, закрыть | media/player/media_player_widget.cpp:40, :122, :310 | media/player_bar.rs:716 | есть | – | – | повседневное |
| Предыдущий и следующий трек | media/player/media_player_widget.cpp:798, media/player/media_player_instance.cpp:599 | media/player_bar.rs:373, media/player_bar.rs:419, media/playback.rs:228 | есть | у сервера спрашивается по 50 сообщений с каждой стороны от того, что играет, и снова у каждого следующего | – | повседневное |
| Перемотка по полосе | media/player/media_player_widget.cpp:108, :384 | media/player_bar.rs:924, media/playback.rs:264 | есть | – | – | повседневное |
| Клик по названию ведёт к сообщению | media/player/media_player_widget.cpp:313 | media/player_bar.rs:896 | есть | – | – | повседневное |
| Время трека в панели | media/player/media_player_widget.cpp:712 | media/player_bar.rs:758 | есть | как в эталоне: одно число, где играет, а пока не играет, вся длина | – | вид |
| Скорость голосовых: меню и ползунок 0,5–2,5× | media/player/media_player_dropdown.cpp:45, :179, :221 | media/player_bar.rs:528, media/player_bar.rs:448 | есть | – | – | повседневное |
| Скорость музыки | media/player/media_player_widget.cpp:69 | media/player_bar.rs:154, media/player_bar.rs:528 | есть | как в эталоне, только у записей от 20 минут | – | редкое |
| Громкость ползунком | media/player/media_player_volume_controller.cpp:25, media/player/media_player_widget.cpp:199 | media/player_bar.rs:623, media/player_bar.rs:469, media/player_bar.rs:159 | есть | – | – | повседневное |
| Повтор: один трек, все | media/player/media_player_widget.cpp:145, :616, media/player/media_player_instance.cpp:201 | media/player_bar.rs:373, media/playback.rs:177 | есть | – | – | повседневное |
| Порядок: обратный, случайный | media/player/media_player_dropdown.cpp:700, media/player/media_player_instance.cpp:209, :666 | media/player_bar.rs:587, media/player_bar.rs:373 | есть | – | – | редкое |
| Плейлист выпадающим списком | media/player/media_player_panel.cpp:41, media/player/media_player_widget.cpp:557 | media/player_bar.rs:641 | есть | – | – | повседневное |
| Мультимедийные клавиши клавиатуры | media/player/media_player_instance.cpp:1533 | – | нет | пуск/пауза, следующий, предыдущий | S | повседневное |
| Музыка в системной панели Windows (SMTC) | media/system_media_controls_manager.cpp:278 | – | нет | название, обложка, кнопки | M | редкое |
| Учёт прослушивания музыки | media/player/media_player_listen_tracker.cpp:23 | – | невозможно | нет в TDLib 1.8.61: в TDLib нет отчёта о прослушивании (ближайшее openMessageContent, api.tl:11978, без длительности); эталон: messages.reportMusicListen (media/player/media_player_listen_tracker.cpp:79) | – | редкое |

## Запись голосовых и кружков

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Удержание кнопки записывает, отпускание отправляет | history/view/controls/history_view_voice_record_bar.cpp:3120, :3413 | media/record_bar.rs:419, media/record_bar.rs:893, media/record.rs:533 | есть | – | – | повседневное |
| Клик переключает голосовое и кружок | history/view/controls/history_view_voice_record_button.cpp:65 | media/record_bar.rs:893, media/record_bar.rs:974 | есть | – | – | повседневное |
| Подсказка «удерживайте кнопку» | history/view/controls/history_view_voice_record_bar.cpp:3379 | media/record_bar.rs:893 | есть | – | – | вид |
| Отмена записи: отпустить вне поля | history/view/controls/history_view_voice_record_bar.cpp:2444, :2479 | media/record_bar.rs:864, media/record_bar.rs:893 | есть | – | – | вид |
| Замок: запись без удержания | history/view/controls/history_view_voice_record_bar.cpp:2129, :3097 | media/record_bar.rs:231, media/record_bar.rs:864, media/record_lock.rs:46 | есть | – | – | вид |
| Пауза и продолжение записи | history/view/controls/history_view_voice_record_bar.cpp:3440, :2811 | media/record_bar.rs:757, media/record.rs:250, media/record.rs:875 | есть | – | – | повседневное |
| Прослушать записанное перед отправкой | history/view/controls/history_view_voice_record_bar.cpp:782, :1229 | media/record_bar.rs:779, media/record_bar.rs:1308 | есть | – | – | повседневное |
| Обрезка записи перед отправкой | history/view/controls/history_view_voice_record_bar.cpp:2917, history/view/controls/history_view_voice_record_cut.cpp:15 | media/record_trim.rs:67, media/record_bar.rs:799, media/record.rs:492, media/record.rs:924 | есть | – | – | редкое |
| Одноразовое голосовое или кружок («прослушать один раз») | history/view/controls/history_view_voice_record_bar.cpp:612, :4023 | media/record_bar.rs:1191, media/record_bar.rs:822, telegram/td/sending.rs:335 | есть | отправка с самоуничтожением на сервере не проверена: пример работает без аккаунта | – | редкое |
| Подтверждение при отмене закреплённой записи | history/view/controls/history_view_voice_record_bar.cpp:4084 | media/record_bar.rs:699, media/record_bar.rs:725, ui/opening.rs:63, kit/boxes.rs:204 | есть | – | – | редкое |
| Таймер, мигающая точка, круг по уровню звука | history/view/controls/history_view_voice_record_bar.cpp:3776, :3799, :3082 | media/record_bar.rs:1023, media/blobs.rs:182 | есть | – | – | вид |
| Кружок: предпросмотр с камеры, кольцо времени, предел 60 с | ui/controls/round_video_recorder.cpp:246, history/view/controls/history_view_voice_record_bar.cpp:4120 | media/record_bar.rs:1467, media/record.rs:962, media/record.rs:36 | есть | – | – | повседневное |
| Кружок: просмотр записанного перед отправкой | history/view/controls/history_view_voice_record_bar.cpp:129 | media/record_bar.rs:1467, media/record_trim.rs:171 | есть | – | – | редкое |
| Отправить запись без звука или по расписанию | history/view/controls/history_view_voice_record_bar.cpp:3828 | messages/later.rs:115, messages/later.rs:144, media/record_bar.rs:686 | есть | – | – | редкое |
| Статус «записывает голосовое» для собеседника | history/view/controls/history_view_voice_record_bar.cpp:3859 | media/record_bar.rs:487, telegram/td/sending.rs:324 | есть | – | – | повседневное |
| Сочетания клавиш для записи | core/shortcuts.cpp:131, :144 | app/keys.rs:67, media/record_bar.rs:440 | есть | – | – | редкое |
| Текст по мере записи (распознавание на лету) | history/view/controls/history_view_voice_live_text.cpp:236, history/view/controls/history_view_voice_record_bar.cpp:3341 | – | нет | вся функция | L | редкое |
| Отправить аудиофайл как голосовое | boxes/send_files_box.cpp:1977 | media/attach.rs:137, :347; editor/mod.rs:231 | частично | пометка ставится до «Отправить», только OGG с Opus, как в эталоне; запрет голосовых в группе не проверяется | S | редкое |
| Запись в Opus/Ogg с волной | media/audio/media_audio_capture.cpp:141 | media/record.rs:369, :416 | есть | – | – | повседневное |

## Редактор фото и видео перед отправкой

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Открыть редактор из окна отправки и при правке | boxes/send_files_box.cpp:1754, boxes/edit_caption_box.cpp:910, editor/photo_editor.cpp:290 | media/attach.rs:441; editor/mod.rs:209, :231, :259 | частично | из окна отправки и из окна замены файла работает; у правки сообщения нет входа в редактор с его нынешним фото (полоса правки в ui/conversation.rs) | S | повседневное |
| Обрезка: свободная, квадрат, исходные пропорции | editor/editor_crop.cpp:87, editor/photo_editor_controls.cpp:993 | editor/crop.rs:24, :103, :134; editor/frame.rs:211, :324 | есть | – | – | повседневное |
| Поворот и отражение | editor/photo_editor_controls.cpp:471, :685 | editor/crop.rs:135, :140; editor/frame.rs:97 | есть | – | – | повседневное |
| Рисование кистью, выбор цвета и толщины | editor/editor_paint.cpp:141, editor/color_picker.cpp:33 | editor/paint.rs:231, :287, :341, :481; editor/scene.rs:356 | частично | цвет, толщина и выбранная кисть помнятся только до выхода из программы: нужно поле в app/layout.rs | S | повседневное |
| Фигуры и стрелки | editor/photo_editor_controls.cpp:1184 | editor/things.rs:130, :189, :436; editor/draw.rs:218 | частично | галочка «С заливкой» помнится только до выхода из программы: то же поле в app/layout.rs | S | редкое |
| Текст на фото: шрифты, стили, выравнивание | editor/scene/scene_item_text.cpp:497, :881 | editor/typing.rs:71, :314; editor/words.rs:122, :153; editor/things.rs:359, :415 | частично | шрифт, стиль, выравнивание и размер помнятся только до выхода из программы: то же поле в app/layout.rs | S | редкое |
| Стикеры и эмодзи на фото | editor/controllers/stickers_panel_controller.cpp:107, editor/scene/scene_item_sticker.cpp:24 | editor/stickers.rs:175, :181, :215, :232 | частично | нет масок, поиска, полосы наборов и своих эмодзи; движущийся стикер ложится одним кадром | S | редкое |
| Отмена и повтор действий | editor/controllers/undo_controller.cpp:15, editor/photo_editor_controls.cpp:911 | editor/scene.rs:167, :229, :237; editor/paint.rs:309 | есть | – | – | редкое |
| Улучшение фото (Enhance) | editor/editor_enhance.cpp:37 | editor/enhance.rs:38; editor/mod.rs:512, :545 | частично | готово, но включается только у фото для истории, как в эталоне (photo_editor_content.cpp:735), а редактора историй ещё нет | – | редкое |
| Видео: обрезка по времени, качество, без звука, в GIF | editor/video/video_editor.cpp:203, editor/editor_trim_timeline.cpp:29, editor/editor_audio_menu.cpp:37, editor/editor_gif.cpp:21 | – | нет | видеоредактор и перекодирование | L | редкое |
| Памятка по клавишам редактора | editor/editor_keys_legend.cpp:67 | editor/legend.rs:69; editor/mod.rs:978 | есть | – | – | редкое |

## Общие медиа в профиле

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Разделы с числами: фото, видео, файлы, музыка, ссылки, голосовые, GIF | info/media/info_media_buttons.cpp:46, :104 | people/profile.rs:41, :57, telegram/td/people.rs:261 | есть | – | – | повседневное |
| Раздел «Опросы» | info/media/info_media_buttons.cpp:112 | – | нет | раздел и фильтр | S | редкое |
| Сетка фото и видео, клик открывает просмотр с листанием | overview/overview_layout.cpp:404 | people/profile.rs:856, :897, :940 | есть | – | – | повседневное |
| Подгрузка при прокрутке | info/media/info_media_list_widget.cpp:180 | people/profile.rs:882, telegram/td/people.rs:287 | частично | по кнопке «Показать ещё», а не сама | S | вид |
| Заголовки месяцев | info/media/info_media_list_section.cpp:27 | – | нет | группировка по месяцам | S | вид |
| Масштаб сетки | info/media/info_media_grid_zoom.cpp:8 | – | нет | смена числа колонок | S | редкое |
| Поиск внутри раздела | info/media/info_media_widget.cpp:104 | – | нет | поле поиска для файлов, ссылок, музыки | M | повседневное |
| Выделение нескольких, переслать и удалить | info/media/info_media_list_widget.cpp:598, :1660, :1669 | – | нет | режим выделения и панель действий | M | повседневное |
| Меню элемента: в чат, переслать, показать в папке, отменить загрузку | info/media/info_media_list_widget.cpp:1464, :1555, :1583, :1609 | – | нет | правая кнопка в общих медиа | M | повседневное |
| Строки файлов, музыки, голосовых: загрузка и воспроизведение | overview/overview_layout.cpp:1047, :1439 | people/profile.rs:951, :1045 | есть | – | – | повседневное |
| Ссылки: заголовок страницы и миниатюра | overview/overview_layout.cpp:2096 | people/profile.rs:973, :1045 | частично | только адрес, отправитель и дата; перейти к сообщению нельзя | S | вид |
| Отдельно голосовые и отдельно кружки | info/media/info_media_voice_filter.cpp:23 | – | нет | фильтр | S | редкое |
| GIF в сетке играют | overview/overview_layout.cpp:2658 | people/profile.rs:936 | частично | неподвижная картинка с меткой «GIF», клик ведёт к сообщению | S | вид |
| Пустой раздел | info/media/info_media_empty_widget.cpp:36 | people/profile.rs:877 | есть | – | – | вид |

## Загрузки и автозагрузка

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Список загрузок | info/downloads/info_downloads_widget.cpp:139, info/downloads/info_downloads_provider.cpp:37 | media/downloads.rs:77, :171 | частично | страница настроек вместо раздела; первые 100 без подгрузки | S | повседневное |
| Пункт «Загрузки» в меню и настройках | settings/sections/settings_advanced.cpp:180, dialogs/dialogs_widget.cpp:1484 | people/profile.rs:1216, settings/window/storage.rs:136 | есть | – | – | повседневное |
| Поиск по загрузкам | info/downloads/info_downloads_inner_widget.cpp:58 | – (media/downloads.rs:94: запрос пустой) | нет | поле поиска | S | редкое |
| Отмена идущей загрузки | data/data_download_manager.cpp:1009 | media/playback.rs:64, media/downloads.rs:134, :261 | есть | – | – | повседневное |
| Перейти к сообщению, показать в папке | info/media/info_media_list_widget.cpp:1555, :1609 | media/downloads.rs:232, :256 | есть | – | – | повседневное |
| Удалить файлы с диска, очистить всё | data/data_download_manager.cpp:540, :592, info/downloads/info_downloads_widget.cpp:117 | media/downloads.rs:148, :298 | частично | убирает только из списка, файлы остаются на диске | S | редкое |
| Полоса хода загрузок под списком чатов | ui/controls/download_bar.cpp:35, dialogs/dialogs_widget.cpp:678 | – | нет | полоса с прогрессом и переходом в список | M | вид |
| Папка загрузок: по умолчанию, временная, своя | boxes/download_path_box.cpp:33, settings/sections/settings_advanced.cpp:156 | – | нет | настройка и использование пути | S | повседневное |
| «Спрашивать путь для каждого файла» | settings/sections/settings_advanced.cpp:193 | – | нет | переключатель | S | редкое |
| Автозагрузка отдельно для личных чатов, групп и каналов | settings/sections/settings_advanced.cpp:285, boxes/auto_download_box.cpp:229 | settings/window/storage.rs:108, telegram/td/loading.rs:188 | частично | один общий набор из трёх переключателей (фото; GIF и кружки; голосовые) без деления по видам чатов | M | повседневное |
| Предел размера для автозагрузки файлов, видео, музыки | boxes/auto_download_box.cpp:153, :234, :250 | – (settings/window/storage.rs:124: только по нажатию) | нет | ползунок размера и типы «файлы», «видео», «музыка» | S | редкое |
| Переключатели автовоспроизведения GIF и видео | boxes/auto_download_box.cpp:242, data/data_auto_download.cpp:356 | – | нет | настройка; сейчас GIF играют всегда | S | вид |
| Управление кэшем: размер по видам, пределы размера и срока | settings/sections/settings_local_storage.cpp:148, :181 | settings/window/storage.rs:34, :51 | частично | только общий размер и «удалить всё» | M | редкое |
| Энергосбережение: отключить анимации стикеров, эмодзи, автовоспроизведение | settings/settings_power_saving.cpp:36, :146 | – | нет | окно и учёт флажков в отрисовке | M | редкое |

## Истории: лента и просмотр

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Лента историй над списком чатов | dialogs/ui/dialogs_stories_list.cpp:96, :420 | stories/story.rs:472, 528; stories/unfold.rs:131 | частично | протяжка тачпадом без пружины | S | вид |
| Кольцо историй на аватарах, новое и просмотренное | dialogs/ui/dialogs_stories_list.cpp:420 | stories/ring.rs:101, stories/story.rs:527, :559, ui/chat_list.rs:1089; клик по фото с кольцом открывает истории в списке чатов (ui/chat_list.rs:875, chats/rows.rs:366) и в профиле (people/profile.rs:520, stories/caption.rs:99) | частично | клик не открывает истории в списке контактов (boxes/peer_list_controllers.cpp:606-627) и в строке архива (dialogs/dialogs_widget.cpp:1036: нужен список скрытых историй); в шапке чата кольца в эталоне нет (history/view/history_view_top_bar_widget.cpp:856-884) | S | вид |
| Меню автора в ленте: скрыть в архив, профиль, написать | dialogs/ui/dialogs_stories_content.cpp:300 | – | нет | правая кнопка по автору | S | редкое |
| Скрытые истории в папке «Архив» | data/data_stories.cpp:297, :1375 | – (telegram/requests.rs:847, :857: только основной список) | нет | второй список и перенос между ними | S | редкое |
| Просмотр: фото 5 с, видео, полоски прогресса, переход к следующему автору | media/stories/media_stories_controller.cpp:71, :853, :1417, media/stories/media_stories_slider.cpp:26 | stories/story.rs:20, :213, :325, :341, :573 | есть | – | – | повседневное |
| Листание: клик по краям, стрелки, ←/→, Esc | media/stories/media_stories_controller.cpp:1916, media/view/media_view_overlay_widget.cpp:7939 | stories/story.rs:376, :639, :787 | есть | – | – | повседневное |
| Пауза: пробел, кнопка, удержание мыши | media/stories/media_stories_controller.cpp:1520, media/stories/media_stories_header.cpp:340 | stories/story.rs:392, :399, :691 | частично | нет паузы удержанием | S | вид |
| Превью соседних авторов по бокам | media/stories/media_stories_sibling.cpp:253, media/stories/media_stories_controller.cpp:74 | stories/beside.rs:97, :292 | есть | – | – | вид |
| Шапка: автор, время, переход в профиль | media/stories/media_stories_header.cpp:303 | stories/story.rs:652 | частично | нет значка приватности, пометки «изменено», автора репоста | S | вид |
| Звук видео: выключить, громкость | media/stories/media_stories_header.cpp:341, media/view/media_view_overlay_widget.cpp:6409 | stories/story.rs:728 | частично | только «без звука», ползунка нет | S | вид |
| Подпись истории | media/view/media_view_story_caption.cpp:18, media/view/media_view_overlay_widget.cpp:2020, media/stories/media_stories_caption_full_view.cpp:27 | stories/caption.rs:34, :85, :133; stories/story.rs:147 | есть | – | – | повседневное |
| Отметка о просмотре | media/stories/media_stories_controller.cpp:1380, data/data_stories.cpp:1275 | telegram/requests.rs:872, :907, stories/story.rs:309 | есть | – | – | повседневное |
| Ответ текстом | media/stories/media_stories_reply.cpp:175, :251 | stories/story.rs:416, :753, telegram/requests.rs:922 | есть | – | – | повседневное |
| Ответ стикером, GIF, панель эмодзи в поле | media/stories/media_stories_reply.cpp:385, :464 | – | нет | панель и отправка в ответ на историю | M | повседневное |
| Ответ голосовым или кружком | media/stories/media_stories_reply.cpp:347 | – | нет | запись в поле ответа | M | редкое |
| Ответ фото или файлом | media/stories/media_stories_reply.cpp:183 | – | нет | скрепка и окно отправки | M | редкое |
| Лайк сердцем | media/stories/media_stories_reactions.cpp:1182 | stories/story.rs:406, :826, telegram/requests.rs:915 | есть | – | – | повседневное |
| Реакция любым эмодзи (панель реакций) | media/stories/media_stories_reactions.cpp:793, :812 | – | нет | панель и отправка выбранной реакции | M | повседневное |
| Области на истории: место, ссылка, виджет реакции, погода, запись канала | media/stories/media_stories_controller.cpp:1101, media/stories/media_stories_reactions.cpp:63 | – | нет | чтение областей и нажатия по ним | L | редкое |
| Жалоба на историю | media/stories/media_stories_controller.cpp:1883 | stories/story.rs:720, messages/about.rs:503 | есть | – | – | редкое |
| Поделиться историей, скопировать ссылку | media/stories/media_stories_share.cpp:34, :47, media/stories/media_stories_controller.cpp:1849 | – | нет | кнопка, выбор чатов, ссылка | M | повседневное |
| Репост истории | media/stories/media_stories_controller.cpp:631, media/stories/media_stories_repost_view.cpp:33 | – | нет | публикация чужой истории у себя и плашка источника | M | редкое |
| Скрытый просмотр (Premium) | media/stories/media_stories_stealth.cpp:188, data/data_stories.cpp:1118 | – | нет | окно и включение режима | S | платное |
| Истории каналов и групп: просмотр | media/stories/media_stories_controller.cpp:721 | stories/story.rs:206, telegram/requests.rs:857 | есть | – | – | повседневное |
| Прямые эфиры в историях | media/view/media_view_video_stream.cpp:30, media/stories/media_stories_header.cpp:310, media/view/media_view_overlay_widget.cpp:5215 | – (telegram/requests.rs:862, :1021: эфиры отброшены) | нет | показ эфира в ленте, поток видео, комментарии, платные реакции | L | редкое |
| Открыть историю по ссылке и из пересланного сообщения | window/window_session_controller.cpp:847 | telegram/deep.rs:52, :150, stories/story.rs:141, :187 | есть | – | – | редкое |
| Заглушка для неподдерживаемой истории | media/stories/media_stories_controller.cpp:254 | stories/story.rs:566 | есть | – | – | редкое |
| Предзагрузка следующих историй | media/stories/media_stories_controller.cpp:828, data/data_stories.cpp:602 | stories/beside.rs:153, :209 | есть | – | – | вид |

## Истории: свои, профиль, публикация

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Кто смотрел и как отреагировал | media/stories/media_stories_recent_views.cpp:163, :269, :436, data/data_stories.cpp:1540 | messages/about.rs:316, stories/story.rs:699 | частично | отдельное окошко (история при этом закрывается), одна страница; нет счётчика под историей, поиска, сортировки, меню человека | M | повседневное |
| Удалить свою историю | media/stories/media_stories_controller.cpp:1856 | stories/story.rs:713, stories/post.rs:335 | есть | – | – | повседневное |
| Изменить приватность опубликованной истории | media/view/media_view_overlay_widget.cpp:2520, boxes/send_story_box.cpp:795 | stories/story.rs:705, stories/post.rs:351, :370 | частично | только «Все», «Контакты», «Близкие друзья»; выбрать людей и исключения нельзя | M | редкое |
| Изменить историю: медиа и подпись | media/view/media_view_overlay_widget.cpp:2506, media/stories/media_stories_post.cpp:2061 | stories/shelf.rs:198, :205 | частично | меняется только подпись, без оформления | M | редкое |
| Оставить в профиле или убрать в архив | media/view/media_view_overlay_widget.cpp:2348, data/data_stories.cpp:2205 | stories/shelf.rs:165, :249 | есть | – | – | повседневное |
| Закрепить историю вверху профиля | data/data_stories.cpp:2299, info/media/info_media_list_widget.cpp:1650 | – | нет | пункт и вызов | S | редкое |
| Истории в профиле сеткой | info/stories/info_stories_inner_widget.cpp:58, info/stories/info_stories_widget.cpp:406 | stories/shelf.rs:89, :256 | есть | – | – | повседневное |
| Архив своих историй | info/stories/info_stories_inner_widget.cpp:389, :615 | stories/shelf.rs:53, :63, people/profile.rs:855 | есть | – | – | редкое |
| Альбомы: создать, переименовать, удалить, добавить и убрать историю | info/stories/info_stories_albums.cpp:39, info/stories/info_stories_inner_widget.cpp:815, :922, :932, data/data_stories.cpp:1981 | stories/albums.rs:124, :208, :254, :280, :318 | есть | – | – | редкое |
| Альбомы: поделиться ссылкой, изменить порядок | info/stories/info_stories_inner_widget.cpp:917, :927, data/data_stories.cpp:2073 | – (telegram/deep.rs:55: только открыть по ссылке) | нет | оба действия | S | редкое |
| Выделить несколько историй, действия разом | info/media/info_media_list_widget.cpp:1669, :1677 | – | нет | режим выделения | M | редкое |
| Статистика истории канала | info/statistics/info_statistics_widget.cpp:104, info/statistics/info_statistics_inner_widget.cpp:677 | – | нет | страница статистики | M | редкое |
| Публикация: выбрать фото или видео | media/stories/media_stories_post.cpp:1264 | stories/post.rs:210, stories/story.rs:485 | есть | – | – | повседневное |
| Публикация: редактор (обрезка, рисование, текст, стикеры, ссылка, место, погода) | editor/photo_editor.cpp:290, editor/editor_paint.cpp:1142, :1223, editor/editor_story_areas.cpp:54 | – (stories/post.rs:88: картинка сама вписывается в 9:16 с размытым фоном) | нет | редактор истории | L | редкое |
| Публикация видео: выбор отрезка, перекодирование | editor/video/video_editor.cpp:203, media/stories/media_stories_post.cpp:553 | stories/post.rs:149 | частично | берутся первые 60 с, отрезок и обложку выбрать нельзя | M | редкое |
| Публикация: подпись с оформлением и эмодзи | editor/editor_caption_bar.cpp:189 | stories/post.rs:256, :299 | частично | простой текст | S | редкое |
| Публикация: кто увидит (все, контакты, близкие, выбранные, исключения) | boxes/send_story_box.cpp:412, :431, :450, :466, :235 | stories/post.rs:411 | частично | нет «Выбранные» и исключений | M | редкое |
| Публикация: срок 6, 12, 24, 48 часов | editor/editor_caption_bar.cpp:417 | – (stories/post.rs:40, :309: всегда 24 ч) | нет | выбор срока | S | платное |
| Публикация: оставить в профиле, запретить пересылку | boxes/send_story_box.cpp:596, :606 | stories/post.rs:479, :482 | есть | – | – | редкое |
| Публикация: сразу в альбомы | boxes/send_story_box.cpp:522 | – | нет | выбор альбомов | S | редкое |
| Публикация от имени канала или группы | boxes/send_story_box.cpp:305, boxes/story_privacy_box.cpp:179 | – (stories/post.rs:281: только себе) | нет | выбор, куда публиковать, и проверка голосов | M | редкое |
| Черновики историй | boxes/story_drafts_box.cpp:168, media/stories/media_stories_post.cpp:119 | – | нет | сохранение и список | M | редкое |
| Ход публикации, повтор, отмена | dialogs/ui/dialogs_stories_content.cpp:326, media/stories/media_stories_post.cpp:2045 | stories/post.rs:300, :325, telegram/td/updates.rs:466 | частично | только уведомления; нет прогресса в ленте, повтора и отмены | S | редкое |
| Объяснение лимитов историй | boxes/premium_story_limits_box.cpp:63, media/stories/media_stories_post.cpp:2025 | stories/post.rs:196 | частично | короткое уведомление вместо окна | S | платное |
| Музыка в истории | media/stories/media_stories_music.cpp:116 | – | нет | показ трека и добавление в сохранённые | M | редкое |
| Список близких друзей | boxes/story_privacy_box.cpp:118, boxes/send_story_box.cpp:450 | settings/account.rs:1408, :1444, stories/post.rs:405 | есть | – | – | редкое |

## Панель эмодзи, стикеров и GIF

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Панель с вкладками «Эмодзи», «Стикеры», «GIF» | chat_helpers/tabbed_selector.cpp:394, :1362 | stickers/panel.rs:276, :387 | есть | – | – | повседневное |
| Появление по наведению с анимацией; закрепление боковой колонкой | chat_helpers/tabbed_panel.cpp:43, :105, chat_helpers/tabbed_section.cpp:26 | stickers/panel.rs:262 | частично | открывается только кликом, без анимации; боковой колонки нет | M | вид |
| Плавная смена вкладок | chat_helpers/tabbed_selector.cpp:922 | – (stickers/panel.rs:305) | нет | сдвиг содержимого | S | вид |
| Вкладка «Маски» | chat_helpers/tabbed_selector.cpp:405 | – | нет | вкладка и наборы масок | S | редкое |
| Эмодзи по категориям с подвалом для перехода | chat_helpers/emoji_list_widget.cpp:502, chat_helpers/stickers_list_footer.cpp:305 | stickers/panel.rs:25, :407, kit/emoji.rs:69 | есть | – | – | повседневное |
| Недавние эмодзи | chat_helpers/emoji_list_widget.cpp:2133, :2147 | stickers/panel_find.rs:41, :171, app/layout.rs:174 | частично | нет «убрать из недавних» и сброса; хранятся только на этом компьютере | S | повседневное |
| Выбор тона кожи | chat_helpers/emoji_list_widget.cpp:81, :194 | – | нет | всплывающий выбор и запоминание | M | повседневное |
| Поиск эмодзи по слову | chat_helpers/emoji_list_widget.cpp:40, ui/controls/tabbed_search.cpp:35 | stickers/panel_find.rs:176, :202 | есть | – | – | повседневное |
| Быстрые группы в поле поиска (настроения) | ui/controls/tabbed_search.cpp:35, chat_helpers/gifs_list_widget.cpp:175 | – | нет | ряд значков-групп | S | вид |
| Кастомные эмодзи в панели: наборы, поиск, добавление | chat_helpers/emoji_list_widget.cpp:540, :2114 | – (stickers/panel.rs:189: только обычные) | нет | наборы, вставка в текст, замок для не-Premium | L | платное |
| Показ кастомных эмодзи в сообщениях и поле ввода | data/stickers/data_custom_emoji.cpp:458, history/view/media/history_view_custom_emoji.cpp:61 | ui/pictures.rs:241, :267, kit/input.rs:759, kit/emoji.rs:166 | есть | – | – | платное |
| Меню эмодзи: копировать, открыть набор | chat_helpers/emoji_list_widget.cpp:2030, :2107, :2113 | – | нет | правая кнопка по эмодзи | S | редкое |
| Управление панелью с клавиатуры | chat_helpers/emoji_list_widget_keyboard.cpp:41 | – | нет | стрелки и Enter | S | редкое |
| Наборы картинок эмодзи (Apple, Google и другие) | chat_helpers/emoji_sets_manager.cpp:542, settings/sections/settings_stickers.cpp:618 | – (kit/emoji.rs:30: один набор) | нет | загрузка и смена набора | M | редкое |
| Подсказки эмодзи после «:» | chat_helpers/emoji_suggestions_widget.cpp:42 | messages/hints.rs:155, :195 | есть | – | – | повседневное |
| Автозамена «:)» на эмодзи и её настройка | settings/sections/settings_stickers.cpp:739 | – | нет | замена и переключатель | S | редкое |
| Крупные эмодзи и их настройка | settings/sections/settings_stickers.cpp:727, history/view/media/history_view_large_emoji.cpp:56 | ui/pictures.rs:315, ui/bubble.rs:206 | частично | нет переключателя | S | вид |
| Анимированный эмодзи в сообщении из одного эмодзи | chat_helpers/stickers_emoji_pack.cpp:132 | telegram/td/content.rs:92, ui/pictures.rs:301 | есть | – | – | вид |
| Эффект по нажатию на анимированный эмодзи | chat_helpers/emoji_interactions.cpp:49, history/view/history_view_emoji_interactions.cpp:83 | messages/taps.rs:130, :150, :228 | есть | – | – | вид |
| Кубик, дартс, слот-машина | history/view/media/history_view_dice.cpp:35, history/view/media/history_view_slot_machine.cpp:74, chat_helpers/stickers_dice_pack.cpp:36 | telegram/td/content.rs:235 | частично | рисуется один стикер состояния; слот-машина не рисуется (content.rs:237) | M | редкое |
| Стикеры: избранные, недавние, наборы подряд | chat_helpers/stickers_list_widget.cpp:3050, :3145 | telegram/td/files.rs:16, stickers/panel.rs:179 | есть | – | – | повседневное |
| Подвал с иконками наборов и кнопкой настроек | chat_helpers/stickers_list_footer.cpp:305, :485, :640 | – (stickers/panel.rs:407: подвал только у эмодзи) | нет | полоса иконок с прокруткой | M | повседневное |
| Популярные наборы в панели с кнопкой «Добавить» | chat_helpers/stickers_list_widget.cpp:314 | – (stickers/sets.rs:148: только в настройках) | нет | раздел в панели | M | редкое |
| Поиск стикеров и наборов | chat_helpers/stickers_list_widget.cpp:79 | stickers/panel_find.rs:334 | есть | – | – | повседневное |
| Стикеры группы в панели | chat_helpers/stickers_list_widget.cpp:3606, :623 | stickers/group_set.rs:64, stickers/panel.rs:167 | есть | – | – | редкое |
| Отправить стикер кликом | chat_helpers/stickers_list_widget.cpp:3103 | stickers/panel.rs:249, ui/composer.rs:26, telegram/td/sending.rs:69 | есть | – | – | повседневное |
| Меню стикера: без звука, отложить | chat_helpers/stickers_list_widget.cpp:3072, :3116 | – (stories/shelf.rs:320: только «Отправить») | нет | пункты отправки | S | редкое |
| Меню стикера: избранное, убрать из недавних, очистить недавние, о наборе | chat_helpers/stickers_list_widget.cpp:3133, :3139, :3145, settings/sections/settings_sticker_packs.cpp:897 | stories/shelf.rs:335, :348, chats/tidy.rs:224, messages/about.rs:464 | частично | нет пункта «Информация о наборе» | S | повседневное |
| Предпросмотр стикера или GIF удержанием | window/window_media_preview.cpp:41, chat_helpers/stickers_list_widget.cpp:320 | – | нет | крупный показ, пока кнопка нажата | M | повседневное |
| Удалить набор из панели | chat_helpers/stickers_list_widget.cpp:2223 | – | нет | крестик у заголовка набора | S | редкое |
| Premium-стикеры: замок и полноэкранный эффект | history/view/media/history_view_sticker.cpp:112, chat_helpers/stickers_list_widget.cpp:10 | – | нет | замок в панели, эффект в ленте | M | платное |
| Подсказка стикеров при вводе одного эмодзи | chat_helpers/field_autocomplete.cpp:166, settings/sections/settings_stickers.cpp:541 | – | нет | запрос стикеров по эмодзи и полоса над полем | M | повседневное |
| GIF: сохранённые сеткой | chat_helpers/gifs_list_widget.cpp:85 | stickers/panel_find.rs:62, :273 | есть | – | – | повседневное |
| GIF: поиск | chat_helpers/gifs_list_widget.cpp:25 | stickers/panel_find.rs:374 | частично | только первая страница найденного | S | повседневное |
| GIF играют в панели | chat_helpers/gifs_list_widget.cpp:47 | stickers/panel_find.rs:100 | есть | – | – | вид |
| GIF: сохранить из чата, удалить из сохранённых | chat_helpers/gifs_list_widget.cpp:387, history/view/history_view_context_menu.cpp:454 | ui/message_menu.rs:217, stickers/panel_find.rs:313, stories/shelf.rs:331, :372 | есть | – | – | повседневное |
| GIF: с подписью, без звука, отложить | chat_helpers/gifs_list_widget.cpp:421, boxes/send_gif_with_caption_box.cpp:71 | – | нет | окно подписи и пункты отправки | S | редкое |

## Наборы стикеров, статус, эффекты, отрисовка

| Функция | Эталон | Rustgram | Статус | Чего не хватает | Объём | Группа |
|---|---|---|---|---|---|---|
| Окно набора: все стикеры, добавить или удалить набор | boxes/sticker_set_box.cpp:689, :1020, :1052 | people/strangers.rs:277, :313, :337 | есть | – | – | повседневное |
| Отправить стикер из окна набора | boxes/sticker_set_box.cpp:587 | people/strangers.rs:368 | есть | – | – | повседневное |
| Предпросмотр стикера в окне набора удержанием | boxes/sticker_set_box.cpp:484 | – | нет | крупный показ | S | вид |
| Поделиться набором, скопировать ссылку | boxes/sticker_set_box.cpp:1087, :1091 | – | нет | пункты меню окна | S | редкое |
| Открыть набор по ссылке | boxes/sticker_set_box.cpp:689 | telegram/deep.rs:49 | есть | – | – | редкое |
| Наборы кастомных эмодзи: окно, добавление, список в настройках | boxes/sticker_set_box.cpp:1017, :1005, settings/sections/settings_stickers.cpp:640 | – (stickers/sets.rs:143: только обычные стикеры) | нет | тип CustomEmoji во всех списках | M | платное |
| Настройки: мои наборы и их порядок | boxes/stickers_box.cpp:417, :725, settings/sections/settings_stickers.cpp:583 | stickers/sets.rs:313, :260 | частично | порядок меняется пунктами «Выше» и «Ниже», а не перетаскиванием | S | вид |
| Настройки: популярные наборы | boxes/stickers_box.cpp:757, settings/sections/settings_stickers.cpp:601 | stickers/sets.rs:148 | частично | первые 100 без подгрузки | S | редкое |
| Настройки: архив наборов | boxes/stickers_box.cpp:764, :569 | stickers/sets.rs:154, :283 | частично | первые 100 без подгрузки | S | редкое |
| Удалить набор или отправить в архив | boxes/sticker_set_box.cpp:1101, :937 | stickers/sets.rs:283, :469 | есть | – | – | редкое |
| Набор стикеров группы (выбирает админ) | boxes/stickers_box.cpp:591, :1277 | stickers/group_set.rs:29, :50 | есть | – | – | редкое |
| Набор эмодзи группы | boxes/stickers_box.cpp:590, :1276 | – | нет | выбор набора эмодзи | S | платное |
| Наборы масок в настройках | boxes/stickers_box.cpp:750 | – | нет | вкладка | S | редкое |
| Создать свой набор из картинок | boxes/sticker_pack_creator_box.cpp:622, :706, boxes/sticker_creator_box.cpp:429 | stickers/sticker_maker.rs:99, :158, :195 | частично | только неподвижные картинки; нет редактора стикера, видео-стикеров и наборов эмодзи | M | редкое |
| Свой набор: добавить и удалить стикер, переименовать, удалить набор | boxes/sticker_set_box.cpp:2684, :1862, :326, :958 | stickers/sticker_maker.rs:205, :233, messages/taps.rs:187, :196, stickers/sets.rs:439 | есть | – | – | редкое |
| Свой набор: порядок стикеров, обложка | boxes/sticker_set_box.cpp:899, :888 | – | нет | перестановка и выбор обложки | S | редкое |
| Избранные стикеры из меню сообщения | api/api_toggling_media.cpp:50 | messages/about.rs:116, :464 | есть | – | – | повседневное |
| Настройка «зацикливать анимированные стикеры» | settings/sections/settings_stickers.cpp:557 | – | нет | переключатель и одноразовый проигрыш | S | вид |
| Настройка «динамический порядок наборов» | settings/sections/settings_stickers.cpp:570 | – | нет | переключатель | S | редкое |
| Эмодзи-статус: выбор | info/profile/info_profile_emoji_status_panel.cpp:74, menu/menu_emoji_status.cpp:40 | people/status.rs:72, :125 | частично | до 72 предложенных Telegram; нет поиска и выбора из своих наборов | M | платное |
| Эмодзи-статус на время | info/profile/info_profile_emoji_status_panel.cpp:40, chat_helpers/emoji_list_widget.cpp:2176 | – (people/status.rs:115: срок всегда 0) | нет | меню срока | S | платное |
| Статус после имён | info/profile/info_profile_badge.cpp:37 | kit/badges.rs:37 | есть | – | – | платное |
| Эффекты сообщений: показ и повтор по значку | history/history_item.cpp:1025, chat_helpers/stickers_emoji_pack.cpp:132 | messages/effects.rs:94, :179 | есть | – | – | вид |
| Эффекты: выбор при отправке | menu/menu_send.cpp:89 | messages/effects.rs:119 | есть | – | – | редкое |
| Отрисовка TGS (Lottie) | chat_helpers/stickers_lottie.cpp:105; сам движок в подмодуле lib_lottie (не скачан) | media/motion.rs:59 | есть | – | – | вид |
| Кэш кадров анимаций на диске | в подмодуле lib_lottie (не скачан); по памяти: lottie_cache.cpp | – (media/motion.rs:4: кадр за раз, без кэша) | нет | кэш готовых кадров | M | вид |
| Видео-стикеры WEBM с прозрачностью | media/clip/media_clip_reader.cpp:205, history/view/media/history_view_sticker_player.cpp | media/motion.rs:248, :309 | есть | – | – | вид |
| Анимации вне экрана останавливаются | history/view/media/history_view_sticker.cpp:313 | media/motion.rs:28, :572 | есть | – | – | вид |

## Сомнения

- «Учёт прослушивания музыки» поставлен «не применимо»: в схеме tdlib-rs 1.4.0 (tl/api.tl) поиск по «listen» отдельного метода не дал, есть только openMessageContent. Что именно шлёт эталон в media_player_listen_tracker.cpp, я не разбирал.
- «Кольцо историй на аватарах»: по коду видно, что кольцо только рисуется (ui/chat_list.rs:362), а клик по строке открывает чат. Отдельного нажатия на аватар я не нашёл, но обработчики внутри `dialog_row` не читал построчно.
- «GIF во весь экран»: не уверен, что эталон открывает GIF в просмотре при включённом автопроигрывании; поведение по клику в history_view_gif.cpp не разбирал. В Rustgram GIF в просмотр не попадают точно (media/viewer.rs:56).
- «Одноразовые голосовые и кружки» поставлены «частично» по косвенным признакам: отдельной обработки `self_destruct_type` для голосовых в коде нет, значит они играют как обычные, а TDLib потом заменяет сообщение на «исчезло». На живом аккаунте не проверено.
- «Набор форматов видео и звука»: в эталоне ссылка дана на файл без строки (media/streaming/media_streaming_file.cpp), потому что ffmpeg подключается через ThirdParty (не скачан). Какие именно файлы не играют в Rustgram, зависит от кодеков конкретной Windows.
- «Потоковое воспроизведение»: вывод сделан по telegram/td/files.rs:103 (download_file без смещения, ожидание is_downloading_completed). Возможно, Media Foundation смог бы читать недокачанный файл, но код этого не делает.
- «Расшифровка голосовых» отнесена к «платному»: без Premium Telegram даёт несколько расшифровок в неделю (media/speech.rs:2).
- «Кэш кадров анимаций»: в эталоне это подмодуль lib_lottie, имя файла названо по памяти.
- «Текст по мере записи» (history_view_voice_live_text.cpp): функция новая, я не проверял, включена ли она в сборке для Windows и не скрыта ли за опцией.
- «Настройки: архив наборов» и «популярные наборы» помечены «частично» из-за предела в 100 строк (stickers/sets.rs:21); для большинства людей этого хватит.
- Размер «L» у «Набора форматов» условный: это встраивание своего декодера (ffmpeg), а не доработка существующего кода.
- Строки редактора перечислены по частям, но все они требуют первой строки (самого редактора, L); объёмы M и S у остальных даны «поверх» готового редактора.
- Пример без сети (`--demo`, ui/demo.rs) проверен поиском: историй, стикеров и GIF, которых нет в основном коде, он не добавляет; функций, нарисованных только там, в этой области не нашёл.
