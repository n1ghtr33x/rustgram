# 09. Аудит архитектуры Rustgram

Объект: `D:\MyProjects\RustGram\.claude\worktrees\parity-dd0b88`, ветка `claude/parity-dd0b88`, коммит `72d161a`. 168 файлов `.rs` в `src` + `build.rs`, 67 632 строки (`git ls-files '*.rs' | xargs wc -l`).
Метод: только чтение (grep, sed, awk, скрипты на Python по `git ls-files`). `cargo` и программу не запускал, код не менял (`git status --short` пуст). Исходники GPUI 0.3.0 читал в `~/.cargo/registry`. Всё, что сказано о поведении при запуске, выведено из кода и помечено «по коду».

## 0. Главное

1. Лишнего кода почти нет: 0 мёртвых функций, 1 трейт с двумя реализациями, 21 зависимость, все используются. Упрощать нечего, кроме мелочей из раздела 1.
2. Мешает не лишнее, а устройство. `ui::Rustgram` это одновременно данные аккаунта, состояние одного открытого чата и все слои окна: 145 полей, 1053 метода в 123 файлах. Из этого следуют три вещи:
   - чат в отдельном окне без разделения состояния сделать нельзя (3.B4);
   - переход «старая страница уезжает, новая приезжает», как в эталоне, тоже нельзя: второго чата в памяти вида нет (3.B7);
   - три агента будут сталкиваться в одних и тех же 9 файлах-реестрах на каждой фиче (3.A1).
3. Правило из ARCHITECTURE.md «TDLib отдельно от вида» в коде не действует: `tdlib_rs` подключён в 93 файлах из 154 вне `src/telegram`; из 411 разных функций TDLib, которые вызывает программа, 369 вызываются вне «моста», а 344 только там.
4. Каждый worktree при обычном запуске (без `--demo`) по коду берёт данные из основной папки `D:\MyProjects\RustGram`, если там лежит `config.toml` (3.A2), а собрать программу в свежем worktree нельзя, пока не скачан `ntgcalls.lib` (3.A3).
5. Масштаб, язык, светлая и свои темы: готовой опоры нет ни для одного. Размеры это 1704 числа в `px(...)`, строки это 3032 русских литерала в 127 файлах, тема это два статических набора и один `bool`.
6. Клавиши: одного места нет. Вопрос про буквы в русской раскладке решается одним запуском (2.3), от ответа зависит объём работы.

## 1. Ponytail-аудит: что убрать или упростить

1. `delete:` `stats.html`, 592 543 байта в корне, на него нет ни одной ссылки (`git grep stats.html` пусто). Замена: ничего. [stats.html]
2. `native:` ручное сопоставление клавиш строками и ручной учёт раскладки (`"f" | "а"`). В GPUI уже есть `KeyBinding::load(.., use_key_equivalents = true, .., cx)` и `cx.on_keyboard_layout_change`. [src/ui/frame.rs:255, src/app/keys.rs:28, src/media/viewer.rs:224]
3. `reuse:` `self.td.as_ref().map(|td| td.client)` написано 174 раза в 61 файле. Есть `self.client()`, им уже пользуются 98 раз. [src/telegram/requests.rs:280]
4. `reuse:` 8 раз `std::env::args().any(|arg| arg == "--x")`. Замыкание `said("--x")` объявлено выше и видно в этом месте. [src/main.rs:124-179]
5. `delete:` `assets/fonts/OpenSans-SemiBoldItalic.ttf`, 144 376 байт, в `add_fonts` не подключён (src/main.rs:84-88). Для паритета вернее подключить одной строкой, чем удалять: жирный курсив в сообщениях есть.
6. `delete:` 8 значков по 3 размера (24 PNG, 27 820 байт) без упоминаний в `src`: `info_information`, `menu_admin_promote`, `menu_groups`, `menu_mute_for`, `menu_reschedule`, `menu_signed`, `player_player_minimize`, `recorded_delete`. При курсе на паритет не трогать, понадобятся. [assets/icons]
7. `shrink:` строка `eprintln!("TDLib: {} {}", error.code, error.message)` повторена 96 раз в 54 файлах. Не трогать: замена функцией экономит ноль строк.

Проверено и оставлено как есть:
- Общий помощник `attempt()` (src/telegram/td/mod.rs:256) используется 82 раза; точных его копий в коде нет (проверял регулярным выражением по всему `src`). Остальные 50 мест с «записать ошибку и показать» откатывают своё состояние, это не дубли.
- Свои разборщики `ключ = значение` (config.toml, layout.txt, accounts.txt) и своя арифметика дат короче, чем новая зависимость.
- Трейт один: `Row` (src/stickers/panel_find.rs:151), реализаций две.
- Функций без вызовов 10, все это методы `EntityInputHandler` для GPUI или помощники под `#[cfg(test)]`.
- `windows-core` в `src` не упоминается, но нужен макросу `implement` (комментарий в Cargo.toml).

