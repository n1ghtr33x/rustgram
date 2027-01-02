# Клавиши и мышь

> Строки, зависевшие от lib_ui, сверены с подмодулем (коммит 606f5420) 2026-12-26.

Эталон: Telegram Desktop, коммит ee5819bf (пути от `Telegram/SourceFiles`). Rustgram: worktree parity-dd0b88 (пути от `src`). Ничего не запускалось: все выводы сделаны по исходникам. Группа приоритета у всех строк: «вид».

Сокращения: пути вида `lib_ui/ui/…` ведут в подмодуль `Telegram/lib_ui` (коммит 606f5420), считаются от `Telegram`. «Qt `QTextEdit`» значит, что сочетание стандартное для Qt: lib_ui его не переопределяет, а исходников Qt в копии эталона нет. Пометка «не скачан» осталась только у того, что живёт в `lib_base` и `lib_spellcheck`. Строки языкового файла указаны как `../Resources/langs/lang.strings:N`.

## Как Rustgram получает клавиши и что с русской раскладкой (вывод со ссылками)

> **Проверено измерением (главная сессия, 2026-12-26).** Вызов `MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, раскладка)` для установленной русской раскладки `0419` вернул: `VK_F` → `F`, `VK_L` → `L`, `VK_B` → `B`, `VK_Z` → `Z`, `VK_1` → `1`, а `VK_OEM_PERIOD` → `ю`. Вывод раздела подтверждён: буквенные и цифровые сочетания в русской раскладке работают, ветка `"а"` в `ui/frame.rs:255` никогда не срабатывает, а сочетания со знаками препинания (`Ctrl+Shift+.`, в эталоне ещё `Ctrl+]`, `Ctrl+[`, `Ctrl+,`, `Ctrl+=`, `Ctrl+-`, `Ctrl+/`) надо привязывать по месту клавиши, а не по знаку. В самой программе нажатия не проверялись.

**Путь нажатия.** GPUI перехватывает `WM_KEYDOWN` и `WM_SYSKEYDOWN` ещё в цикле сообщений (`gpui_platform_windows-0.3.0/src/platform.rs:1211-1218`) и зовёт `handle_keydown_msg` (`events.rs:430`), тот строит `Keystroke` в `parse_normal_key` (`events.rs:1644-1663`):

- именованные клавиши берутся из таблицы `parse_immutable` (`events.rs:1593-1642`): `space`, `enter`, `tab`, стрелки, `home`, `end`, `pageup`, `pagedown`, `escape`, `insert`, `delete`, `back`, `forward`, `f1`…`f24`. От раскладки они не зависят;
- остальные идут в `get_keystroke_key` (`keyboard.rs:148-160`) → `get_key_from_vkey` (`keyboard.rs:162-173`): `MapVirtualKeyW(vkey, MAPVK_VK_TO_CHAR)` и затем `to_ascii_lowercase()`;
- при зажатом Shift для цифр и знаков препинания (`need_to_convert_to_shifted_key`, `keyboard.rs:175-203`) ключом становится символ со Shift в текущей раскладке (`get_shifted_key`, `keyboard.rs:205-207`), а флаг Shift снимается (`keyboard.rs:153-157`);
- `key_char` (что напечаталось бы) считается отдельно через `ToUnicode` (`events.rs:1666-1740`); при зажатом Ctrl печатного символа нет, поэтому `key_char = None`.

**Сопоставление.** Привязки `KeyBinding` сравнивают `modifiers` и `key` (`gpui-0.3.0/src/platform/keystroke.rs:82-112`); на Windows дополнительно совпадает привязка без модификаторов, если её `key` равен `key_char`. Сначала выполняются действия по привязкам (`gpui-0.3.0/src/window.rs:7176-7190`), и только если никто не обработал, вызываются слушатели `on_key_down` (`window.rs:7262`).

**Русская раскладка.** Виртуальные коды букв (`VK_A`…`VK_Z`) в русской раскладке те же, что в английской: клавиша с русской «а» даёт `VK_F`. Для этих кодов `MapVirtualKeyW(…, MAPVK_VK_TO_CHAR)` возвращает латинскую заглавную букву независимо от раскладки (поведение WinAPI, по памяти; в исходниках gpui это видно косвенно: результат приводят к нижнему регистру через `to_ascii_lowercase`, `keyboard.rs:172`, а буквы не входят в список зависящих от раскладки клавиш `CANDIDATE_VKEYS`, `keyboard.rs:290-315`). Вывод: **`keystroke.key` для букв равен латинской букве клавиши («f» для клавиши «а»), а не букве раскладки**. Поэтому:

- все сочетания Rustgram с буквами (`Ctrl+L`, `Ctrl+F`, `Ctrl+B/I/U/K/A/C/V/X`, `Ctrl+Shift+X/M/P/N/K`, `F` в просмотре) в русской раскладке должны работать;
- явная проверка русской буквы есть только в одном месте: `ui/frame.rs:255` (`matches!(key, "f" или "а")`, буква строчная кириллическая U+0430). По разбору выше ветка «а» не нужна и вреда не несёт; если бы gpui отдавал букву раскладки, остальные буквенные сочетания (`app/keys.rs:28`, все привязки `kit/input.rs:46-63`, `media/viewer.rs:224`) в русской раскладке не работали бы, потому что там русских букв нет;
- от раскладки зависят знаки препинания: клавиша «.» (`VK_OEM_PERIOD`) в русской раскладке даёт «ю», со Shift «Ю». Привязки цитаты `ctrl-shift-.` и `ctrl->` (`kit/input.rs:61-62`) в русской раскладке не совпадут: это единственное сочетание Rustgram, которое в ней не работает;
- цифры без Shift в русской раскладке те же (`Ctrl+0`…`Ctrl+9` работают).

**Где Rustgram обрабатывает клавиши (полный список, поиск по `on_key_down`, `capture_key_down`, `KeyDownEvent`, `keystroke`, `KeyBinding`, `actions!`):**

1. корень окна `ui/frame.rs:244-322`: по порядку истории (`stories/story.rs:377-397`), просмотр медиа (`media/viewer.rs:211-229`), клавиши чатов (`app/keys.rs:18-64`), `Ctrl+F`, цепочка `Esc`;
2. поле ввода `kit/input.rs:35-70` (привязки в контексте `TextInput` плюс общий `ctrl-c`) и действия `kit/input.rs:787-859`;
3. подсказки над полем `ui/conversation.rs:499-518`;
4. окошки-вопросы `kit/boxes.rs:1022-1028` (Enter);
5. окно уведомления `app/notify.rs:913-917` (Esc).

Других мест нет. В `src` нет `on_key_up`, нет обработки средней кнопки и боковых кнопок мыши (`MouseButton::Middle`, `MouseButton::Navigate`), прокрутка колесом обрабатывается вручную только в двух местах (`media/viewer.rs:385`, `settings/account.rs:1177`). Файла пользовательских сочетаний и раздела настроек для них нет.

## Клавиши

### Общие: окно и приложение

| Сочетание | Действие | Контекст | Эталон | Rustgram | Статус | Русская раскладка в Rustgram | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|---|
| Ctrl+W, Ctrl+F4 | Закрыть окно (в трей) | везде | core/shortcuts.cpp:562-563; core/application.cpp:2254 | app/keys.rs:299 (сочетания), 942 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| Ctrl+M | Свернуть окно | везде | core/shortcuts.cpp:565; core/application.cpp:2251 | app/keys.rs:976 | есть | работает | – | – |
| Ctrl+Q | Выйти из программы | везде | core/shortcuts.cpp:566; core/application.cpp:2239 | app/keys.rs:967 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| Ctrl+L | Заблокировать код-паролем | везде | core/shortcuts.cpp:564; core/application.cpp:2243-2249 | app/keys.rs:972 (и при открытом просмотре медиа) | есть | работает (проверено в латинской и русской раскладке) | – | – |
| Ctrl+Shift+T | Открыть заново закрытое окно | везде | core/shortcuts.cpp:567; core/application.cpp:2257 | app/keys.rs:1051; app/rooms.rs:729 | есть | работает | – | – |
| Ctrl+Shift+W | Закрыть остальные окна | везде | core/shortcuts.cpp:568; core/application.cpp:2260 | app/keys.rs:1051; app/rooms.rs:708 | есть | работает | – | – |
| Alt+F4 | Закрыть окно средствами системы | везде | Windows (системная команда SC_CLOSE); lib_ui её не перехватывает: lib_ui/ui/platform/win/ui_window_win.cpp:606-613 разбирает только SC_MAXIMIZE и SC_RESTORE | необработанный WM_SYSKEYDOWN уходит в DefWindowProc: gpui_platform_windows-0.3.0/src/platform.rs:1211-1218, 1257; ui/frame.rs:243 его не перехватывает | есть | работает (не буква) | | – |
| Shift+? | Окно «Сочетания клавиш и жесты» со всем списком | главное окно, фокус не в поле | boxes/keys_legend.cpp:722-757 (вызов), 162-430 (содержимое); core/application.cpp:756 | ui/frame.rs:264; app/legend.rs:242 | есть | работает по знаку «?», как в эталоне: в русской раскладке это Shift+7 (проверено) | – | – |
| Esc | Закрыть верхний слой: меню, окошко, настройки, просмотр | везде | lib_ui/ui/layers/layer_widget.cpp:425-429 (стек слоёв), lib_ui/ui/layers/box_layer_widget.cpp:514-520 (окошко), lib_ui/ui/widgets/popup_menu.cpp:689-691 (меню); media/view/media_view_overlay_widget.cpp:7894 | ui/frame.rs:260-310 | есть | работает (не буква) | | – |
| Tab, Shift+Tab | Переход фокуса между полями и кнопками | окошки, вход, настройки | lib_ui/ui/widgets/fields/input_field.cpp:4677-4690 (из поля: `focusNextPrevChild`, с Ctrl или Alt клавиша не обрабатывается); у слоя свой обход: lib_ui/ui/layers/layer_widget.cpp:417-419; сама цепочка фокуса в Qt | kit/boxes.rs:317 (окошки); ui/frame.rs:511 (вход, настройки); ui/widgets.rs:58-83 | есть | работает (не буква) | – | – |
| Клавиша «Назад» (Qt::Key_Back) | Шаг назад | чат, профиль, вход | history/history_widget.cpp:9930; info/info_wrap_widget.cpp:1155; intro/intro_widget.cpp:877 | app/keys.rs:349; ui/frame.rs:454 | есть | работает (не буква) | – | – |
| Медиаклавиши Play, Pause, Play/Pause, Stop, Prev, Next | Управление плеером музыки и голосовых | пока плеер активен | core/shortcuts.cpp:570-575, 1072; media/player/media_player_instance.cpp:1537-1560; mainwidget.cpp:1054 | app/keys.rs:1148; media/playback.rs:234 | частично | — | команды плеера есть и доступны своим сочетаниям (пуск, пауза, стоп, предыдущий и следующий трек); медиаклавиши gpui не отдаёт (нет VK_MEDIA_* в events.rs:1593-1642): нужен свой перехват | M |
| Системная панель управления медиа Windows (SMTC) | Кнопки гарнитуры и оверлей громкости: пауза, следующий, перемотка | пока играет музыка или видео | media/system_media_controls_manager.cpp:422-490 | media/system_media.rs:101, 113, 145; app/keys.rs:1169 | есть | системные клавиши; перемотки в панели нет и в эталоне на Windows | – | – |
| Клавиша полноэкранного режима окна | Развернуть активное окно на весь экран | везде | core/application.cpp:751-753; сама проверка в lib_base (не скачан), по памяти действует только на macOS | — | не применимо | — | по памяти на Windows эталон такой клавиши не имеет | – |
| Автоповтор при удержании | Повторяются только переходы по чатам и трекам | везде | core/shortcuts.cpp:45-52, 776-779 | app/keys.rs:235, 942 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| Одно сочетание на несколько команд, выбор по фокусу | Ctrl+R: «прочитано» в списке, «запись голоса» в чате | везде | core/shortcuts.cpp:857-864 (приоритеты), 621, 626 | app/keys.rs:255, 942, 1084-1096 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| Файл shortcuts-custom.json | Свои сочетания: переназначение, удаление, несколько на команду | при запуске | core/shortcuts.cpp:246-248, 485-557, 683-757 | app/keys.rs:574-609, 764, 794 (текстовый файл shortcuts-custom.txt рядом с layout.txt) | есть | работает | – | – |
| Файл shortcuts-default.json | Справочный список сочетаний по умолчанию | при запуске | core/shortcuts.cpp:242-244, 633-681 | app/keys.rs:613, 794 (shortcuts-default.txt) | есть | работает | – | – |
| Настройки → «Сочетания клавиш»: список команд | Все команды с текущими сочетаниями | настройки | settings/sections/settings_shortcuts.cpp:63-137, 845 | settings/window/shortcuts.rs:180; settings/window/main_page.rs:207 | есть | — | – | – |
| Запись сочетания в настройках | Клик по команде, нажать новое; «Add another»; Backspace или Delete удаляет; Esc отменяет | настройки | settings/sections/settings_shortcuts.cpp:295, 418-440, 523-559 | settings/window/shortcuts.rs:36-90, 138 (строже эталона: клавиша с одним Shift не принимается, нужен Ctrl или Alt) | есть | записывается место клавиши, раскладка не важна (проверено в русской) | – | – |
| Сброс всех сочетаний | «Reset to default» с подтверждением | настройки | settings/sections/settings_shortcuts.cpp:576-593; core/shortcuts.cpp:1106-1108 | settings/window/shortcuts.rs:93, 190 | есть | — | – | – |
| Команды «Аккаунт 1…6» (без сочетания по умолчанию) | Переключить аккаунт по номеру | везде | core/shortcuts.h:48-53; window/window_session_controller.cpp:2227-2245 | app/keys.rs:1036 (без сочетания по умолчанию, назначается в настройках) | есть | работает | – | – |
| Набор слова в настройках | debugmode, viewlogs, testmode, folders и др. | главная страница настроек | settings/settings_codes.cpp:76-268; settings/sections/settings_main.cpp:718-721 | — | нет | — | скрытые служебные команды | M |
| F5, Ctrl+Delete, Ctrl+Insert, Ctrl+Shift+X, Ctrl+Shift+C | Команды режима поддержки | аккаунт поддержки Telegram | core/shortcuts.cpp:589-593, 1076 | — | не применимо | — | режим только для сотрудников поддержки | – |
| Ctrl+F11, Ctrl+F12; F7-F6-F7-F8 | Замедление анимаций; проверка языков | отладочная сборка | mainwindow.cpp:55-58, 668-680 | — | не применимо | — | только отладка эталона (у Rustgram своя переменная RUSTGRAM_SLOW) | – |
| Режим экранного диктора: ↑ ↓ PgUp PgDn Home End, Shift+↑/↓, Ctrl+Space, Space | Обход сообщений и папок с озвучиванием | история, папки | history/history_inner_widget.cpp:4311-4480; window/window_filters_menu.cpp:717-720 | — | нет | — | доступность для экранного диктора целиком | L |

