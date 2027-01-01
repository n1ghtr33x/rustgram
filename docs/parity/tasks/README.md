# Задания на оставшиеся пачки

Порядок и состояние веток описаны в `docs/PARITY.md`, раздел 0.1. Здесь по файлу на задачу; числа в скобках — номера строк таблиц `docs/parity/*.md`, перед началом сверяйте их с названием строки.

| Файл | Что | Состояние |
|---|---|---|
| [safety.md](safety.md) | Вход и защита | написано, осталось проверить и влить |
| [keys2.md](keys2.md) | Клавиши и мышь, остатки | начато, ветка с WIP |
| [media2.md](media2.md) | Просмотр и общие медиа, вторая часть | начато, ветка с WIP |
| [calls2.md](calls2.md) | Звонки и видеочаты, вторая часть | написано, осталось проверить и влить |
| [gifts.md](gifts.md) | Подарки | не начато |
| [system.md](system.md) | Windows, окна, остатки настроек | не начато |
| [premium.md](premium.md) | Premium, Business, реклама в каналах | не начато |
| [rare.md](rare.md) | Редкое | не начато, берётся последним |

«Тебе отданы» в заданиях значит: эти файлы задача меняет свободно. Нужно, только если несколько задач идут сразу.

## Правила

- Сначала читается реализация эталона (файл и строки названы в таблице), потом ищется готовое в `src/kit` и соседних модулях, и только потом пишется код. Размеры, цвета, длительности и кривые берутся из `.style` и палитры эталона.
- Программу запускать только с `--demo`, `RUSTGRAM_HIDDEN=1`, `RUSTGRAM_MUTE=1` и своим файлом в `RUSTGRAM_LAYOUT` со строкой `theme = …`. Без `--demo` она найдёт настройки и войдёт в настоящий аккаунт. `--quit`, `install.ps1` и `cargo test -- --include-ignored` не запускать.
- `config.toml`, `accounts.txt`, `tdlib-data*`, `web-data*` не читать и в репозиторий не класть.
- Сборка: `NTGCALLS_LIB_DIR` указывает на папку с `ntgcalls.lib`. Папку `target` между worktree не копировать.
- `cargo fmt` на весь проект не запускать. Новая зависимость только с объяснением.
- Каждая функция видна в `--demo` без сети; нетривиальная логика оставляет тест.
- Платное: ничего не платится без нажатия в окне, где видны сумма и получатель; на настоящем аккаунте не пробовать.
- В скрытом окне не нажимать то, что открывает окна Windows (скрепка, «Сохранить как», выбор файла, папки или фото): они появляются на настоящем экране.
- Перед слиянием: `cargo test --locked`, `cargo clippy --locked` (32 предупреждения, новых быть не должно), просмотр на экране, чтение кода тем, кто его не писал; для входа, платежей и ключей ещё проверка безопасности. Затем статусы в таблицах, `tools/totals.py`, строка в журнале раздела 7.2.

## Готовые детали: сначала искать здесь

Экран: `tools/demo-run.ps1` запускает пример скрыто, `tools/act2.ps1 -Dir <папка с pid.txt> -Steps "…"` водит по нему: `click X Y; rclick; dclick; mclick; press; drag; release; move; wheel N X Y; hwheel RAW X Y TIMES; wait MS; shot name; key VK; down VK; up VK; type TEXT; win <номер или часть заголовка>; list; size W H; close`. Снимки ложатся в `<Dir>\shots`. Пока программа запущена, её exe занят: перед сборкой остановите её по PID. Сцены: `--demo` с номером чата, `--room`, `--call`, `--link`, `--notify`, `--accounts`, `--many`, `--loading`, `--loading-media`, `--touchpad`, `--enter`, `--password`.

Таблицы: `python docs/parity/tasks/tools/rows.py 03 .` печатает открытые строки таблицы, `python docs/parity/tasks/tools/totals.py` пересчитывает итоги в `docs/PARITY.md`. Обе команды запускаются из корня репозитория.

- Окошки: `self.ask(Dialog::X)`, `confirm()`, `close_box(is)`, `open_box` (для асинхронных ответов), `Boxes::kind` решает, что ложится стопкой; `kit::boxes::{label_rich, checkbox_of}`; `kit::emoji::rich` (слова между `**` полужирные).
- Подсказки: `kit::tooltip::{tip, tip_at_rest, tip_where(element, |bounds, point, window, cx| -> Option<SharedString>), date_text(&Message), long_date}`.
- Прокрутка: `kit::scroll::scrolled(id, div, |bar| bar.solid().edges())`; тени `kit::shadow::{menu, layer, button, plate}`; кольца `kit::radial::radial`; `anim::follow(id, [значения], мс, el, |el, [v]| …)`; `kit::anim::glare` для заглушек; `anim::STILL` значит «без анимаций».
- Строки настроек: `settings::window::{plain_row, row, toggle, toggle_named, choice, note, note_link, gap, head, danger, slider, switch_of, Glyph}`.
- Жест тачпада: `chats::swipe::swipe_ways(name, [влево, вправо], width, cx)`.
- Снимок окна: `kit::grab`. Файл с картинкой: `CardKind::Document { name, thumb }`.
- Слова: `t("lng_…")`, `tf`, `tn`; своих ключей нет в эталоне — `own_…` в обоих `own.*.strings` (CRLF). Готовый русский текст в коде больше не писать: при `language = en` его видно.
- Вид: у каждого цвета, названного в коде, должно быть не синее значение в `assets/themes/claude.tdesktop-theme` (тест `nothing_blue_is_left`). Имена функций, кончающиеся на `c`, со строкой в скобках путают поиск цветов в тестах.
- Весь интерфейс уже переведён: русской строки в коде быть не должно нигде, кроме данных примера и тестов. `plural` удалён, есть `tn`. `message.edited` — это время правки (0, если не правили).
- Все аккаунты живут в одном потоке: `thread_local!` и `static` только с ключом аккаунта или окна.
- `view.update` на объекте, который уже обновляется, роняет программу: `cx.defer`. `RefCell` из `RowContext` не держать занятым, когда рисуешь картинку (`ui::cell` берёт `playing`).
- Поле в окошке: `kit::field::field(&input)` (подпись и линия как у Telegram), `.low()` если у поля свой заголовок, `.before("t.me/")`, `.wrong(bool)`; поиск над списком: `kit::field::search(&input)` в обёртке `div().mx(px(-24.))`. Своих линий `border_b_2` под полями больше не рисуем.
- Перезапуск программы: `app/restart.rs` (`what_goes_on` не даёт перезапуститься посреди звонка и записи). Масштаб: `kit::scale`. Проверка орфографии: `kit::spelling`.
- Истории: `self.story`, `self.tales`, `self.albums`; окошки истории `Dialog::Story(Post { caption, task })`; пока над историей окошко, она стоит.
- Поле даты и времени: `field(&input).slim()`. Меню (`popup_of`) само прокручивается, если выше окна.
- Открыть чат с вкладками тем мимо последней вкладки (сообщение, пересылка): `open_at(chat, true, …)`; отправить в тему, которой ещё нет: `topic_first(cx, then)`.
- Деньги: одно окошко на всё — `stars::sheet` (`star_open`, `star_wait`, `Paying::begin` не даёт заплатить дважды); ничего не платится без нажатия.