net: -66 строк (-592 КБ), -0 зависимостей.

## 2. Факты

### 2.1. `ui::Rustgram`

| Что | Число | Чем считал |
|---|---|---|
| Структура | src/ui/mod.rs:220-449, 145 полей (140 `pub`) | `sed -n '220,449p' src/ui/mod.rs \| grep -cE '^\s+(pub )?[a-z_0-9]+: '` |
| Инициализатор в `new()` | src/ui/mod.rs:531-677, 147 строк | чтение |
| Файлов с `impl Rustgram` | 123 из 168 (125 блоков) | `grep -rlE '^\s*impl Rustgram\b' src \| wc -l` |
| Методов | 1053, из них 769 `pub` | awk: `fn` с отступом 4 внутри `impl Rustgram {` |
| Строк с `self.selected` | 149 в 57 файлах | `grep -rE "(self\|this\|app)\.selected\b"` без `kit/input.rs`, где `selected` это выделение текста |
| То же для `dialog`, `thread`, `composer` | 81 в 42, 68 в 25, 54 в 23 | так же |

По папкам (файлов с `impl Rustgram`): messages 24, chats 15, groups 9, settings 9, telegram 9, app 8, people 8, ui 8, calls 7, media 7, stickers 5, bots 4, stories 4, kit 3, search 3.

### 2.2. TDLib вне `src/telegram`

| Что | Вне telegram | Внутри telegram |
|---|---|---|
| Файлов с `tdlib_rs` | 93 из 154 | 12 из 14 (`model.rs` чист) |
| Строк с вызовом `functions::...` | 436 | 75 |
| Разных функций TDLib | 369 (из них 344 больше нигде) | 67 |
| Всего разных функций TDLib в программе | 411 | |
| Разных типов TDLib (`enums::`, `types::`) | 385 (193 + 192) | не считал |

Команды: `grep -rl tdlib_rs src | grep -v '^src/telegram/' | wc -l`; `grep -rohE '\bfunctions::[a-z_0-9]+' <файлы> | sort -u | wc -l`; типы считал скриптом по `use tdlib_rs::{...}` и встроенным путям.

Типы TDLib, которые лежат в состоянии и читаются прямо при отрисовке:

| Где | Тип TDLib |
|---|---|
| src/ui/mod.rs:241 `Rustgram.reaction_alerts` | `types::ReactionNotificationSettings` |
| src/settings/window/mod.rs:211-232 `Settings` | `ScopeNotificationSettings`, `UserPrivacySettingRule`, `Session`, `PasswordState`, `ArchiveChatListSettings`, `Birthdate`, `RecommendedChatFolder`, `ConnectedWebsite` |
| src/kit/boxes.rs:117, :164 `Dialog::Audience`, `Dialog::UseProxy` | `enums::StoryPrivacySettings`, `types::Proxy` |
| src/groups/manage/mod.rs:181, :189, :226-227 | `ChatPermissions`, `ChatMemberStatus`, `ChatAdministratorRights` |
| src/groups/boosts.rs:13 | `ChatBoostStatus` |
| src/bots/pay.rs:21, :88 | `InputInvoice`, `PaymentForm` |
| src/chats/folders.rs:42, src/chats/forum.rs:50 | `ChatFolder`, `ChatNotificationSettings` |
| src/settings/proxies.rs:58 | `Vec<AddedProxy>` |
| src/stories/story.rs:54 | `StoryPrivacySettings` |
| src/search/global.rs:62, src/messages/effects.rs:27, src/groups/journal.rs:67 | `PublicPostSearchLimits`, `File`, `ReactionType` |
| src/calls/group_call.rs:209, src/calls/link_call.rs:47 | `InputGroupCall` |

Пример отрисовки прямо из TDLib: `sessions_page` читает `session.device_model, session.platform, session.system_version` (src/settings/window/privacy.rs:601-617).

### 2.3. Клавиши

Одного места сопоставления нет. Сейчас так:

| Место | Что |
|---|---|
| src/kit/input.rs:35-70 | 29 `KeyBinding::new` для поля ввода, действия GPUI |
| src/ui/frame.rs:244-322 | корневой `on_key_down`: по очереди `story_key`, `viewer_key`, `chat_key`, Ctrl+F, цепочка Esc на 57 строк |
| src/app/keys.rs:18-64 | Ctrl+L, Ctrl+Tab, Alt+стрелки, Ctrl+стрелки, Ctrl+0..9, сравнение строк |
| src/media/viewer.rs:219-227 | esc, left, right, space, `"f" \| "f11"`, `"0"` |
| src/stories/story.rs:386-394 | esc, left, right, space |
| src/kit/boxes.rs:1022, src/app/notify.rs:913, src/ui/conversation.rs:514 | Enter в окошке, Esc в уведомлении, Tab для подсказки |