### Список чатов

| Сочетание | Действие | Контекст | Эталон | Rustgram | Статус | Русская раскладка в Rustgram | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|---|
| Alt+↓, Ctrl+PgDn | Следующий чат | главное окно | core/shortcuts.cpp:581-582; dialogs/dialogs_inner_widget.cpp:6944-6952 | app/keys.rs:299, 1276 (у края списка остаётся на месте) | есть | работает (проверено в латинской и русской раскладке) | – | – |
| Alt+↑, Ctrl+PgUp | Предыдущий чат | главное окно | core/shortcuts.cpp:583-584; dialogs/dialogs_inner_widget.cpp:6941-6943 | app/keys.rs:299, 1276 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| Ctrl+Alt+Home, Ctrl+Alt+End | Первый и последний чат | главное окно | core/shortcuts.cpp:586-587; dialogs/dialogs_inner_widget.cpp:6954-6959 | app/keys.rs:1283 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| Ctrl+Tab, Ctrl+Shift+Tab (Ctrl удерживается) | Быстрый переключатель: сетка недавних чатов, отпускание Ctrl открывает выбранный | главное окно | core/shortcuts.cpp:990-1070; window/window_chat_switch_process.cpp:243-282; boxes/keys_legend.cpp:251-252 | app/switcher.rs:141, 195, 246 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| В переключателе: ← → ↑ ↓, Enter, Esc, Ctrl+Q | Перемещение, выбор, отмена, убрать чат из недавних | переключатель чатов | window/window_chat_switch_process.cpp:246-281; core/shortcuts.cpp:32-38 | app/switcher.rs:222 | есть | работает (не буквы; Ctrl+Q по месту клавиши) | – | – |
| Ctrl+Tab, Ctrl+Shift+Tab | Следующая и предыдущая папка | окно «Переслать» и «Поделиться» | ui/widgets/chat_filters_tabs_strip.cpp:601-619; boxes/share_box.cpp:477 | messages/passing.rs:497 | есть | работает (не буква) | – | – |
| Ctrl+0 | «Избранное» | главное окно | core/shortcuts.cpp:615; dialogs/dialogs_inner_widget.cpp:6960-6966 | app/keys.rs:49-50 | есть | работает (цифра) | | – |
| Ctrl+1…Ctrl+8 | Закреплённый чат по номеру | главное окно, когда сочетание не занято папками | core/shortcuts.cpp:595-602; dialogs/dialogs_inner_widget.cpp:7008-7037 | app/keys.rs:1032, 1243 (когда папок нет) | есть | работает (проверено в латинской и русской раскладке) | – | – |
| Ctrl+1, Ctrl+2…Ctrl+7 | «Все чаты» и папки 1–6 | главное окно, есть папки | core/shortcuts.cpp:604-610; dialogs/dialogs_inner_widget.cpp:6976-7005 | app/keys.rs:51-59 | есть | работает (цифра) | | – |
| Ctrl+8 | Последняя папка | главное окно | core/shortcuts.h:101-110; dialogs/dialogs_inner_widget.cpp:6988-6990 | app/keys.rs:1254 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| Ctrl+9 | Архив | главное окно | core/shortcuts.cpp:617; dialogs/dialogs_inner_widget.cpp:6967-6979 | app/keys.rs:1052 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| Ctrl+Shift+↓, Ctrl+Shift+↑ | Следующая и предыдущая папка | главное окно | core/shortcuts.cpp:612-613; dialogs/dialogs_inner_widget.cpp:7039-7047 | app/keys.rs:1263 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| Ctrl+J | Список контактов | главное окно | core/shortcuts.cpp:618; dialogs/dialogs_inner_widget.cpp:7078-7081 | app/keys.rs:1058 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| Ctrl+R | Отметить выделенный чат прочитанным | фокус в списке чатов | core/shortcuts.cpp:621; dialogs/dialogs_inner_widget.cpp:7049-7058 | app/keys.rs:1091; ui/chat_list.rs:67 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| `Ctrl+\` | Меню чата (выделенного в списке или открытого) | список, чат, профиль | core/shortcuts.cpp:623; dialogs/dialogs_widget.cpp:1851-1857; history/history_widget.cpp:2913-2917; info/info_wrap_widget.cpp:652 | app/keys.rs:1105 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| Ctrl+] | Быстрый предпросмотр чата | фокус в списке | core/shortcuts.cpp:624; dialogs/dialogs_widget.cpp:1882-1889 | app/keys.rs:1138; ui/preview.rs:88 | есть | написано; само сочетание не нажималось: в скрытом окне нет клавиш-модификаторов | – | – |
| Команда «Archive chat» (без сочетания по умолчанию) | Отправить выделенный чат в архив или вернуть | фокус в списке | dialogs/dialogs_inner_widget.cpp:7060-7076; settings/sections/settings_shortcuts.cpp:108 | app/keys.rs:1097 (без сочетания по умолчанию, назначается в настройках) | есть | работает | – | – |
| ↑, ↓ | Двигать выделение по строкам списка | фокус в списке или в поиске | dialogs/dialogs_inner_widget.cpp:7334-7337 | ui/chat_list.rs:67, 888 | есть | работает (не буква) | – | – |
| PgUp, PgDn | Выделение на страницу | фокус в списке | dialogs/dialogs_inner_widget.cpp:7338-7341 | ui/chat_list.rs:67 | есть | работает (не буква) | – | – |
| Home, End | К первой и последней строке | фокус в списке | dialogs/dialogs_inner_widget.cpp:7342-7353 | ui/chat_list.rs:67 | есть | работает (не буква) | – | – |
| Enter | Открыть выделенный чат или первый результат поиска | список, поле поиска | dialogs/dialogs_inner_widget.cpp:7372-7374; dialogs/dialogs_widget.cpp:4984-4985 | ui/chat_list.rs:86 | есть | работает (не буква) | – | – |
| Shift+Space; Space в режиме выбора | Выбрать чат (несколько чатов сразу) | список чатов | dialogs/dialogs_widget.cpp:1822-1830; dialogs/dialogs_inner_widget.cpp:7314-7317; boxes/keys_legend.cpp:239-240 | app/keys.rs:1204; chats/choose.rs:220 | есть | пробел в режиме выбора проверен; Shift+Space не нажималось: в скрытом окне нет клавиш-модификаторов | – | – |
| Любой печатный символ | Фокус уходит в поле поиска, символ вводится туда | фокус в списке | dialogs/dialogs_widget.cpp:4999-5010, 5056-5066 | ui/frame.rs:469 | есть | работает: вводится знак текущей раскладки (проверено) | – | – |
| Ctrl+V | Вставить текст из буфера в поиск | фокус в списке | dialogs/dialogs_widget.cpp:5067-5079 | ui/frame.rs:493; app/keys.rs:670 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| Esc | Сбросить поиск, выйти из темы-форума и архива | список чатов | dialogs/dialogs_widget.cpp:4969-4970 | ui/frame.rs:356-452 | есть | работает (не буква) | – | – |
| Backspace или Tab в пустом поле поиска | Закрыть поиск | поле поиска | dialogs/dialogs_widget.cpp:4978-4983 | ui/chat_list.rs:99 | есть | работает (не буква) | – | – |
| Ctrl+F без открытого чата | Фокус в поле поиска по чатам | главное окно | core/shortcuts.cpp:577; dialogs/dialogs_widget.cpp:1859-1880 | app/keys.rs:1020 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| ↑ ↓ ← → | Перемещение по подсказкам поиска: недавние, частые контакты | открыт пустой поиск | dialogs/dialogs_widget.cpp:4986-4991; dialogs/ui/dialogs_suggestions.cpp:2156-2254; dialogs/ui/top_peers_strip.cpp:548-585 | chats/recent.rs:221; ui/chat_list.rs | есть | работает (не буква) | – | – |
| PgUp, PgDn | Подсказки поиска на страницу | открыт пустой поиск | dialogs/dialogs_widget.cpp:4992-4997 | app/keys.rs:1314; ui/chat_list.rs:96, :108 | есть | работает (не буква) | – | – |

### История сообщений (открытый чат)

| Сочетание | Действие | Контекст | Эталон | Rustgram | Статус | Русская раскладка в Rustgram | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|---|
| Ctrl+F | Поиск в открытом чате | чат | core/shortcuts.cpp:577; history/history_widget.cpp:2909-2912 | ui/frame.rs:254-258; search/finder.rs:126-135 | есть | работает (буква по VK латинская; ветка «а» лишняя) | | – |
| Клавиши Search и Find | Поиск | чат | core/shortcuts.cpp:578-579 | — | невозможно | — | GPUI 0.3.0 таких клавиш не отдаёт: `VK_BROWSER_SEARCH` нет в таблице `parse_immutable` (gpui_platform_windows-0.3.0/src/events.rs:1593-1642), знака у них нет, поэтому `get_key_from_vkey` (keyboard.rs:162-173) возвращает `None`, и нажатие теряется; своего перехвата сообщений главного окна в программе нет | – |
| Ctrl+F | Поиск в журнале действий, в закреплённых, в профиле (участники, медиа) | разделы | history/admin_log/history_admin_log_section.cpp:541; history/view/history_view_pinned_section.cpp:359; info/info_wrap_widget.cpp:281 | app/keys.rs:1473; search/finder.rs:233; people/media.rs:254 | есть | работает (не буква) | профиль своего фокуса не имеет: клавиша относится к нему, когда он закрывает чат или мышь над ним; если искать там нечего, открывается поиск по чату | – |
| Esc | По очереди: закрыть поиск, снять выбор сообщений, отменить inline-бота, отменить правку (с вопросом, если текст изменён), убрать пересылку, закрыть подсказки, убрать ответ, спросить про отмену записи, выйти из чата | чат | history/history_widget.cpp:11750-11796 | ui/frame.rs:356-452 (вопрос при отмене изменённой правки: 413) | есть | работает (не буква) | – | – |
| PgUp, PgDn | Прокрутка истории на страницу | чат, в том числе из поля ввода | history/history_widget.cpp:9932-9935; history/view/controls/history_view_compose_controls.cpp:3361-3366 | app/keys.rs:1226 | есть | работает (не буква) | – | – |
| ↑, ↓ | Прокрутка истории на строку | чат, поле непустое или фокус на истории | history/history_widget.cpp:9936-9945 | app/keys.rs:1226 (пока фокус не в поле) | есть | работает (не буква) | – | – |
| ↑ в пустом поле | Править своё последнее сообщение | поле ввода | history/history_widget.cpp:9938-9962; history/view/controls/history_view_compose_controls.cpp:3352-3359; boxes/keys_legend.cpp:376-377 | app/keys.rs:1216; telegram/td/loading.rs:365 | есть | работает (не буква) | – | – |
| Ctrl+↑, Ctrl+↓ | Ответить на предыдущее или следующее сообщение | чат | history/history_widget.cpp:9965-9974, 7288-7300; boxes/keys_legend.cpp:380-385 | app/keys.rs:47-48, 75-122 | есть | работает (не буква) | | – |
| Ctrl+O | Прикрепить файл | чат, поле ввода | history/history_widget.cpp:9987-9989; history/view/controls/history_view_compose_controls.cpp:3344-3351; boxes/keys_legend.cpp:388-389 | app/keys.rs:349, 1132 | есть | работает | – | – |
| Enter (поле недоступно) | Нажать «Запустить» у бота | чат с ботом | history/history_widget.cpp:9975-9978 | app/keys.rs:1351 | есть | работает (не буква) | – | – |
| Печатный символ при фокусе на истории | Фокус переходит в поле ввода, символ вводится | чат | history/history_widget.cpp:2887-2897; history/history_inner_widget.cpp:4521-4523 | ui/frame.rs:469 | есть | работает: вводится знак текущей раскладки (проверено) | – | – |
| Ctrl+C | Копировать выделенный текст или выбранные сообщения | чат | history/history_inner_widget.cpp:4486-4488 | ui/frame.rs:304-317 | есть | работает | – | – |
| Ctrl+Shift+C | Копировать вместе с текстом, распознанным на картинках | чат | history/history_inner_widget.cpp:4489-4491; history/view/history_view_copy_selection.cpp:361-370 | — | нет | — | распознавание текста на изображениях | L |
| Delete, Backspace | Удалить выбранные сообщения (с подтверждением) | чат, есть выбор | history/history_inner_widget.cpp:4498-4503 | app/keys.rs:1198 | есть | работает (не буква) | – | – |
| Shift+← / →, Shift+Home / End | Расширить выделение текста в сообщении | чат, есть выделение | history/history_inner_widget.cpp:4504-4520; history/view/history_view_keyboard_text_selection.cpp:17-67; boxes/keys_legend.cpp:359-360 | app/keys.rs:1486; messages/rich.rs:198 | есть | работает (не буква) | – | – |
| Ctrl+Space | Меню подсвеченного сообщения | чат | core/shortcuts.cpp:620; history/view/history_view_context_menu.cpp:1837-1839; history/view/history_view_list_widget.cpp:4588-4590 | ui/message_menu.rs:106 | есть | работает (не буква) | – | – |
| Ctrl+R | Начать запись голосового с фиксацией | фокус в чате | core/shortcuts.cpp:626; history/history_widget.cpp:2961-2979 | app/keys.rs:1084; media/record_bar.rs:440 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| Ctrl+S | Отложить набранное сообщение и вернуть его | чат | core/shortcuts.cpp:628; history/history_widget.cpp:2954-2960; boxes/send_files_box.cpp:1002 | app/keys.rs:1630, app/keys.rs:1649; кнопка: messages/history.rs:944 | есть | работает (проверено в латинской и русской раскладке) | у кнопки нет меню по правой кнопке (удалить, отправить не доставая) и анимации стрелки | – |
| Команда «Scheduled messages» (без сочетания) | Открыть отложенные | чат | history/history_widget.cpp:2918-2925 | app/keys.rs:1059 (без сочетания по умолчанию) | есть | работает | – | – |
| Команды «Just send», «Silent send», «Schedule» (без сочетаний) | Отправить, без звука, позже | поле ввода | menu/menu_send.cpp:946-975 | app/keys.rs:1066-1078 (без сочетаний по умолчанию) | есть | работает | – | – |
| Команда «Toggle link preview» (без сочетания) | Включить или убрать превью ссылки | поле ввода | history/history_widget.cpp:2939-2953 | app/keys.rs:1079; messages/link_bar.rs:82 (без сочетания по умолчанию) | есть | работает | – | – |
| Команда «Record Round Message» (без сочетания) | Запись кружка | чат | history/history_widget.cpp:2965-2979 | app/keys.rs:1084; media/record_bar.rs:440 | есть | работает (проверено своим сочетанием) | – | – |
| Команда «Recent Actions» (без сочетания) | Журнал действий группы | чат, админ | history/history_widget.cpp:2981-2987 | app/keys.rs:1119 (без сочетания по умолчанию) | есть | работает | – | – |
| Команды «Apply AI style», «Open article editor» (без сочетаний) | ИИ-правка текста, редактор статей | поле ввода | history/history_widget.cpp:2926-2938 | — | невозможно | — | нет в TDLib 1.8.61: самих функций нет (ИИ-правка текста и редактор «Статья», см. таблицу 02); эталон: history/history_widget.cpp:2926-2938 | – |
| 1…9 | Нажать кнопку бота под последним сообщением | пустое поле, опция fast buttons | history/history_widget.cpp:4304-4330 | — | нет | не зависит от раскладки | в эталоне это экспериментальная опция «fast buttons», выключенная по умолчанию; страницы экспериментальных опций в Rustgram нет | S |
| Enter | Запустить поиск сразу | поле поиска по чату | history/view/controls/history_view_compose_search.cpp:419-421 | app/keys.rs:1202 | есть | работает (не буква) | – | – |
| F3, Shift+F3 | Следующий и предыдущий результат | поиск по чату | history/view/controls/history_view_compose_search.cpp:791-800 | app/keys.rs:349, 1134 | есть | работает (не буква) | – | – |
| PgUp, PgDn | Прокрутка списка результатов | поиск по чату | history/view/controls/history_view_compose_search.cpp:944-946 | search/finder.rs:303 | есть | работает (не буква) | – | – |
| Esc | Закрыть поиск по чату | поиск по чату | history/history_widget.cpp:11751-11756; history/view/controls/history_view_compose_search.cpp:423-425 | ui/frame.rs:311-312 | есть | работает (не буква) | | – |

### Поле ввода

Обработчики поля ввода эталона лежат в `lib_ui/ui/widgets/fields/input_field.cpp` и сверены с подмодулем. Свои сочетания оформления заданы в `input_field.h:41-47`, клавиши разбирает `keyPressEventInner` (`input_field.cpp:4638-4816`); всё, что там не обработано, уходит в `QTextEdit::keyPressEvent` (`input_field.cpp:4769`). Поэтому сочетания правки текста (курсор, выделение, буфер) стандартные для Qt: в lib_ui виден только факт передачи, сами клавиши названы по поведению Qt. Подписи пунктов меню сверены по языковому файлу.

| Сочетание | Действие | Контекст | Эталон | Rustgram | Статус | Русская раскладка в Rustgram | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|---|
| Enter или Ctrl+Enter (настройка) | Отправить | поле ввода | lib_ui/ui/widgets/fields/input_field.cpp:4622-4636 (`ShouldSubmit`), 4672-4673; настройка: ../Resources/langs/lang.strings:735-736; вызов: history/history_widget.cpp:9980 | kit/input.rs:1293-1321, 95 | есть | работает (не буква) | – | – |
| Shift+Enter | Новая строка | поле ввода | lib_ui/ui/widgets/fields/input_field.cpp:4718-4727, 4745-4761 | kit/input.rs:68, 852-856 | есть | работает (не буква) | | – |
| Ctrl+B, Ctrl+I, Ctrl+U | Жирный, курсив, подчёркнутый | поле ввода, есть выделение | lib_ui/ui/widgets/fields/input_field.cpp:2107-2109 (`QKeySequence::Bold`, `Italic`, `Underline`), 4851-4867; ../Resources/langs/lang.strings:6446-6448 | kit/input.rs:52-54, 834-836 | есть | работает (буква по VK латинская) | | – |
| Ctrl+Shift+X | Зачёркнутый | поле ввода | lib_ui/ui/widgets/fields/input_field.h:42; ../Resources/langs/lang.strings:6449 | kit/input.rs:55, 837 | есть | работает (буква) | | – |
| Ctrl+Shift+M | Моноширинный | поле ввода | lib_ui/ui/widgets/fields/input_field.h:44; ../Resources/langs/lang.strings:6451 | kit/input.rs:56, 838 | есть | работает (буква) | | – |
| Ctrl+Shift+P | Скрытый текст (спойлер) | поле ввода | lib_ui/ui/widgets/fields/input_field.h:46; ../Resources/langs/lang.strings:6452 | kit/input.rs:57, 839 | есть | работает (буква) | | – |
| Ctrl+K | Создать или изменить ссылку | поле ввода | lib_ui/ui/widgets/fields/input_field.h:45; lib_ui/ui/widgets/fields/input_field.cpp:2156-2164; ../Resources/langs/lang.strings:6457-6458 | kit/input.rs:58, 840; messages/format.rs | есть | работает (буква) | | – |
| Ctrl+Shift+N | Убрать оформление | поле ввода | lib_ui/ui/widgets/fields/input_field.h:41; ../Resources/langs/lang.strings:6459 | kit/input.rs:59, 843 | есть | работает (буква) | | – |
| Ctrl+Shift+. | Цитата | поле ввода | lib_ui/ui/widgets/fields/input_field.h:43; ../Resources/langs/lang.strings:6450 | app/keys.rs:733; kit/input.rs | есть | работает по месту клавиши (`use_key_equivalents`) | привязана и по месту клавиши, и по знаку; в русской раскладке на экране не проверено | – |
| Ctrl+Z; Ctrl+Y, Ctrl+Shift+Z | Отменить и вернуть ввод | поле ввода | lib_ui/ui/widgets/fields/input_field.cpp:4729-4730, 4762-4767 (`QKeySequence::Undo` и `Redo`: сами клавиши задаёт Qt), 3616-3626 | kit/input.rs:69-71, 1272-1273; kit/input_history.rs:44-83; kit/input_body.rs:46, 203 | есть | работает (буква по VK латинская); проверено в русской раскладке | – | – |
| Ctrl+A | Выделить всё | поле ввода | Qt `QTextEdit`; передача: lib_ui/ui/widgets/fields/input_field.cpp:4769 | kit/input.rs:46, 820-823 | есть | работает (буква) | | – |
| Ctrl+C, Ctrl+X, Ctrl+V | Копировать, вырезать, вставить | поле ввода | Qt `QTextEdit` (lib_ui/ui/widgets/fields/input_field.cpp:4769); оформление в буфере: input_field.cpp:4367-4378 (копирование), 6306-6338 (вставка) | kit/input.rs:722-757; kit/input_clip.rs:247, 311 (своё и чтение форматов Telegram Desktop), 194-244 (запись его форматов `application/x-td-field-text` и `-tags`); app/hidden.rs:41 | есть | работает (буква) | – (метка упоминания по имени в форматы Telegram Desktop не пишется: ей нужен ключ доступа пользователя, которого TDLib не отдаёт) | – |
| Ctrl+Insert, Shift+Insert, Shift+Delete | Копировать, вставить, вырезать | поле ввода | Qt `QTextEdit`; передача: lib_ui/ui/widgets/fields/input_field.cpp:4769 | kit/input.rs:91-93 | есть | работает (не буква) | – | – |
| Ctrl+Shift+V | Вставить как простой текст | поле ввода | lib_ui/ui/widgets/fields/input_field.cpp:1953-1958, 6318-6330; boxes/keys_legend.cpp:392-393 | kit/input.rs:94, 1275 | есть | работает (буква) | – | – |
| ←, →, ↑, ↓, Backspace, Delete, Shift+← / → | Курсор, удаление, выделение по символу | поле ввода | Qt `QTextEdit`; передача: lib_ui/ui/widgets/fields/input_field.cpp:4769 | kit/input.rs:38-45, 784-819 | есть | работает (не буква) | | – |
| Ctrl+←, Ctrl+→ | Курсор по словам | поле ввода | Qt `QTextEdit`; передача: lib_ui/ui/widgets/fields/input_field.cpp:4769 | kit/input.rs:72-73, 1254-1255; kit/input_words.rs:60, 70 | есть | работает (не буква) | – | – |
| Ctrl+Shift+←, Ctrl+Shift+→ | Выделение по словам | поле ввода | Qt `QTextEdit`; передача: lib_ui/ui/widgets/fields/input_field.cpp:4769 | kit/input.rs:74-75, 1256-1261 | есть | работает (не буква) | – | – |
| Ctrl+Backspace, Ctrl+Delete | Удалить слово | поле ввода | Qt `QTextEdit`; передача: lib_ui/ui/widgets/fields/input_field.cpp:4769 | kit/input.rs:76-77, 696; kit/input_body.rs:268 | есть | работает (не буква) | – | – |
| Shift+↑, Shift+↓ | Выделение построчно | поле ввода | Qt `QTextEdit`; передача: lib_ui/ui/widgets/fields/input_field.cpp:4769 | kit/input.rs:79-80, 615 | есть | работает (не буква) | – | – |
| Home, End | Начало и конец строки | поле ввода | Qt `QTextEdit`; передача: lib_ui/ui/widgets/fields/input_field.cpp:4769 | kit/input.rs:645, 1264-1267 | есть | работает (не буква) | – | – |
| Shift+Home, Shift+End | Выделить до начала или конца строки | поле ввода | Qt `QTextEdit`; передача: lib_ui/ui/widgets/fields/input_field.cpp:4769 | kit/input.rs:81-82, 645 | есть | работает (не буква) | – | – |
| Ctrl+Home, Ctrl+End (и с Shift) | Начало и конец всего текста | поле ввода | Qt `QTextEdit`; передача: lib_ui/ui/widgets/fields/input_field.cpp:4769 | kit/input.rs:83-86 | есть | работает (не буква) | – | – |
| Ввод через IME и мёртвые клавиши | Составной ввод | поле ввода | lib_ui/ui/widgets/fields/input_field.cpp:5046-5093 (`inputMethodEventInner`); сам составной ввод в Qt `QTextEdit` | kit/input.rs:533-629 | есть | работает | | – |
| Ctrl+Shift+D | Дата и время: превратить выделенный текст в метку даты | поле ввода, есть выделение | lib_ui/ui/widgets/fields/input_field.h:47; lib_ui/ui/widgets/fields/input_field.cpp:2116, 2165-2173; chat_helpers/message_field.cpp:500; ../Resources/langs/lang.strings:6456, 6460 | — | нет | — | невозможно в TDLib 1.8.61: у текста нет вида оформления «дата» (в списке textEntityType его нет: tdlib-rs-1.4.0/tl/api.tl:5143-5206; эталон: lib_ui/ui/widgets/fields/input_field.h:47) | – |
| ↑ на первой строке, ↓ на последней, PgUp и PgDn, когда листать некуда (и с Shift) | Курсор в начало или конец текста, с Shift выделение до края; если курсор уже там, клавиша уходит окну (правка последнего сообщения, прокрутка истории) | поле ввода | lib_ui/ui/widgets/fields/input_field.cpp:4784-4807 | kit/input.rs:615-626, 87-90 | есть | работает (не буква) | – | – |
| ↑ или ↓ на краю текста внутри цитаты или блока кода | Выйти из блока: над ним или под ним появляется обычная строка | поле ввода, курсор в блоке | lib_ui/ui/widgets/fields/input_field.cpp:4799-4803, 4818-4842 | kit/input.rs:629-643 | есть | работает (не буква) | – | – |
| Enter три раза подряд в начале или в конце цитаты или блока кода | Выйти из блока, три пустые строки убираются | поле ввода, курсор в блоке | lib_ui/ui/widgets/fields/input_field.cpp:3159-3188, 4755-4760 | kit/input_body.rs:215 | есть | работает (не буква) | – | – |
| Backspace сразу после автозамены; Backspace в начале блока | Вернуть набранный текст вместо замены; вывести курсор из цитаты или блока кода | поле ввода | lib_ui/ui/widgets/fields/input_field.cpp:4666-4671, 5999-6091, 6093-6110 | kit/input_body.rs:40; kit/input_body.rs:244 | есть | работает (не буква) | – | – |
| Клавиша меню, Shift+F10 | Меню поля с клавиатуры (то же, что по правой кнопке) | поле ввода | lib_ui/ui/widgets/fields/input_field.cpp:6112-6141 (источник `QContextMenuEvent::Keyboard`: 6128-6130); сами клавиши задаёт Qt | kit/input.rs:96, 833-843; kit/input_menu.rs:205 | есть | работает (не буква) | – | – |
| ↑, ↓ | Выбор в подсказках: @упоминания, /команды, #хештеги, :эмодзи | открыты подсказки | chat_helpers/field_autocomplete.cpp:1070-1074 | ui/conversation.rs:499-508; messages/hints.rs:258-267 | есть | работает (не буква) | | – |
| ←, → | Выбор в горизонтальных рядах подсказок (стикеры, эмодзи) | открыты подсказки | chat_helpers/field_autocomplete.cpp:1071-1074, 1551-1554; chat_helpers/emoji_suggestions_widget.cpp:490-497 | messages/hints.rs:574, messages/hints.rs:45 | есть | работает (не буква) | – | – |
| Enter | Принять подсказку | открыты подсказки | chat_helpers/field_autocomplete.cpp:1075-1076; chat_helpers/emoji_suggestions_widget.cpp:482-483 | ui/conversation.rs:509-513; messages/hints.rs:270-292 | есть | работает (не буква) | | – |
| Tab | Принять подсказку; команду бота вписать без отправки | открыты подсказки | chat_helpers/emoji_suggestions_widget.cpp:484-488; chat_helpers/field_autocomplete.cpp:2069, 2105 | ui/conversation.rs:514-518; messages/hints.rs:270-292 | есть | работает (не буква) | | – |
| Esc | Закрыть подсказки | открыты подсказки | history/history_widget.cpp:11778-11779; chat_helpers/emoji_suggestions_widget.cpp:1117 | ui/frame.rs:264 | есть | работает (не буква) | | – |
| Space; Enter | Прослушать запись и пауза; отправить запись | записанное голосовое до отправки | history/view/controls/history_view_voice_record_bar.cpp:4052-4070 | media/record_bar.rs:845 | есть | работает (не буква) | – | – |
| Ctrl+E; Ctrl+O | Открыть редактор фото; заменить файл | окно правки подписи | boxes/edit_caption_box.cpp:1416-1424 | app/keys.rs:1185 | есть | работает (буква по VK латинская) | – | – |
| Enter; Ctrl+O; Esc | Отправить; добавить файл; снять выделение | окно отправки файлов | boxes/send_files_box.cpp:2827-2843 | app/keys.rs:1185, app/keys.rs:1411 | есть | работает (буква по VK латинская) | снимать выделение нечему: файлы в окне отправки не выделяются | – |

### Просмотр медиа

| Сочетание | Действие | Контекст | Эталон | Rustgram | Статус | Русская раскладка в Rustgram | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|---|
| Esc | Закрыть просмотр | просмотр | media/view/media_view_overlay_widget.cpp:7894-7899 | media/viewer.rs:946, :960, :977 | есть | работает (не буква) | | – |
| ←, → | Предыдущее и следующее | просмотр | media/view/media_view_overlay_widget.cpp:7914-7918, 7939-7946 | media/viewer.rs:986, :720 | есть | работает (не буква) | | – |
| Space, Enter | Пауза и воспроизведение; открыть документ | просмотр видео | media/view/media_view_overlay_widget.cpp:7904-7913 | media/viewer.rs:951, :985, :1026 | есть | работает (не буква) | – | – |
| K | Пауза и воспроизведение | видео | media/view/media_view_overlay_widget.cpp:7814-7816 | media/viewer.rs:949 | есть | работает (буква по VK латинская) | – | – |
| Удержание Space | Скорость 2×, пока клавиша нажата | видео | media/view/media_view_overlay_widget.cpp:7817-7822, 7960-7972; boxes/keys_legend.cpp:272-273 | media/viewer.rs:951, :1026; media/viewer_film.rs:300, :328 | есть | работает (не буква) | – | – |
| J, L | Перемотка назад и вперёд длинным шагом | видео | media/view/media_view_overlay_widget.cpp:7823-7830 | media/viewer.rs:956 | есть | работает (буква по VK латинская) | – | – |
| «,» и «.» | Шаг на кадр назад и вперёд на паузе | видео | media/view/media_view_overlay_widget.cpp:7831-7844 | app/keys.rs:365-366; media/viewer.rs:1007, :1054; media/player.rs:171 | есть | работает по месту клавиши: в русской раскладке это клавиши «б» и «ю» (проверено в латинской и русской раскладке); эталон смотрит на знак | – | – |
| Alt+←, Alt+→ | Предыдущая и следующая глава по таймкодам | видео с главами | media/view/media_view_overlay_widget.cpp:7845-7872 | app/keys.rs:367-368; media/viewer.rs:1007; media/viewer_film.rs:435 | есть | работает (не буква) | – (без глав Alt+стрелка листает или перематывает, как в эталоне) | – |
| Ctrl+F | Видео на весь экран | видео | media/view/media_view_overlay_widget.cpp:9296-9298; boxes/keys_legend.cpp:284-285 | media/viewer.rs:1053 | есть | работает (буква по VK латинская) | F11, которого в эталоне нет, переключает полноэкранность окна | – |
| Alt+Enter, Ctrl+Enter | Видео на весь экран | видео | media/view/media_view_overlay_widget.cpp:7809-7813 | app/keys.rs:369-370; media/viewer.rs:1007, :841 | есть | работает (не буква; проверено в латинской и русской раскладке) | – | – |
| Команда «Toggle video fullscreen» (без сочетания) | То же, настраиваемое | видео | media/view/media_view_overlay_widget.cpp:746-747 | app/keys.rs:999; media/viewer.rs:1007, :841 | есть | работает (проверено своим сочетанием) | – | – |
| Esc в полноэкранном видео | Выйти из полноэкранного, не закрывая просмотр | видео на весь экран | media/view/media_view_overlay_widget.cpp:7873-7876 | media/viewer.rs:960 | есть | работает (не буква) | – | – |
| 0…9 в полноэкранном видео | Перейти к 0–90 % длительности | видео на весь экран | media/view/media_view_overlay_widget.cpp:7877-7883 | media/viewer.rs:965 | есть | работает (цифра) | – | – |
| ←, → в полноэкранном видео | Перемотка коротким шагом | видео на весь экран | media/view/media_view_overlay_widget.cpp:7884-7889 | media/viewer.rs:969 | есть | работает (не буква) | – | – |
| Ctrl+C | Копировать фото (или выделенный распознанный текст) | просмотр | media/view/media_view_overlay_widget.cpp:7900-7903 | kit/input.rs:50; ui/frame.rs:322-323; media/viewer.rs:1085 | есть | работает (буква по VK латинская) | | – |
| Ctrl+S | Сохранить как… | просмотр | media/view/media_view_overlay_widget.cpp:7795-7798; boxes/keys_legend.cpp:312-313 | app/keys.rs:358; media/viewer.rs:1007; media/viewer_menu.rs:347 | есть | работает (проверено в латинской и русской раскладке) | – | – |
| H, V | Отразить фото по горизонтали и вертикали | фото | media/view/media_view_overlay_widget.cpp:7919-7938 | media/viewer.rs:992-993, :864 | есть | работает (буква по VK латинская) | – | – |
| Ctrl и «+», «=», «*», «]»; Ctrl и «−», «_» | Увеличить и уменьшить | просмотр | media/view/media_view_overlay_widget.cpp:7946-7954 | app/keys.rs:359-364; media/viewer.rs:1007, :821 | есть | работает по месту клавиши, также «+», «*» и «−» цифрового блока (проверено в латинской и русской раскладке) | – | – |
| Ctrl+0 | Сбросить масштаб | просмотр | media/view/media_view_overlay_widget.cpp:9299-9301; boxes/keys_legend.cpp:308-309 | media/viewer.rs:996 | есть | работает (цифра) | | – |

### Истории

| Сочетание | Действие | Контекст | Эталон | Rustgram | Статус | Русская раскладка в Rustgram | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|---|
| Space | Пауза и продолжение | просмотр историй | media/view/media_view_overlay_widget.cpp:7802-7806 | stories/story.rs:393, 399-404 | есть | работает (не буква) | | – |
| ←, → | Предыдущая и следующая история; после последней закрыть | просмотр историй | media/view/media_view_overlay_widget.cpp:7914-7918, 7939-7945 | stories/story.rs:391-392, 325-338 | есть | работает (не буква) | | – |
| Esc | Закрыть; из поля ответа сначала убрать фокус | просмотр историй | media/view/media_view_overlay_widget.cpp:7894-7899; media/stories/media_stories_caption_full_view.cpp:70 | stories/story.rs:388-389 | есть | работает (не буква) | | – |
| Печатный символ | Фокус в поле ответа и ввод | просмотр историй | media/view/media_view_overlay_widget.cpp:7955-7956; media/stories/media_stories_controller.cpp:1916-1918 | stories/story.rs:401 | есть | работает | – | – |
| Enter | Отправить ответ на историю | поле ответа | media/stories/media_stories_reply.cpp:768 (то же поле, что в чате) | ui/mod.rs:482; stories/story.rs:416-430 | есть | работает (не буква) | | – |

### Звонки

| Сочетание | Действие | Контекст | Эталон | Rustgram | Статус | Русская раскладка в Rustgram | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|---|
| Esc | Выйти из полноэкранного режима звонка | окно звонка | calls/calls_panel.cpp:285-289; calls/group/calls_group_panel.cpp:397-400 | calls/window.rs:359 | есть | работает (не буква) | – | – |
| Space (удержание) | Говорить, пока нажато (push-to-talk) | окно группового звонка | calls/group/calls_group_panel.cpp:390-396; calls/group/calls_group_call.cpp:3954-3966 | app/keys.rs:1222; calls/group_call.rs:1105 | есть | работает (не буква) | в эталоне подсказка о пробеле есть в каждом видеочате, а клавишу панель слушает только в трансляции; у нас работает в каждом | – |
| Глобальное сочетание push-to-talk | Работает, когда окно не в фокусе; запись сочетания и задержка отпускания в настройках звонка | групповой звонок | calls/group/calls_group_call.cpp:3919-3953; ../Resources/langs/lang.strings:6795-6800 | calls/talk_key.rs:117 | есть | работает: клавиша помнится по номеру | – | – |

### Окна-диалоги (box)

| Сочетание | Действие | Контекст | Эталон | Rustgram | Статус | Русская раскладка в Rustgram | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|---|
| Enter | Нажать главную кнопку | окошко-вопрос | ui/boxes/confirm_box.cpp:88-92; boxes/delete_messages_box.cpp:457 | kit/boxes.rs:1330-1342 (в стопке — кнопку верхнего окошка) | есть | работает (не буква) | | – |
| Enter в поле | Подтвердить ввод | окошки с одним полем | boxes/add_contact_box.cpp:1136; api/api_chat_filters.cpp:726-727 | kit/boxes.rs:359-376 | есть | работает (не буква) | | – |
| Esc | Закрыть окошко | любое окошко | lib_ui/ui/layers/box_layer_widget.cpp:514-520; окошко может запретить закрытие по Esc: lib_ui/ui/layers/box_content.cpp:423-429; в стопке закрывается верхнее и возвращается прежнее: lib_ui/ui/layers/layer_widget.cpp:609-643 | ui/frame.rs:387-392; kit/boxes.rs:460-466, 492-510 | есть | работает (не буква) | | – |
| ↑, ↓, PgUp, PgDn, Enter; Esc очищает запрос | Выбор в списках людей и чатов | выбор получателя, участники, «Переслать» | boxes/peer_list_box.cpp:127-128, 233-245; boxes/peer_lists_box.cpp:252-260; boxes/share_box.cpp:634-641 | kit/boxes.rs:407-440, 444-457; messages/forward.rs | есть | работает (не буква) | – | – |
| Backspace, Delete, ←, → | Удалить последнюю «фишку» и ходить по выбранным | поле мультивыбора | ui/widgets/multi_select.cpp:910-925 | messages/chips.rs:38 | есть | работает (не буква) | фишки есть в «Переслать», приглашении в звонок и списке «Руки» ботов; страницы новой группы и контактов показывают выбранных галочками, фишек там нет | – |
| ← → ↑ ↓, PgUp, PgDn, Home, End, Esc | Листать месяцы календаря | календарь | ui/boxes/calendar_box.cpp:1584-1601 | messages/dates.rs:83 | есть | работает (не буква) | – | – |
| ↑, ↓, PgUp, PgDn, Home, End, Enter, Space | Выбор в списках языка, страны, шрифта | окна выбора | boxes/language_box.cpp:227-235, 386-393; ui/boxes/country_select_box.cpp:135-141, 431-440; ui/boxes/choose_font_box.cpp:352-368 | ui/frame.rs:616; app/phone.rs; kit/theme/font.rs | есть | работает (не буква) | в списках стран и шрифта курсор всегда в поле, и Home с End двигают его, как в эталоне | – |
| ← → ↑ ↓, PgUp, PgDn, Home, End | Двигать ползунок | ползунки | ui/widgets/continuous_sliders.cpp:167-174 | settings/window/rows.rs:339, media/boxes.rs:110 | есть | работает (не буква) | ← → на шаг, Home и End к краям; ↑ ↓ PgUp PgDn ходят по строкам, как в settings_key_navigation.cpp | – |
| ←, →, ↑, ↓, PgUp, PgDn | Крутить барабан времени | выбор времени | ui/widgets/vertical_drum_picker.cpp:226-232 | settings/window/wheel.rs:183 | есть | работает (не буква) | – | – |
| Ctrl+C, Ctrl+V, Esc | Копировать и вставить прокси, выйти из выбора | список прокси | boxes/connection_box.cpp:1278-1290 | settings/proxies.rs:257 | есть | работает (буква по VK латинская) | нескольких прокси выбрать нельзя, поэтому выходить по Esc не из чего | – |
| ←, → | Листать страницы преимуществ | окно Premium | boxes/premium_preview_box.cpp:1304-1306 | — | нет | — | клавиши | S |
| Enter, Esc; Ctrl+Z, Ctrl+Y; Delete; Ctrl+D; Ctrl+] и Ctrl+[; Shift; Ctrl+S; Ctrl+V | Готово и отмена; отмена шага; удалить, дублировать, порядок слоёв, пропорции; сохранить; вставить картинку | редактор фото | editor/photo_editor_controls.cpp:894-905, 1220-1233; editor/editor_paint.cpp:739-747; editor/scene/scene_item_base.cpp:30, 628-637; editor/scene/scene.h:24-25; editor/photo_editor.cpp:745; editor/photo_editor_content.cpp:1043 | editor/mod.rs:708; editor/things.rs:218 | есть | работает (буква по VK латинская) | – | – |
| ↑, ↓, PgUp, PgDn, Esc | Список цветов | редактор тем | window/themes/window_theme_editor.cpp:891-903 | ui/frame.rs:616 | есть | работает (не буква) | – | – |

### Меню

| Сочетание | Действие | Контекст | Эталон | Rustgram | Статус | Русская раскладка в Rustgram | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|---|
| ↑, ↓, Enter, Space, ←, →, Esc | Ходить по пунктам (по кругу, пропуская выключенные), выбрать, открыть и закрыть подменю | любое выпадающее меню | lib_ui/ui/widgets/menu/menu.cpp:332-361 (↑ ↓), lib_ui/ui/widgets/menu/menu_action.cpp:223-233 (Enter, Space), lib_ui/ui/widgets/popup_menu.cpp:680-703 (Esc, ←, →), lib_ui/ui/widgets/dropdown_menu.cpp:157-170 | ui/widgets.rs:320, ui/widgets.rs:227; прокрутка: kit/scroll.rs:545 | есть | работает (не буква) | вложенное меню открывается на месте внешнего; после ← фокус в начале списка, а не на пункте, из которого вышли | – |
| ←, →, Enter, Space | Оценить расшифровку голосового | пункт меню с оценкой | menu/menu_item_rate_transcribe.cpp:171-199 | — | нет | — | самого пункта с оценкой нет: расшифровка показывается отдельным окном (media/speech.rs), а не в сообщении | S |

### Панель эмодзи, стикеров и реакций

| Сочетание | Действие | Контекст | Эталон | Rustgram | Статус | Русская раскладка в Rustgram | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|---|
| ← → ↑ ↓, Home, End, PgUp, PgDn, Enter | Ходить по сетке эмодзи и выбрать | панель эмодзи | chat_helpers/emoji_list_widget_keyboard.cpp:41-62 | stickers/keys.rs:11, :36 | есть | работает (не буква) | – | – |
| ← → ↑ ↓, Home, End, Tab, PgUp, PgDn, Enter, Space | Ходить по реакциям и выбрать | окно реакций | history/view/reactions/history_view_reactions_selector_keyboard.cpp:77-154 | messages/reactions.rs:699 | есть | работает (не буква) | – | – |
| Esc | Свернуть или закрыть панель | панель | chat_helpers/emoji_picker_overlay.cpp:666 | ui/frame.rs:306 | есть | работает (не буква) | | – |

### Настройки и профиль

| Сочетание | Действие | Контекст | Эталон | Rustgram | Статус | Русская раскладка в Rustgram | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|---|
| ↑, ↓, PgUp, PgDn, ←, →, Enter, Space | Ходить по пунктам настроек и нажимать их | настройки | settings/settings_key_navigation.cpp:107-240 | ui/frame.rs:616; kit/scroll.rs:563, kit/scroll.rs:545; окошки памяти, батареи и автозагрузки: media/boxes.rs:149 | есть | работает (не буква) | – | – |
| ↑, ↓, PgUp, PgDn | Результаты поиска по настройкам | поиск в настройках | settings/settings_search.cpp:180-183, 357-368 | settings/window/search.rs:312, :484; ui/frame.rs:607 | есть | работает (не буква) | – | – |
| Esc | Назад в настройках и профиле | настройки, профиль | info/info_wrap_widget.cpp:1155 | ui/frame.rs:281-282, 308 | есть | работает (не буква) | | – |
| ↑, ↓, PgUp, PgDn | Прокрутка содержимого профиля | профиль | info/info_content_widget.cpp:490-493 | app/keys.rs:1467; kit/scroll.rs:636 | есть | работает (не буква) | профиль своего фокуса не имеет: клавиши его, когда он закрывает чат или мышь над ним | – |
| Ctrl и «+», «=»; Ctrl и «−» | Размер плиток в общих медиа | профиль, медиа | info/media/info_media_widget.cpp:198-208 | — | нет | — | изменение размера плиток | S |

### Код-пароль и вход

| Сочетание | Действие | Контекст | Эталон | Rustgram | Статус | Русская раскладка в Rustgram | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|---|
| Enter | Проверить код-пароль | экран блокировки | window/window_lock_widgets.cpp:128, 283 | app/lock.rs:191 | есть | работает (не буква) | | – |
| Enter, Space | Далее: главная кнопка шага, и на обложке, и на QR (там к номеру телефона) | вход | intro/intro_widget.cpp:881-884; intro/intro_start.cpp:29-32; intro/intro_qr.cpp:285-287 | ui/frame.rs:532-541; app/login.rs:596-632 (в поле Enter отправляет само поле, пробел пишется) | есть | работает (не буква) | – | – |
| Esc | Шаг назад с любого шага; с QR к другому аккаунту или к обложке | вход | intro/intro_widget.cpp:877-880, 888-905 | ui/frame.rs:399-401; app/login.rs:579-594 (с кода, почты и пароля назад ведёт к QR: шаги TDLib назад не идут) | есть | работает (не буква) | – | – |
| Цифры, ← → ↑ ↓, Space, Backspace, Delete, Home, End, PgUp, PgDn, Enter, Ctrl+V | Код по ячейкам, вставка кода целиком | ввод кода | intro/intro_code_input.cpp:269-295 | app/entry.rs:157-184, 246-274; app/login.rs:375-405 | есть | работает: цифры и клавиши без букв; буква (латинская, как в эталоне) трясёт клетку | – | – |

### Плеер, статьи, уведомления

| Сочетание | Действие | Контекст | Эталон | Rustgram | Статус | Русская раскладка в Rustgram | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|---|
| Ctrl и «+», «=»; Ctrl и «−» | Масштаб страницы | Instant View | iv/iv_controller.cpp:240-246; boxes/keys_legend.cpp:409-410 | messages/article.rs:482 | есть | работает по месту клавиши | масштаб не хранится между запусками | – |
| Ctrl+0 | Сбросить масштаб страницы | Instant View | iv/iv_controller.cpp:247-249, 372 | messages/article.rs:482 | есть | работает (не буква) | – | – |
| Ctrl+F | Поиск по странице | Instant View | iv/markdown/iv_markdown_controller.cpp:1293; boxes/keys_legend.cpp:417-418 | messages/article.rs:433 | есть | работает (буква по VK латинская) | – | – |
| Esc | Закрыть статью | Instant View | iv/iv_controller.cpp:363-364 | ui/frame.rs:283-284 | есть | работает (не буква) | | – |
| Ctrl+W, Ctrl+M, Ctrl+Q | Закрыть, свернуть окно статьи, выйти | окно Instant View | iv/iv_controller.cpp:366-371 | — | не применимо | — | в Rustgram статья открывается слоем в главном окне, отдельного окна нет | – |
| Enter; Esc | Отправить ответ из уведомления; закрыть | окно уведомления | window/notifications_manager_default.cpp:1139-1167 | app/notify.rs:690, 913-917 | есть | работает (не буква) | | – |

### Сочетания, которые есть в Rustgram, но не в эталоне или отличаются

| Сочетание или жест | Что делает в Rustgram | Rustgram | Как в эталоне | Эталон | В русской раскладке |
|---|---|---|---|---|---|
| Ctrl+Tab, Ctrl+Shift+Tab | Как в эталоне: показывает переключатель недавних чатов, пока держат Ctrl | app/switcher.rs:141 | Открывает переключатель недавних чатов | core/shortcuts.cpp:990-1070 | работает |
| Alt+↑, Alt+↓ | Как в эталоне: у края списка остаётся на месте | app/keys.rs:1276 | У края списка остаётся на месте | dialogs/dialogs_inner_widget.cpp:6925-6952 | работает |
| Ctrl+8, Ctrl+9 | Как в эталоне: последняя папка и архив | app/keys.rs:1052, 1254 | Последняя папка и архив | core/shortcuts.cpp:604-617 | работает |
| Ctrl+1…Ctrl+9 | Как в эталоне: без папок открывают закреплённые чаты | app/keys.rs:1032, 1046 | Без папок открывают закреплённые чаты | core/shortcuts.cpp:595-602 | работает |
| Ctrl+Shift+K | Блок кода с выбором языка | kit/input.rs:63, 842 | Такого сочетания нет: среди своих сочетаний оформления (их семь) блока кода нет, язык блока выбирают кликом по его шапке | lib_ui/ui/widgets/fields/input_field.h:41-47; lib_ui/ui/widgets/fields/input_field.cpp:3127-3157, 3244-3250; ../Resources/langs/lang.strings:6486 | работает |
| Ctrl+> | Вторая запись сочетания цитаты | kit/input.rs:62 | Одно сочетание Ctrl+Shift+. | lib_ui/ui/widgets/fields/input_field.h:43 | не работает; Ctrl+Shift+. там привязано по месту клавиши и по знаку |
| Enter в поиске по чату | Как в эталоне: ищет заново; листают F3 и Shift+F3 | app/keys.rs:1202, 1134 | Запускает поиск сразу; листают F3 и Shift+F3 | history/view/controls/history_view_compose_search.cpp:419, 791 | работает |
| F11 в просмотре | Полноэкранный режим окна | media/viewer.rs:227 | Только Ctrl+F и только для видео | media/view/media_view_overlay_widget.cpp:9296 | работает |
| 0 в просмотре | Сброс масштаба без Ctrl | media/viewer.rs:228 | Ctrl+0; просто 0 в полноэкранном видео перематывает в начало | media/view/media_view_overlay_widget.cpp:7877, 9299 | работает |
| Любая клавиша при открытом просмотре или истории | Команды приложения (блокировка, выход, свернуть, закрыть окно) работают и при открытом просмотре или истории, как в эталоне; остальные клавиши остаются у просмотра | app/keys.rs:963-993 | Команды приложения (блокировка, выход) работают поверх просмотра | core/shortcuts.cpp:448, 776 (ApplicationShortcut) | — |
| Esc в окне уведомления | Закрывает уведомление | app/notify.rs:913-917 | Закрывает поле ответа | window/notifications_manager_default.cpp:1139 | работает |
| Колесо в просмотре | Масштаб вокруг курсора | media/viewer.rs:388-410 | Листает медиа; масштаб только с Ctrl | media/view/media_view_overlay_widget.cpp:7984-8003 | — |
| Shift+клик при выборе сообщений | Выбирает все сообщения между двумя кликами | messages/batch.rs:207-215, 748-768 | Диапазон выбирают протяжкой мыши | history/history_inner_widget.cpp:2719-2721 | — |
| Двойной клик по границе списка чатов | Сворачивает и разворачивает список | app/layout.rs:411-420 | Только перетаскивание границы | mainwidget.cpp:2662-2667 | — |
| Запись голоса: увести мышь влево | Как в эталоне: запись отменяет отпускание вне поля, а не движение влево | media/record_bar.rs:893 | Отмена при отпускании вне поля | ../Resources/langs/lang.strings:5213 | — |

## Мышь и жесты

### Список чатов

| Жест | Действие | Контекст | Эталон | Rustgram | Статус | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|
| Клик по строке | Открыть чат | список чатов | dialogs/dialogs_inner_widget.cpp:3398-3432 | ui/chat_list.rs:366-371 | есть | | – |
| Правая кнопка по строке | Меню чата | список чатов | dialogs/dialogs_inner_widget.cpp:4590-4600 | ui/chat_list.rs:372-377 | есть | | – |
| Правая кнопка по папке | Меню папки | полоса папок | window/window_filters_menu.cpp:753, 789 | ui/chat_list.rs:99-104 | есть | | – |
| Ctrl+клик по чату | Открыть чат в отдельном окне | список чатов | dialogs/dialogs_widget.cpp:2190, 2212; boxes/keys_legend.cpp:255-256 | ui/chat_list.rs:894 | есть | – | – |
| Alt+клик по чату | Быстрый предпросмотр чата | список чатов | dialogs/dialogs_inner_widget.cpp:2863-2865; boxes/keys_legend.cpp:259-260 | ui/chat_list.rs:924; ui/preview.rs:51 | есть |  | – |
| Нажать и держать на аватарке | Предпросмотр чата | список чатов | dialogs/dialogs_inner_widget.cpp:2866-2868, 2367-2368 | ui/preview.rs:78 | есть |  | – |
| Средняя кнопка по чату | Быстрое действие: без звука, закрепить, прочитать, архив, удалить (выбор в настройках) | список чатов | dialogs/dialogs_inner_widget.cpp:3422-3432, 2889-2890; settings/sections/settings_chat.cpp:1714-1752; ../Resources/langs/lang.strings:1460-1473 | chats/quick.rs:240, 264, 302; ui/chat_list.rs:813 | есть |  | – |
| Свайп по чату (тачпад, двумя пальцами вбок) | То же быстрое действие с анимацией | список чатов | dialogs/dialogs_widget.cpp:858, 793-846 | chats/swipe.rs (`Pace`, `feed`, `swipe_goal`); chats/quick.rs:337 | частично | короткой остановки пальцев GPUI не показывает (у события колеса нет начала и конца касания); проверено на подставленных событиях, без тачпада | S |
| Свайп «назад» | Выйти из форума и архива; в поиске переключить вкладки предложений | список чатов | dialogs/dialogs_widget.cpp:716-846 | chats/swipe.rs (`swipe_goal`, `swipe_reached`, `swipe_arrow`); search/tabs.rs | частично | вкладки поиска переключает; осталось то же, что строкой выше: остановка пальцев | S |
| Перетаскивание закреплённого чата | Изменить порядок закреплённых | список чатов | dialogs/dialogs_inner_widget.cpp:3112-3127 | chats/moving.rs:378-489; chats/order.rs:39; ui/chat_list.rs:813 | есть | | – |
| Перетаскивание закреплённой темы | Изменить порядок тем | список тем форума | dialogs/dialogs_inner_widget.cpp:3112-3127 | chats/tidy.rs:59-63; chats/forum.rs:606 | есть | | – |
| Перетаскивание папки | Изменить порядок папок | полоса папок | window/window_filters_menu.cpp:37, 181 | chats/carry.rs:237, 268 | есть |  | – |
| Перетаскивание файлов или сообщений на строку чата | Открыть чат под курсором и отправить туда | список чатов | dialogs/dialogs_widget.cpp:3837-3964, 3965 | chats/carry.rs:412, chats/carry.rs:349 | есть | – | – |
| Колесо над лентой историй и рядом меток | Горизонтальная прокрутка | над списком чатов | dialogs/ui/dialogs_stories_list.cpp:1197 | stories/story.rs:521; ui/chat_list.rs:260 | есть | | – |
| Перетаскивание границы списка | Ширина колонки, узкий вид | главное окно | mainwidget.cpp:2662-2667 | app/layout.rs:401-421; ui/frame.rs:333-340 | есть | | – |
| Кнопка мыши «Назад» | Закрыть слой, сбросить поиск, выйти из раздела, списка тем, архива или чата (профиль третьей колонкой не закрывается) | главное окно | mainwidget.cpp:3367-3386, 3411-3448 | ui/frame.rs:482-540, 635; ui/opening.rs:287 | есть | – | – |

### История сообщений

| Жест | Действие | Контекст | Эталон | Rustgram | Статус | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|
| Колесо | Прокрутка истории | чат | история лежит в `Ui::ElasticScroll` (history/history_widget.h:924): lib_ui/ui/widgets/elastic_scroll.cpp:429-432, 848; шаг колеса: lib_ui/ui/ui_utility.cpp:268-287 | ui/mod.rs:464-471 (список gpui) | есть | | – |
| Двойной клик по сообщению | Быстрое действие: ответ или реакция (настройка) | чат | history/history_inner_widget.cpp:2772-2820 | ui/bubble.rs:259-272; messages/quick.rs | есть | | – |
| Протяжка по тексту | Выделение по буквам | чат | history/history_inner_widget.cpp:2325-2345 | messages/rich.rs:692-734 | есть | | – |
| Двойной клик по слову, затем протяжка | Выделить слово, дальше по словам | чат | history/history_inner_widget.cpp:2777-2790 | messages/rich.rs:696-707, 732, 504 | есть | | – |
| Тройной клик | Выделить абзац | чат | history/history_inner_widget.cpp:2304-2324 | messages/rich.rs:131 | есть | – | – |
| Alt+протяжка | Выделять текст по словам поверх ссылок, не открывая их | чат | history/history_inner_widget.cpp:5742; history/view/history_view_selection_modifier.cpp:16-24; boxes/keys_legend.cpp:367-368 | messages/rich.rs:814 | есть | – | – |
| Протяжка от пустого места через несколько сообщений, от текста в другое сообщение или за пузырь | Выбрать сообщения, а если первое уже выбрано — снять выбор | чат | history/history_inner_widget.cpp:2296-2300, 2350-2352, 2719-2721, 5800-5858 | messages/batch.rs:60-97, 346-522 | есть | у края лента прокручивается сама, как `_selectScroll` (history/history_inner_widget.cpp:5866): каждые 15 мс на 1–37px, тем быстрее, чем дальше указатель; messages/batch.rs:145-153, 407-458 | – |
| Клик по времени сообщения | Выбрать это сообщение | чат | history/history_inner_widget.cpp:2705-2717 | ui/bubble.rs; ui/pictures.rs:311 | есть | – | – |
| Клик по сообщению в режиме выбора | Добавить или убрать из выбранных | чат | history/history_inner_widget.cpp:2662-2695 | messages/batch.rs:748-768 | есть | | – |
| Ctrl+клик, Shift+клик по сообщению | В эталоне мышью ничего не выбирают: выбор клавишами только с клавиатуры (Ctrl+Пробел у сообщения в фокусе, Shift+↑/↓) | чат | history/history_inner_widget.cpp:4357, 4466 | Shift+клик в режиме выбора берёт диапазон: messages/batch.rs:207-215, 748-768 | есть | сверх эталона | – |
| Средняя кнопка: нажать и вести | Автопрокрутка истории; Esc останавливает | чат | history/history_inner_widget.cpp:2245-2250, 4306-4309; ui/widgets/middle_click_autoscroll.cpp:114; boxes/keys_legend.cpp:363-364 | kit/scroll_auto.rs:43 | есть | GPUI не даёт своих курсоров, поэтому кружок остаётся там, где нажали, а не идёт за мышью | – |
| Правая кнопка | Меню сообщения, ссылки, выделенного текста | чат | history/history_inner_widget.cpp:2853-2865 | ui/bubble.rs:251-258, 135-137; messages/rich.rs:686-690 | есть | | – |
| Перетаскивание наружу | Вынести выделенный текст, сообщения, фото или файл в другую программу или на чат для пересылки | чат | history/history_inner_widget.cpp:2508-2590 | app/carry_out.rs; chats/carry.rs; messages/rich.rs | частично | Выделенный текст не бросить в поле своего же окна: GPUI для Windows принимает снаружи только файлы (CF_HDROP); ссылка и сообщение за время тянутся, как раньше, внутри окна | S |
| Перетаскивание файлов в чат | Две зоны: «файлом» и «фото быстро», с подсветкой | чат | history/history_widget.cpp:739, 754-760; history/history_drag_area.cpp:111-170, 385-436 | messages/dropping.rs:47, 72, 90; ui/conversation.rs:81; ui/frame.rs:325 | есть | текст и ссылки принять невозможно: GPUI 0.3.0 берёт из перетаскивания только `CF_HDROP` (gpui_platform_windows-0.3.0/src/window.rs:1187-1240) | – |
| Перетаскивание файлов в окно отправки и правки подписи | Добавить файл к отправляемым, заменить медиа | окно отправки | boxes/send_files_box.cpp:1011-1030; boxes/edit_caption_box.cpp:1018-1037 | media/attach.rs:715; messages/dropping.rs:106; ui/frame.rs:323 | есть | – | – |
| Вставка картинки или файлов из буфера | Открыть окно отправки | поле ввода | history/history_widget.cpp:686-692 | kit/input.rs:485-490; media/attach.rs:229 | есть | | – |
| Свайп влево по сообщению (тачпад) | Ответить | чат | history/history_inner_widget.cpp:810, 744-760 | chats/swipe.rs:73 | есть | на настоящем тачпаде не проверено | – |
| Свайп вправо | Назад из чата или раздела | чат, разделы | history/history_inner_widget.cpp:669-760; history/history_view_swipe_back_session.cpp:18-60; history/view/history_view_chat_section.cpp:1967-2069 | chats/swipe.rs:75 | есть | на настоящем тачпаде не проверено | – |
| Ctrl+клик по ссылке | Открыть без подтверждения | чат | core/click_handler_types.cpp:498, 550 | messages/interact.rs:112 | есть | – | – |
| Средняя кнопка по ссылке | Открыть ссылку, как левой | чат | core/click_handler_types.cpp:750, 779, 820, 835 | messages/rich.rs:844 | есть | в чате среднюю кнопку берёт автопрокрутка, как в эталоне; ссылка по ней открывается вне чата | – |
| Ctrl+клик по «Ответить» в меню | Ответить в другом чате | меню сообщения | history/view/history_view_context_menu.cpp:853-861; history/history_widget.cpp:11140-11148 | ui/message_menu.rs:223; messages/passing.rs:36 | есть | – | – |
| Ctrl+клик по кнопке «вниз» | Сразу к непрочитанным, минуя возврат к ответу | чат | history/view/history_view_corner_buttons.cpp:307-313 | messages/history.rs:826-831, 904-907 | есть | | – |
| Ctrl+клик по «via @bot» | Профиль бота вместо вставки имени | чат | history/history_item_components.cpp:139-143 | ui/bubble.rs | есть | – | – |
| Ctrl+клик по кнопке «поделиться» у поста | Сразу в «Избранное» | канал | history/view/history_view_message.cpp:6378-6379 | messages/side.rs:134, :151 | есть | – | – |
| Ctrl при «Копировать ссылку» | Непубличная ссылка на сообщение | меню сообщения | history/view/history_view_context_menu.cpp:2127 | messages/about.rs:116 | есть | – | – |
| Ctrl при отложенной отправке | Отправить без звука | окно планирования | api/api_common.cpp:45-47; history/view/history_view_schedule_box.cpp:247 | messages/later.rs:372 | есть | – | – |
| Ctrl+клик или средняя кнопка по кнопкам профиля | Открыть чат или раздел в новом окне | профиль | info/profile/info_profile_actions.cpp:2210-2211, 2602; info/media/info_media_buttons.cpp:250 | people/fields.rs:214; telegram/requests.rs:271 | частично | личный канал, канал группы и обсуждение открываются в новом окне; у раздела общих медиа своего окна нет (app/rooms.rs, `Kind`) | M |
| Касания на сенсорном экране | Прокрутка пальцем, долгое нажатие для меню | везде | tgw/tgw_touch.cpp:78; history/history_inner_widget.cpp:2257-2264 | — | нет | gpui не обрабатывает WM_TOUCH и WM_POINTER (gpui_platform_windows-0.3.0/src/events.rs:100-160), работает только эмуляция мыши Windows | L |

### Поле ввода, запись, панель

| Жест | Действие | Контекст | Эталон | Rustgram | Статус | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|
| Клик и протяжка в поле | Курсор и выделение | поле ввода | Qt `QTextEdit`; передача: lib_ui/ui/widgets/fields/input_field.cpp:3118-3125, 3259-3273 | kit/input.rs:511-530, 857-874 | есть | | – |
| Shift+клик в поле | Выделить до места клика | поле ввода | Qt `QTextEdit`; передача: lib_ui/ui/widgets/fields/input_field.cpp:3118-3125 | kit/input.rs:515-516 | есть | | – |
| Двойной и тройной клик в поле | Выделить слово и абзац | поле ввода | Qt `QTextEdit`: двойной клик lib_ui не переопределяет (список переопределений: lib_ui/ui/widgets/fields/input_field.cpp:1651-1703) | kit/input.rs:524, 763-781; kit/input_words.rs:18, 81 | есть | – | – |
| Перетаскивание выделенного текста | Перенести текст внутри поля или в поле | поле ввода | Qt `QTextEdit`; приём сброса: lib_ui/ui/widgets/fields/input_field.cpp:6287-6295 | kit/input.rs:771-774, 813-829; kit/input_body.rs:334 | частично | внутри поля есть (с Ctrl остаётся копия). Невозможная часть (GPUI 0.3.0): текст из других программ и полей окно не принимает, сброс только файлов (gpui_platform_windows-0.3.0/src/window.rs:1197) | – |
| Правая кнопка в поле | Меню: стандартные пункты правки, подменю «Оформление», орфография | поле ввода | lib_ui/ui/widgets/fields/input_field.cpp:6112-6163 (меню и место для сторонних пунктов), 6165-6266 (подменю оформления); ../Resources/langs/lang.strings:6445-6459, 6527-6530 | kit/input_menu.rs:139, :147 | есть | – | – |
| Клик по шапке блока кода или по стрелке цитаты в поле | Выбрать язык блока кода; свернуть или развернуть цитату | поле ввода | lib_ui/ui/widgets/fields/input_field.cpp:3118-3125, 3244-3267, 3275-3328 | — | нет | поле красит только строки блока (kit/input.rs, `bar`), шапки и стрелки не рисует: для них нужна своя вёрстка поля с местом над блоком; язык и сворачивание доступны из подсписка «Форматирование» (kit/input_menu.rs:182-183) | M |
| Правая кнопка по кнопке отправки | Меню: без звука, позже, эффект | поле ввода | menu/menu_send.cpp:905 | ui/conversation.rs:608-610; messages/later.rs | есть | | – |
| Зажать кнопку микрофона | Запись; отпустить: отправить; увести вверх: зафиксировать; отпустить вне поля: отмена; клик: голос или кружок | поле ввода | history/view/controls/history_view_voice_record_bar.cpp:2538-2544, 3120; ../Resources/langs/lang.strings:5213, 5220, 5226-5227 | media/record_bar.rs:419-432, 864-909 | есть | – | – |
| Ctrl+клик по упоминанию в подсказках | Вставить имя без @ | подсказки | chat_helpers/field_autocomplete.cpp:2038-2044 | messages/hints.rs:718 | есть | – | – |
| Ctrl+клик по GIF или результату бота | Отправить сразу, не дожидаясь загрузки | панель GIF | chat_helpers/gifs_list_widget.cpp:506 | stickers/panel.rs; bots/inline.rs | есть | GIF и результат бота уходят по номеру файла сразу и без Ctrl, ждать загрузки нечего | – |
| Удержание на стикере | Крупный предпросмотр, пока держишь | панель стикеров | chat_helpers/stickers_list_widget.cpp:2882, 4269 | stickers/panel.rs:512; stickers/preview.rs:63 | есть | – | – |
| Правая кнопка по стикеру, эмодзи, GIF | Меню | панель | chat_helpers/stickers_list_widget.cpp:3071 | stickers/panel.rs:252; stickers/panel_find.rs:121 | есть | | – |
| Свайп между вкладками панели | Эмодзи, стикеры, GIF | панель | chat_helpers/tabbed_selector.cpp:562-608 | stickers/panel.rs:665 | есть | на настоящем тачпаде не проверено | – |
| Перетаскивание наборов стикеров | Порядок наборов | настройки стикеров | boxes/stickers_box.cpp:1812, 2015-2069 | stickers/sets.rs:869, :887 | есть | – | – |

### Просмотр медиа и истории

| Жест | Действие | Контекст | Эталон | Rustgram | Статус | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|
| Колесо | Предыдущее и следующее медиа | просмотр | media/view/media_view_overlay_widget.cpp:7984-8003 | media/viewer.rs:1280 | есть | – | – |
| Ctrl+колесо | Масштаб вокруг курсора | просмотр | media/view/media_view_overlay_widget.cpp:7990-7991, 7998-7999; boxes/keys_legend.cpp:304-305 | media/viewer.rs:1280, :821 | есть | – | – |
| Щипок на тачпаде | Масштаб | просмотр | media/view/media_view_overlay_widget.cpp:8060-8085 | media/viewer.rs:1319 | есть | на настоящем тачпаде не проверено | – |
| Средняя кнопка | Вписать в экран (сброс масштаба) | просмотр | media/view/media_view_overlay_widget.cpp:8579-8580; boxes/keys_legend.cpp:316-317 | media/viewer.rs:1627 | есть | – | – |
| Двойной клик по видео | На весь экран | видео | media/view/media_view_overlay_widget.cpp:8585-8610; boxes/keys_legend.cpp:320-321 | media/viewer.rs:1215 | есть | – | – |
| Клик по видео | Пауза и воспроизведение | видео | media/view/media_view_overlay_widget.cpp:8552-8560, 9069 | media/viewer.rs:1204, :1260 | есть | | – |
| Удержание на видео, затем движение | Ускорение, пока держишь; движением выбирается скорость | видео | media/view/media_view_overlay_widget.cpp:8555-8560; boxes/keys_legend.cpp:324-325 | media/viewer.rs:1204; media/viewer_film.rs:300, :347 | есть | – | – |
| Перетаскивание увеличенного фото | Сдвиг картинки | просмотр | media/view/media_view_overlay_widget.cpp:8566-8574 | media/viewer.rs:1229 | есть | | – |
| Клик по левому и правому краю | Листать | просмотр | media/view/media_view_overlay_widget.cpp:8532-8534 | media/viewer.rs:1526, :1733 | есть | | – |
| Клик мимо картинки | Закрыть | просмотр | media/view/media_view_overlay_widget.cpp:9044 | media/viewer.rs:1260 | есть | | – |
| Клик и протяжка по полосе видео | Перемотка | видео | media/view/media_view_playback_controls.cpp:129-135 | media/viewer_film.rs:177, :643 | есть | | – |
| Свайп влево и вправо (тачпад) | Листать медиа | просмотр | media/view/media_view_overlay_widget.cpp:8010-8052 | media/viewer.rs:1967 | есть | на настоящем тачпаде не проверено | S |
| Правая кнопка | Меню просмотра | просмотр | media/view/media_view_overlay_widget.cpp:9144 | media/viewer.rs:1616; media/viewer_menu.rs:231 | есть | – | – |
| Окно «картинка в картинке» | Перетаскивать, менять размер, двойной клик | видео | media/view/media_view_pip.cpp:1018 | media/pip.rs:489, :525 | есть | – | – |
| Клик по левой и правой части истории | Предыдущая и следующая | истории | media/view/media_view_overlay_widget.cpp:8535-8540 | stories/story.rs:643-649 | есть | | – |
| Удержание на истории | Пауза, пока держишь | истории | media/view/media_view_overlay_widget.cpp:8553-8554; media/stories/media_stories_controller.cpp:1527 | stories/story.rs:674, :955 | есть | – | – |
| Двойной клик по истории | Полноэкранный режим | истории | media/view/media_view_overlay_widget.cpp:8601-8605 | stories/story.rs:671 | есть | клик внутри истории больше не листает: листают стрелки по бокам и клавиши, как в эталоне | – |
| Колесо в кадрировании фото | Масштаб кадра | выбор фото профиля | editor/photo_editor_content.cpp:722 | settings/account.rs:1177-1181 | есть | | – |
| Средняя кнопка в редакторе фото | Сдвиг холста | редактор фото | editor/photo_editor_content.cpp:311-328 | editor/mod.rs:766 | есть | – | – |

### Окно, трей, уведомления, плеер, профиль

| Жест | Действие | Контекст | Эталон | Rustgram | Статус | Чего не хватает | Объём |
|---|---|---|---|---|---|---|---|
| Двойной клик и перетаскивание заголовка, кнопки окна | Развернуть, двигать, привязать к краю | заголовок окна | lib_ui/ui/platform/win/ui_window_title_win.cpp:151-156 (всё, кроме кнопок, отдаётся как заголовок), lib_ui/ui/platform/win/ui_window_win.cpp:823-861 (HTCAPTION: двигает и привязывает сама Windows), 951-953 (кнопки) | ui/frame.rs:374-406; gpui_platform_windows-0.3.0/src/events.rs:978-999 (HTCAPTION) | есть | | – |
| Правая кнопка по заголовку окна | Системное меню окна | заголовок окна | lib_ui/ui/platform/win/ui_window_win.cpp:725-734 | своего обработчика нет (ui/frame.rs:374-406), необработанный WM_NCRBUTTONUP gpui отдаёт системе: gpui_platform_windows-0.3.0/src/events.rs:131-133, 1116-1180; стиль WS_SYSMENU: gpui_platform_windows-0.3.0/src/window.rs:504 | есть | выведено из кода gpui, запуском не проверено | – |
| Клик мимо окошка | Закрыть окошко (окошко может это запретить) | любое окошко | lib_ui/ui/layers/layer_widget.cpp:431-449; lib_ui/ui/layers/box_layer_widget.cpp:260-266 | kit/boxes.rs:1037-1040 | есть | | – |
| Клик по значку в трее | Показать окно или спрятать его | трей | tray.cpp:67-77 | app/tray.rs:282 | есть | – | – |
| Правая кнопка по значку в трее | Меню: открыть, уведомления, выход | трей | platform/win/tray_win.cpp:186-198; tray.cpp:80-112 | app/tray.rs:143-171, 178 | есть | | – |
| Ctrl+клик по аккаунту в меню трея | Открыть аккаунт в отдельном окне | меню трея | tray_accounts_menu.cpp:74-78 | app/tray.rs:538 | есть | – | – |
| Клик по уведомлению | Открыть чат | уведомление | window/notifications_manager.cpp:1541-1546 | app/notify.rs:746 | есть | | – |
| Ctrl+клик по уведомлению | Открыть чат в новом окне | уведомление | window/notifications_manager.cpp:1541-1542 | app/notify.rs:1449 | есть | – | – |
| Наведение на уведомление | Не скрывать, показать «Ответить» | уведомление | window/notifications_manager_default.cpp:727, 1139-1167 | app/notify.rs:909-912 | есть | | – |
| Плавающий кружок: перетаскивание, двойной клик | Переставить в угол; перейти к сообщению | проигрывание кружка вне видимости | media/player/media_player_float.cpp:169-185; mainwidget.cpp:3391-3396 | media/round_float.rs:112, 239, 310 | есть | | – |
| Колесо над кнопкой громкости | Изменить громкость | полоса плеера | media/player/media_player_widget.cpp:199-204 | media/player_bar.rs:805 | есть | – | – |
| Свайп «назад» | Назад в профиле и настройках | профиль, настройки | info/info_content_widget.cpp:574-635; info/profile/info_profile_top_bar.cpp:2013-2052 | chats/swipe.rs:581 (`swipe_area`, цель `Back`); people/profile.rs:372, 408; settings/window/main_page.rs:177: на шаг назад, а с первой страницы закрывает, как в эталоне | частично | нужна короткая остановка пальцев, как у свайпа по чату; проверено на подставленных событиях, без настоящего тачпада | S |
| Свайп по главному меню | Закрыть боковое меню | главное меню | window/window_main_menu.cpp:1084-1112 | chats/swipe.rs:581 (цель `Shut`); people/profile.rs:1407 | частично | то же | S |
| Средняя кнопка по строке участника | Открыть в новом окне | списки людей | boxes/peer_list_box.cpp:2026 | people/contacts.rs:396; chats/recent.rs:298; search/global.rs:463 | есть | в эталоне её слушают только контакты и предложения поиска (contacts_box.cpp:188, dialogs_suggestions.cpp:905); в списке участников она ничего не делает | – |
| Правая кнопка по участнику | Меню участника | профиль группы | boxes/peer_list_box.cpp:2092-2096 | people/profile.rs:719 | есть | | – |
| Протяжка и двойной клик в общих медиа | Выбрать несколько; перетащить для порядка | профиль, медиа | info/media/info_media_list_widget.cpp:1445-1459, 2249-2438 | — | нет | выбор протяжкой в сетке медиа | M |
| Наведение и протяжка по графику | Значения точки; сдвиг окна обзора | статистика | statistics/chart_widget.cpp:248-254 | groups/stats.rs:800, groups/stats.rs:1043 | есть | | – |

## Сомнения

1. **Буква раскладки или латинская.** Вывод «в русской раскладке `key` латинский» опирается на поведение `MapVirtualKeyW(MAPVK_VK_TO_CHAR)` для `VK_A`…`VK_Z`. Его нет в исходниках (это WinAPI), он дан по памяти и подтверждён только косвенно кодом gpui (`keyboard.rs:162-173, 290-315`). Запускать программу было запрещено. Если на деле приходит буква раскладки, то в русской раскладке работает только Ctrl+F (`ui/frame.rs:255`), а Ctrl+L, все сочетания оформления и F в просмотре не работают. Проверяется за минуту: нажать Ctrl+B в поле ввода при русской раскладке.
2. **Поле ввода эталона: сверено с `lib_ui` (коммит 606f5420).** Записанное по памяти подтвердилось во всех строках (уточнено одно: история прокручивается в `Ui::ElasticScroll`, а не в `Ui::ScrollArea`): сочетания оформления (`input_field.h:41-47`), перенос строки по Ctrl+Enter в режиме «Enter» и отправка по Ctrl+Shift+Enter (`input_field.cpp:4622-4636`), отсутствие Ctrl+Shift+K, клавиши меню (`menu.cpp:332-361`, `popup_menu.cpp:680-703`) и Esc в окошках (`box_layer_widget.cpp:514-520`) подтвердились. Нашлось то, чего в таблице не было, и добавлено строками: Ctrl+Shift+D (дата), переход курсора в начало и конец текста с крайней строки, выход из цитаты и блока кода стрелкой, тройным Enter и Backspace, откат автозамены по Backspace, меню поля с клавиатуры, клик по шапке блока кода и стрелке цитаты, системное меню по правой кнопке на заголовке, закрытие окошка кликом мимо. Остаётся оговорка: сочетания правки текста (Ctrl+A, Ctrl+←, Shift+Home и подобные) lib_ui не задаёт, а передаёт в `QTextEdit` (`input_field.cpp:4769`); они названы по стандартному поведению Qt, исходников которого в копии эталона нет.
3. **Клавиша полноэкранного режима окна** (`core/application.cpp:751`): проверка лежит в `lib_base` (не скачан). По памяти она действует только на macOS, поэтому строка помечена «не применимо».
4. **Space в групповом звонке.** В коде условие стоит как `_call->rtmp() && …` (`calls/group/calls_group_panel.cpp:390`), то есть push-to-talk пробелом включён для трансляций. Возможно, для обычных видеочатов действует только глобальное сочетание.
5. **Enter в поиске по чату в эталоне** только запускает поиск (`history_view_compose_search.cpp:419`); README Rustgram обещал «Enter и стрелки переходят между найденным», но стрелок в коде нет: в однострочном поле ↑ и ↓ двигают курсор (`kit/input.rs:815-816`). Теперь Enter ищет заново, листают F3 и Shift+F3, README исправлен.
6. **Порядок обработки в gpui.** Действия по привязкам идут раньше слушателей клавиш (`gpui-0.3.0/src/window.rs:7176-7190`), но привязки пропускаются, когда поле предпочитает ввод символа (`InputPreference`, та же функция). Для сочетаний с AltGr это может дать отличия, не проверено.
7. **Ctrl+F при открытой статье** (`ui/frame.rs:255-259`) и **Ctrl+L при открытом просмотре** (`ui/frame.rs:245-248`): похоже на недосмотр, а не на замысел.
8. **Ctrl+1…8 в эталоне** привязаны сразу к двум командам (закреплённые чаты и папки, `core/shortcuts.cpp:595-610`); какая сработает, решает обработчик: при наличии папок их обработчик регистрируется раньше (`dialogs_inner_widget.cpp:6976-7005` перед 7008-7037). Точный приоритет при равных значениях не проверялся.
9. **Сенсорный экран.** Строка про касания поставлена как «нет», но Windows сама превращает касания в события мыши, так что простые нажатия работают.
10. **Объём L у строк про отдельные окна, предпросмотр чата, редактор фото, «картинку в картинке»** относится к самим подсистемам (они из других областей сверки); сами сочетания и клики после их появления малы.
