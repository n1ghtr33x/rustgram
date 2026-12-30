"""Writes the rows of the table: rows.py branch|full"""
import re, sys
from ed import ROOT
full = sys.argv[1] == "full"
def line(ref):
    name, words = ref.split("::", 1)
    text = open(ROOT + "src\\" + name.replace("/", "\\"), encoding="utf-8").read().split("\n")
    found = [i for i, l in enumerate(text, 1) if words in l]
    if not found: sys.exit(f"nothing like {words!r} in {name}")
    return name, found[0]
def refs(*all):
    out, last = [], None
    for ref in all:
        name, n = line(ref)
        out.append(f":{n}" if name == last else f"{name}:{n}")
        last = name
    text = out[0]
    for i, part in enumerate(out[1:], 1):
        text += (", " if part[0] == ":" else "; ") + part
    return text
E = "есть"; P = "частично"
rows = {
 "Поворот на 90° (кнопка)": (refs("media/viewer.rs::fn turns_of", "media/viewer.rs::struct Spun"), E, "–", "–"),
 "«Показать все фото/файлы» (переход в общие медиа)": (refs("media/viewer_menu.rs::fn viewer_show_all", "people/media.rs::pub fn open_section"), E, "–", "–"),
 "Стикеры, прикреплённые к фото": (refs("media/viewer_more.rs::fn viewer_stickers"), P, "если к фото приложено несколько наборов, открывается первый, а не их список", "S"),
 "Подпись под медиа": (refs("media/viewer.rs::cut_to(", "media/viewer_more.rs::fn cut_to"), E, "–", "–"),
 "Картинка, отправленная файлом, открывается в просмотре": (refs("media/viewer.rs::fn picture_file", "media/viewer_more.rs::fn view_file_comes", "media/viewer_list.rs::Sort::Files =>", "media/playback.rs::fn file_press"), E, "–", "–"),
 "Исчезающие фото и видео (с таймером)": (refs("media/viewer.rs::viewer_once_tip", "media/viewer_more.rs::fn viewer_once_tip"), E, "–", "–"),
 "Выбор качества видео": (refs("media/viewer_quality.rs::fn of", "media/viewer_quality.rs::fn viewer_quality"), P, "«Авто» всегда играет видео таким, каким его отправили: под скорость сети качество само не меняется", "S"),
 "Главы (отметки времени) на полосе, Alt+←/→": (refs("media/viewer_film.rs::CrossFadeLabel"), E, "–", "–"),
 "Стикеры и эмодзи на фото": (refs("editor/stickers.rs::fn picker_strip", "editor/stickers.rs::fn picker_find", "editor/stickers.rs::fn sticker_put"), P, "движущийся стикер ложится одним кадром", "S"),
 "Раздел «Опросы»": ("–", "нет", "раздел и фильтр; TDLib 1.8.61 искать опросы не умеет: среди searchMessagesFilter* такого нет", "S"),
 "Масштаб сетки": (refs("people/media.rs::fn media_zoom", "people/media.rs::fn media_wheel"), P, "плитки встают на новые места сразу, а не проступают за 200 мс", "S"),
 "Отдельно голосовые и отдельно кружки": (refs("people/media.rs::fn turned", "people/media.rs::fn media_spoken"), E, "–", "–"),
}
if full:
    rows |= {
 "Поделиться видео с отметкой времени": (refs("media/viewer_more.rs::fn viewer_share_moment", "messages/forward.rs::replace_video_start_timestamp"), E, "–", "–"),
 "Создать стикер из открытого фото": (refs("media/viewer_more.rs::fn viewer_make_sticker", "stickers/sticker_maker.rs::fn sticker_of_picture"), P, "стикер делается из всей картинки: нет редактора перед созданием (обрезка по форме, рисование)", "M"),
 "Просмотр фото профиля с листанием": (refs("media/viewer_more.rs::fn viewer_set_main", "media/viewer_more.rs::fn viewer_ask_delete_photo", "media/viewer_more.rs::fn viewer_report_photo", "media/viewer_more.rs::fn viewer_adds_photos", "messages/about.rs::fn report_photo"), E, "–", "–"),
 "Фото из превью ссылки и Instant View в просмотре": (refs("media/viewer_more.rs::fn view_page_pictures", "media/viewer_more.rs::fn view_article_picture", "messages/previews.rs::fn shows_picture"), P, "видео из альбома за ссылкой не листаются, они открываются вместе со страницей", "S"),
 "Реклама в видео": (refs("media/viewer_ads.rs::fn viewer_ask_ads", "media/viewer_ads.rs::fn viewer_ads(", "messages/about.rs::fn report_ad"), E, "–", "–"),
 "Расшифровка голосовых и кружков": (refs("media/speech.rs::pub fn button(", "media/speech.rs::fn round_button", "media/speech.rs::pub fn words("), E, "–", "–"),
 "Одноразовые голосовые и кружки": (refs("media/once.rs::fn once_layer", "media/once.rs::fn once_begins"), P, "у одноразового кружка в чате нет значка огня, и он не размыт", "S"),
 "Видео: обрезка по времени, качество, без звука, в GIF": (refs("editor/film.rs::fn editor_open_film", "editor/film.rs::fn timeline", "editor/film.rs::fn qualities", "media/recode.rs::pub fn recode"), P, "нет обрезки кадра, поворота и отражения, выбора обложки, увеличения полосы времени; видео готовится по «Готово» в редакторе, а не в сообщении", "M"),
    }
path = ROOT + "docs\\parity\\03-media.md"
raw = open(path, "rb").read().decode("utf-8")
end = "\r\n" if "\r\n" in raw else "\n"
lines = raw.split(end)
for name, (where, status, lacks, size) in rows.items():
    at = [i for i, l in enumerate(lines) if l.startswith(f"| {name} |")]
    if len(at) != 1: sys.exit(f"{name}: {len(at)} rows")
    cells = lines[at[0]].split(" | ")
    assert len(cells) == 7, (name, len(cells))
    cells[2:6] = [where, status, lacks, size]
    lines[at[0]] = " | ".join(cells)
open(path, "wb").write(end.join(lines).encode("utf-8"))
print("rows", len(rows))