Сочетаний приложения, не считая поля ввода, около 30 (Ctrl+1..9 посчитаны по одному). Команда: `grep -rnE 'keystroke\.key|key == "' src`, `grep -rn 'on_key_down\|capture_key_down' src` (4 места).

Русская раскладка учтена в одном месте из всех:

```rust
// src/ui/frame.rs:254-255
// The same key gives another letter in the Russian layout.
if keystroke.modifiers.control && matches!(keystroke.key.as_str(), "f" | "а") {
```

Ctrl+L (src/app/keys.rs:28), `"f"` в просмотре (src/media/viewer.rs:224) и все 14 буквенных привязок поля ввода написаны только латиницей.

Что говорит код GPUI 0.3.0 для Windows:
- имя клавиши берётся из `MapVirtualKeyW(vkey, MAPVK_VK_TO_CHAR)` текущей раскладки (`gpui_platform_windows-0.3.0/src/keyboard.rs:162-171`);
- привязка сравнивается с нажатием по точному совпадению строки (`gpui-0.3.0/src/platform/keystroke.rs:82-113`);
- в таблицу перевода раскладок GPUI включает только знаки и цифры, букв там нет (`CANDIDATE_VKEYS`, keyboard.rs:290-315; `get_vkey_from_key_with_us_layout`, keyboard.rs:241 и далее). То есть GPUI считает, что буквы A-Z от раскладки не зависят.

Не проверено запуском, и это надо проверить первым: вывести `event.keystroke` при Ctrl+F в русской раскладке.
- Если приходит `"f"`: буквенные сочетания уже работают, ветка `"а"` лишняя, а ломаются только сочетания на клавишах со знаками (`ctrl-shift-.` и `ctrl->` для цитаты, src/kit/input.rs:61-62: в русской раскладке там «Ю») и Shift+цифра.
- Если приходит `"а"`: в русской раскладке не работают Ctrl+C, V, X, A, B, I, U, K в поле ввода, Ctrl+L и `f` в просмотре.

В обоих случаях готовое средство есть в GPUI: `KeyBinding::load(.., use_key_equivalents = true, .., cx)` плюс перепривязка в `cx.on_keyboard_layout_change` (`gpui-0.3.0/src/keymap/binding.rs:51`, `app.rs:1434`). Оно покрывает знаки и цифры; для букв во втором случае нужна ещё таблица ЙЦУКЕН на 33 строки.

### 2.4. Размеры и масштаб

| Что | Число |
|---|---|
| Вызовов `px(` | 2189 |
| из них `px(<число>)` | 1704 в 105 файлах |
| `px(<выражение>)` | 450 |
| Констант `const X: f32` с размерами | 92 |
| `text_size(px(N))` | 79, тринадцать разных размеров от 9 до 26 |
| `rems(` | 0 |
| Чтений размеров окна и мыши как `f32` (`.as_f32()`, `event.position`) | 36 в 14 файлах и 51 |

Команды: `grep -roE '\bpx\(' src | wc -l`, `grep -roE '\bpx\(-?[0-9]+\.?[0-9]*\)' src | wc -l` и так далее.

Параметр `scale: f32` в 120 сигнатурах это не масштаб интерфейса, а плотность экрана (`window.scale_factor()`), он нужен только для растровых значков. Настройка «размер текста» (12..=20) меняет только текст сообщений (src/messages/rich.rs:41-53).

`Window::set_rem_size` не поможет: в коде нет ни одного размера в rem. Открытого способа задать свой масштаб в GPUI 0.3.0 нет: `set_scale_factor` собран только для тестов (`gpui-0.3.0/src/window.rs:3822-3824`).

Ввести масштаб можно двумя путями:
- В платформе. Умножить на свой коэффициент там, где DPI переводится в масштаб: `gpui_platform_windows-0.3.0/src/window.rs:129-131`, `events.rs:886`, `display.rs:243`. Это три строки, но в чужом крейте на 11 219 строк, который придётся держать у себя через `[patch.crates-io]`. Заодно поправить свой расчёт в src/app/notify.rs:166 и сохранённые в layout.txt размеры окна.
- В приложении. Свой `px()`, который умножает, и деление в местах, где размер приходит от окна или мыши (около 90 мест). Затрагивает 105 файлов, то есть весь интерфейс, и конфликтует со всей параллельной работой.

Оба пути не проверены запуском.

### 2.5. Строки и язык

| Что | Число |
|---|---|
| Строковых литералов с кириллицей вне тестов | 3032 в 127 файлах из 168 |
| Разных | 2220 |
| С подстановками `{}` | 284 |
| Вызовов `plural(` (три русские формы, src/telegram/model.rs:755) | 50 строк |

По папкам: telegram 488, groups 485, settings 413, messages 310, chats 247, calls 217, kit 194, people 168. Считал скриптом: литералы `"..."` с `[А-Яа-яЁё]`, строки комментариев и модули `tests` отброшены.

Русский текст попадает в данные ещё при разборе ответа TDLib, до отрисовки:

```rust
// src/telegram/td/content.rs:24, :34
UserStatus::Online(_) => (true, "в сети".into()),
UserStatus::Recently(_) => (false, "был(а) недавно".into()),
```

Так же: `Media.label` («Фотография»), подпись времени `format!("изменено {time}")` (src/telegram/model.rs:415), 134 строки служебных сообщений в src/telegram/events.rs, названия месяцев (model.rs:766), единицы «КБ», «МБ» (model.rs:682-688). Языковых пакетов TDLib в коде нет (`grep -rn 'language_pack\|localization_target' src` пусто), язык системы для TDLib задан строкой `"ru"` (src/telegram/td/signing.rs:51).

Что это значит: выбор языка это замена 3032 литералов на ключи, а не настройка. Смена языка без перезапуска потребует ещё и заново собрать всё, что уже лежит в `Chat`, `Message`, `Person` строками. Готовый источник переводов есть: TDLib отдаёт языковые пакеты Telegram Desktop (`getLanguagePackStrings`, цель `tdesktop`) с формами множественного числа; они же дают дословное совпадение строк с эталоном.

### 2.6. Темы

- Палитры: `assets/themes/base.palette` (587 записей, светлая), `night.tdesktop-theme` (467), `claude.tdesktop-theme` (171). В исходниках используется 165 имён цветов, из них 141 переопределено темой Claude.
- Наборов два, оба статические, выбор одним `bool`:

```rust
// src/kit/theme.rs:22-27
static COLORS: LazyLock<Colors> = LazyLock::new(|| colors(&[BASE, NIGHT, CLAUDE]));
static BLUE: LazyLock<Colors> = LazyLock::new(|| colors(&[BASE, NIGHT, CHAT]));
pub static USE_BLUE: AtomicBool = AtomicBool::new(false);
```

- Умолчание это Claude: флаг `night_theme` в layout.txt пишется, только когда включён (src/app/layout.rs:39, :126-129). В настройках два пункта (src/settings/window/main_page.rs:292-293).
- Облик Claude отличается от Telegram только палитрой: веток по теме в коде нет (`grep -rni claude src` находит только theme.rs и подпись в настройках).
- Цветов вне темы 22 (`gpui::black()`, `gpui::white()`), почти все это затемнение поверх фото и видео, светлой теме не мешают.

Что мешает светлой теме и своим темам:
1. Третьего варианта некуда записать: `bool` и два `LazyLock`. Нужен перечень и набор, который можно заменить во время работы.
2. Двух используемых имён нет в `base.palette`: `chatBg` и `emojiIconFgActive`. `c()` на неизвестном имени падает (src/kit/theme.rs:62-68).
3. Тесты привязаны к Claude как к умолчанию: `themes_override_each_other_and_references_resolve` ждёт `windowBg == 0x262624` (theme.rs:151-157), `nothing_blue_is_left` проверяет `COLORS` (theme.rs:170-184), `text_is_readable` считает контраст только для набора по умолчанию (theme.rs:199).
4. Файл `.tdesktop-theme` у Telegram бывает архивом zip с палитрой и фоном. `parse` читает только текст (theme.rs:37-48), разбора zip в зависимостях нет.
5. Значки красятся заранее и кладутся в кэш по цвету без вытеснения (src/kit/icons.rs:13-16, :31). Смена темы оставляет старые копии; плавная смена цвета значка создавала бы копию на каждый кадр.

### 2.7. Окна

Окон два вида: главное (src/main.rs:118, корень `accounts::Shell`) и уведомления (src/app/notify.rs:314, свой вид `Popup`, `WindowKind::PopUp`, поверх всех через `SetWindowPos(HWND_TOPMOST)`, notify.rs:159-190). Просмотр фото и видео, истории, меню и окошки рисуются слоями внутри главного окна (src/ui/frame.rs:344-373, 30 слоёв).

В GPUI 0.3.0 нужное для новых окон есть: `WindowKind::PopUp`, `Floating`, `AnchoredPopup`, `start_window_move`, `start_window_resize` (`gpui-0.3.0/src/platform.rs:3067-3084`, `window.rs:3164, 3696`). Мешает устройство состояния, см. 3.B4 и 3.B5.

### 2.8. Анимации

`src/kit/anim.rs`, 397 строк. Что есть: две длительности (`QUICK = 150`, `USUAL = 220`, anim.rs:22-24), одна кривая (`ease`, кубическое замедление, anim.rs:58-60), `show` (появление), `Ghost` (уход), `Tween` (ширина колонки), `fold` и `spring` (пружина GPUI), `ripple`, `grow` и `shrink` для строк списка, `dots`.

Использование: `anim::show` 16 раз в 4 файлах, `anim::ripple` 14 раз в 7 файлах, при 573 `on_click` и 95 `.hover(` (смена цвета мгновенная).

Чего не хватает для переходов эталона:
1. Уход всегда линейный и всегда 150 мс: `let gone = part(now.duration_since(since), QUICK)` (anim.rs:126). Задать свою длительность или кривую нельзя.
2. Кривых эталона нет (`linear`, `sineInOut`, `easeOutCirc`, `easeOutBack` и другие), длительностей по стилям тоже.
3. Волна от нажатия с постоянными числами: 450 мс, 0,35 с, цвет `windowFg` с прозрачностью 9% (anim.rs:238-255). В эталоне у каждой кнопки свой цвет и свои длительности.
4. Плавной смены цвета под мышью нет вовсе. `.hover()` в GPUI мгновенный; нужен свой элемент с состоянием, как сделан `ripple`.
5. Сдвиг двух страниц сразу невозможен: вид рисует только текущее состояние. Сейчас новая страница въезжает на 60 пикселей, старая исчезает сразу (src/ui/frame.rs:104-106).
6. Масштаб и поворот произвольного элемента в GPUI 0.3.0 есть только у `svg` (`gpui-0.3.0/src/elements/svg.rs:69`). Картинке можно менять размер, блоку с содержимым нельзя.
7. Уход каждого слоя регистрируется руками в двух общих файлах: поле в `Ghosts` (src/ui/mod.rs:154-172, 17 полей) и вызов `draw!` (src/ui/frame.rs:141-232).

### 2.9. Пример `--demo`

- Вход: `show_demo` (src/ui/demo.rs:26-123) заполняет поля `Rustgram` готовыми значениями.
- Данные: функция `demo()` и её окружение в src/telegram/model.rs:791-1298, около 500 строк из 1393, 11 чатов.
- Помощников `*demo*` 40 в 28 файлах, слово `demo` встречается в 45 файлах.
- Ключи командной строки: 16 для примера, разбираются в src/main.rs (15 обращений к `std::env::args()`) и в src/ui/demo.rs:98, :103.
- Каждый метод с запросом обязан иметь ветку «без сети»: 55 проверок `td.is_none()/is_some()`, 25 `let Some(td) = ...`, 98 `self.client()`.
- Запись на диск в примере изолирована: layout.txt не сохраняется (src/app/layout.rs:236), страницы ботов пишут в `%TEMP%\rustgram-web-demo` (src/bots/webapp.rs:209), значка в трее и проверки единственного экземпляра нет (src/main.rs:68).

Насколько легко добавлять: показать новый вид сообщения просто (ещё одна строка `msg(...)`). Трудности:
1. Номера сообщений выдаёт один счётчик на все чаты, а свойства навешиваются по индексам:

```rust
// src/telegram/model.rs:937-939, :968-969
let mut next = 0;
...
    next += 1;
...
mark(&mut anya.messages[5], "🔥", Kind::Custom(DEMO_EMOJI));
anya.messages[6].reply = Some(anya.messages[5].as_reply());
```

   Вставка сообщения в середину сдвигает 29 таких индексов и номера во всех следующих чатах. Два агента, добавившие по сообщению в разные чаты, сольются без конфликта текста и сломают друг другу пример.
2. Номера чатов и людей записаны числами в разных файлах: `join_room(12)` (src/main.rs:159), `[3, 13]` (src/ui/demo.rs:51, :112), `typing.show(12, ...)` (demo.rs:90), `101` (demo.rs:93), `120` (demo.rs:62).
3. Файлы примера ищутся через `td::root()`, а не в своём worktree (src/ui/demo.rs:68), см. 3.A2.
4. Новый ключ это правка src/main.rs, общего для всех.
5. Сценариев нет: пример показывает состояние, а нажатия надо делать руками или через управление экраном. Снимка окна из программы нет.

### 2.10. Тесты

- 274 `#[test]` в 112 файлах, все внутри исходников в `#[cfg(test)] mod tests`. Папки `tests/` нет. Команда: `grep -rn '#\[test\]' src | wc -l`.
- По папкам: messages 51, media 31, chats 30, calls 29, telegram 26, app 19, kit 16, groups 16, settings 13, people 12, stickers 8, bots 8, search 7, stories 6, ui 2.
- Тестов GPUI нет (`grep -rn 'gpui::test\|TestAppContext' src` пусто). Проверяются чистые функции; отрисовка и поведение окна не проверяются ничем.
- Три теста читают все исходники: буфер обмена только через `hidden.rs` (src/app/hidden.rs:76), каждое имя цвета существует (src/kit/theme.rs:233), синего не осталось (theme.rs:170).

9 пропускаемых (`grep -rn '#\[ignore' -A 3 src`):

| Тест | Причина |
|---|---|
| src/app/notify.rs:956 `windows_knows_the_sound` | нужна звуковая карта |
| src/calls/call.rs:1183 `two_helpers_hear_each_other` | нужна собранная программа |
| src/calls/call_clean.rs:216 `real_words_survive` | нужны записи, `RUSTGRAM_VOICES` |
| src/calls/computer_sound.rs:172 `own_sound_is_heard_or_left_out` | нужен динамик, `RUSTGRAM_SPEAKER` |
| src/media/motion.rs:763 `write_demo_files` | перезаписывает `assets/demo` |
| src/media/motion.rs:816 `sample` | нужен файл, `RUSTGRAM_SAMPLE` |
| src/media/player.rs:383 `sample` | нужен файл |
| src/media/record.rs:737 `microphone_opens` | нужен микрофон |
| src/media/voice.rs:205 `sample` | нужен файл, `RUSTGRAM_SAMPLE` и `RUSTGRAM_WAV` |

`write_demo_files` это не проверка, а генератор отслеживаемых файлов. Запуск с `--include-ignored` или `--ignored` перепишет `assets/demo`, остальные восемь упадут без оборудования, файлов или переменных окружения.

### 2.11. Clippy

Файл готов: 36 предупреждений, 0 ошибок, сборка проверки 2 мин 28 с. Предупреждений компилятора нет (`#[allow(dead_code)]` один на всю программу, src/calls/call.rs:149).

| Сколько | Что | Где |
|---|---|---|
| 9 | `chunks_exact` с постоянным размером | calls/call_clean.rs:65, call_sound.rs:114, 239, 254, 256, computer_sound.rs:135, media/player.rs:293, record.rs:353, video.rs:306 |
| 4 | слишком сложный тип | calls/group_view.rs:601, kit/icons.rs:16, messages/format.rs:68, ui/conversation.rs:76 |
| 4 | `Some(x).filter(\|_\| ...)` | chats/folders.rs:556, messages/forward.rs:82, stickers/sets.rs:57, ui/message_menu.rs:138 |
| 3 | обновление структуры без эффекта | kit/anim.rs:244, 344, 359 |
| 3 | пересекающиеся диапазоны в `match` | messages/interact.rs:69, settings/account.rs:248, telegram/model.rs:687 |
| 3 | большая разница вариантов перечисления | media/motion.rs:429, telegram/deep.rs:17, ui/mod.rs:77 (`Row`, 1056 байт) |
| 2 | `Iterator::last` на двустороннем итераторе | app/accounts.rs:67, messages/dates.rs:285 |
| 2 | слишком много аргументов | bots/webapp.rs:298 (8), ui/chat_list.rs:605 (9) |
| 6 | по одному: лишнее замыкание, лишнее приведение `u64`, имя `from_*` и `to_*`, `get().is_none()`, `bool::then` | app/layout.rs:181, ui/frame.rs:229, kit/input.rs:457, messages/history.rs:504, chats/recent.rs:217, chats/drafts.rs:60 |

Все стилевые. Пересекающиеся диапазоны написаны намеренно, с опорой на порядок веток, ошибки в них нет. Автоматически правятся 14.

## 3. Что мешает переносу или приводит к ошибкам

### A. Параллельная работа трёх агентов

**A1. Девять файлов-реестров, которые правит каждая фича.**

| Файл | Что туда добавляется | Размер реестра |
|---|---|---|
| src/ui/mod.rs | поле состояния (:220-449) и его начальное значение (:531-677), два места в одном файле | 145 полей |
| src/ui/frame.rs | слой окна (:344-373), уход слоя `draw!` (:141-232), клавиши и цепочка Esc (:244-322) | 30 слоёв |
| src/ui/opening.rs | сброс состояния при смене чата (:17-62) | около 25 полей сбрасываются руками |
| src/kit/boxes.rs | вариант `Dialog` (:24), ветка `confirm` (:321), ветка `render_dialog` (:518) | около 90 вариантов, 404 упоминания в 68 файлах |
| src/telegram/td/updates.rs | ветка `on_update` | 85 веток |
| src/telegram/td/content.rs | новый вид сообщения | 80 упоминаний `MessageContent::` |
| src/telegram/model.rs | тип данных и данные примера | 1393 строки |
| src/main.rs | ключ командной строки | 16 ключей примера |
| assets/themes/claude.tdesktop-theme | переопределение каждого нового синего цвета, иначе падает `nothing_blue_is_left` | 171 запись |

Пример реестра, который легко забыть:

```rust
// src/ui/opening.rs:28-37
self.selected = to;
self.thread = thread;
self.restore_draft(cx);
self.menu = None;
self.chat_menu = None;
self.field_menu = None;
self.panel.open = false;
self.photos.clear();
(self.as_files, self.veil) = (false, false);
self.commands_open = None;
```

Новое поле, относящееся к открытому чату, надо не забыть сбросить здесь; иначе оно переедет в следующий чат. Компилятор об этом не скажет.

Отдельная ловушка: по правилу ARCHITECTURE.md имена всех 1053 методов лежат в одном пространстве. Если два агента в разных файлах назовут метод одинаково, git сольёт ветки без конфликта, а сборка упадёт с E0592 уже после слияния.

**A2. Все worktree при обычном запуске берут данные основной папки (по коду).**

```rust
// src/telegram/td/mod.rs:69-74
pub fn root() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    let found = exe.ancestors().skip(1).find(|dir| dir.join("config.toml").exists());
    found.map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")), PathBuf::from)
}
```

Программа из `...\.claude\worktrees\X\target\debug` идёт вверх по папкам. В worktree `config.toml` нет (он в `.gitignore`), и поиск доходит до `D:\MyProjects\RustGram`. Если там лежит `config.toml` (наличие не проверял, читать ту папку запрещено), то от `root()` зависят: база TDLib (`tdlib-data*`, td/mod.rs:78), `layout.txt` (src/app/layout.rs:85), `accounts.txt` (src/app/accounts.rs:52), `web-data*` (src/bots/webapp.rs:210), `rustgram.log` (src/app/tray.rs:336) и `assets/demo` (src/ui/demo.rs:68).

Следствия:
- При этом условии запуск без `--demo` из любого worktree открывает настоящий аккаунт пользователя и его настройки.
- Файл примера, добавленный агентом в свой `assets/demo`, программа не увидит: она смотрит в основную папку. Тест src/settings/account.rs:1723 читает оттуда же.
- Переменная `RUSTGRAM_LAYOUT` уводит только layout.txt (layout.rs:20, :83-86).

**A3. Свежий worktree не собирается до конца.** `vendor/ntgcalls/lib/ntgcalls.lib` не хранится в git (`.gitignore:12`), в этом worktree папки `vendor/ntgcalls/lib` нет. `cargo check` и `cargo clippy` проходят (файл с предупреждениями получен), а `cargo build`, `cargo run` и `cargo test` по коду упадут на компоновке, пока в каждом worktree не выполнен `vendor\ntgcalls\fetch.ps1` (скачивает архив с GitHub и сверяет SHA-256) или файл не скопирован из основной папки. Запуском не проверено.

**A4. Обычный запуск один на компьютер.** Именованный мьютекс `Local\Rustgram` (src/app/tray.rs:69): вторая копия будит первую и выходит (src/main.rs:69-71). Если у пользователя открыт установленный Rustgram, агент, запустивший сборку без `--demo`, увидит окно пользователя, а не своё. В примере проверки нет, пока не указан `--tray` (main.rs:68). Параллельно проверять можно только `--demo`.

**A5. Данные примера ломаются без конфликта текста.** См. 2.9, пункты 1 и 2.

**A6. Опасный ключ тестов.** `cargo test -- --include-ignored` перепишет `assets/demo` (2.10).

### B. Требуемые функции

**B1. Telegram Desktop по умолчанию, Claude на выбор, светлая и свои темы.** Смена умолчания сама по себе мала (перевернуть смысл флага), но тянет за собой три теста, привязанные к Claude, и вопрос о тех, у кого флага в layout.txt нет: сейчас у них Claude, станет Telegram. Для светлой и своих тем см. пять препятствий в 2.6. Правило «каждый новый цвет должен быть не синим в теме Claude» остаётся и превращает `claude.tdesktop-theme` в общий файл для всех агентов.

**B2. Масштаб интерфейса.** Опоры нет, см. 2.4. Путь через приложение трогает 105 файлов, поэтому его надо делать либо до параллельной работы, либо не делать вовсе и идти через платформу.

**B3. Выбор языка.** См. 2.5. Чем позже начать, тем больше литералов: каждая новая фича добавляет русские строки тем же способом.

**B4. Чат в отдельном окне.** Мешает то, что открытый чат это не объект, а россыпь полей `Rustgram`:
- по чтению кода около 40 полей описывают один открытый чат (`selected`, `thread`, `rows`, `list`, `composer`, `reply_to`, `editing`, `draft`, `finder`, `bar`, `hints`, `inline`, `glide`, `fresh`, `leaving`, `menu`, `panel`, `photos`, `caption` и другие), ещё около 25 описывают окно (слои, меню, фокус);
- отрисовка чата это метод `Rustgram`, читающий эти поля (`history`, src/ui/conversation.rs; `RowContext` копирует 23 поля на каждый кадр, conversation.rs:112-136);
- второй `Rustgram` для того же аккаунта создать нельзя: обновления клиента TDLib получает один приёмник (src/telegram/td/mod.rs:86-112), а вторая копия базы невозможна;
- `Rustgram::new(window, cx)` привязывает подписки к главному окну (src/ui/mod.rs:480-523), поле `active` одно на аккаунт (mod.rs:310), от него зависит отметка о прочтении;
- положение окна пишется в layout.txt из `observe_window_bounds` главного окна (src/app/accounts.rs:144-147).

Нужно отделить состояние открытого чата от данных аккаунта. Это правка во всех 57 файлах, где есть `self.selected`. Делать её параллельно с фичами нельзя: она конфликтует со всеми.

**B5. Видео поверх окон.** Образец отдельного окна поверх всех уже есть (уведомления, 2.7). Мешает:
- проигрыватель один на аккаунт и рисует кадр одного размера для одного потребителя: `pub type Playing = Rc<RefCell<Option<Player>>>` (src/media/playback.rs:29), `player.resize(...)` вызывается из отрисовки просмотра (src/media/viewer.rs:303);
- при смене чата видео останавливается (`self.stop_film(cx)`, src/ui/opening.rs:60);
- кадры двигает перерисовка главного окна (`Rustgram::animate`, src/ui/mod.rs:681-715); отдельному окну придётся наблюдать за `Rustgram`, как это делает `Popup` (src/app/notify.rs:290-292);
- признак «чат закрыт слоем» учитывает только просмотр и истории (src/ui/conversation.rs:114).

Это меньше, чем B4, и от B4 не зависит.

**B6. Клавиши.** См. 2.3. Пока сочетания разбросаны по шести местам со сравнением строк, каждое новое сочетание эталона это правка корневого обработчика в общем файле `frame.rs`. Цепочка Esc (frame.rs:265-321) перечисляет слои поимённо, новый слой надо вписать в неё руками.

**B7. Анимации.** См. 2.8. Пункты 1-4 это доработка `anim.rs` на месте. Пункт 5 (сдвиг двух страниц) упирается в то же, что и B4: в памяти вида один чат, а снимка поддерева в картинку в GPUI 0.3.0 нет. Пункт 6 это ограничение библиотеки.

**B8. Значки.** `icon()` падает при отрисовке, если имени нет (`panic!("missing icon {name}")`, src/kit/icons.rs:39). Для цветов есть тест по исходникам, для значков нет: опечатка в имени уронит программу в тот момент, когда значок впервые окажется на экране. Тест цветов видит только вызовы вида `c("имя")` (src/kit/theme.rs:235); имя, переданное через переменную, он не проверит.

### C. Документы расходятся с кодом

- ARCHITECTURE.md: «Окна рисуют типы из `telegram/model.rs`». По факту см. 2.2. Агент, который примет правило за действующее, будет искать разбор в `td/content.rs`, а он в 93 файлах.
- ARCHITECTURE.md: `kit` назван «общими деталями», но `kit/boxes.rs` зависит от `messages`, `chats`, `calls`, `app` (src/kit/boxes.rs:3-16) и содержит `impl Rustgram`.
- README.md называет `src/settings/window.rs` и `src/groups/manage.rs`; сейчас это папки.

## 4. Что я решил сам и что не проверено

- Наличие `config.toml` в `D:\MyProjects\RustGram` не проверял (папка под запретом). Пункт A2 верен, только если файл там есть.
- Ничего не запускал. Не проверены запуском: поведение букв в русской раскладке (2.3), сбой компоновки без `ntgcalls.lib` (A3), оба пути масштаба (2.4).
- Число методов (1053) и число полей «одного чата» (около 40) получены скриптом и чтением, а не компилятором; точность до нескольких единиц.
- Предупреждения clippy взял из готового файла, сам clippy не запускал.
- Производительность (список чатов рисуется целиком, `chat(id)` это линейный поиск в 257 местах, `c()` ищет цвет по строке) в отчёт не включал: это вне правил ponytail-аудита и не мешает переносу напрямую.
- Оценки сроков и порядка работ не давал, это дело планировщика.
