//! The folder of an export. It is marked as unfinished from its first file to
//! its last one, so what was broken off in any way, by the user, the disk or
//! the end of the program, never looks like the whole.

use super::{
    json::{self, Book},
    names,
    page::{self, About, Entry, Line, escape},
    pile::Pile,
};
use crate::kit::lang::t;
use serde_json::{Map, Value};
use std::{
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
};
use tdlib_rs::types;

/// What lies in the folder until all of it is there
pub const UNFINISHED: &str = "EXPORT_NOT_FINISHED.txt";
const PART: &str = "result.json.part";
const RESULT: &str = "result.json";
const BROKEN: &str = "result_unfinished.json";

const STYLE: &str = include_str!("../../assets/export/css/style.css");

macro_rules! images {
    ($($name:literal)*) => {
        [$(
            (concat!($name, ".png"), include_bytes!(concat!("../../assets/export/images/", $name, ".png")).as_slice()),
            (concat!($name, "@2x.png"), include_bytes!(concat!("../../assets/export/images/", $name, "@2x.png")).as_slice()),
        )*]
    };
}

const IMAGES: [(&str, &[u8]); 42] = images! {
    "back" "media_call" "media_contact" "media_file" "media_game" "media_location" "media_music" "media_photo"
    "media_shop" "media_video" "media_voice" "section_calls" "section_chats" "section_contacts" "section_frequent"
    "section_music" "section_other" "section_photos" "section_sessions" "section_stories" "section_web"
};

/// A list of an export: the name of its file, its key in the JSON, its sign
/// in the contents, its title and what is said about it
pub struct Sheet {
    pub file: &'static str,
    pub key: &'static str,
    pub sign: &'static str,
    pub title: &'static str,
    pub about: &'static str,
}

/// Who the user is: PersonalInfo
#[derive(Default)]
pub struct Me {
    pub id: i64,
    pub first: String,
    pub last: String,
    pub phone: String,
    pub username: String,
    pub bio: String,
}

/// The chat that is being written
struct Open {
    about: About,
    /// Where it lies, from the folder of the export
    folder: String,
    pages: Option<page::Book>,
    count: usize,
}

pub struct Paper {
    root: PathBuf,
    html: bool,
    json: Option<Book<io::BufWriter<fs::File>>>,
    /// Only one chat, whose pages lie in the folder itself
    single: bool,
    me: Option<Me>,
    /// The newest photo of the user
    face: Option<String>,
    /// The contents, and the lines of the list of chats
    sections: String,
    chats: Vec<String>,
    open: Option<Open>,
    /// What was read of it and is not written yet
    pile: Option<Pile>,
    pub files: usize,
    pub bytes: u64,
}

impl Paper {
    /// Makes a folder of its own in the one that the user has chosen.
    pub fn begin(place: &Path, name: &str, html: bool, json: bool, single: bool) -> io::Result<Self> {
        let root = place.join(names::free(place, name));
        // Not the folders above it: when they are gone, so is the disk.
        fs::create_dir(&root)?;
        fs::write(root.join(UNFINISHED), t("own_export_unfinished"))?;
        if html {
            for folder in ["css", "images"] {
                fs::create_dir(root.join(folder))?;
            }
            fs::write(root.join("css/style.css"), [STYLE, page::OWN_STYLE].concat())?;
            for (name, bytes) in IMAGES {
                fs::write(root.join("images").join(name), bytes)?;
            }
        }
        let mut paper = Self {
            html,
            json: None,
            single,
            me: None,
            face: None,
            sections: String::new(),
            chats: Vec::new(),
            open: None,
            pile: None,
            files: 0,
            bytes: 0,
            root,
        };
        if json {
            let mut book = Book::new(io::BufWriter::new(fs::File::create_new(paper.root.join(PART))?));
            if !single {
                book.open(None, '{')?;
                book.put(Some("about"), &t("lng_export_about_telegram").into())?;
            }
            paper.json = Some(book);
        }
        Ok(paper)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where the next chat lies, from the folder of the export
    pub fn next_chat(&self) -> String {
        if self.single { String::new() } else { format!("chats/chat_{:03}/", self.chats.len() + 1) }
    }

    /// Takes a file along. Returns where it lies, from the folder of the export.
    pub fn take(&mut self, from: &Path, folder: &str, name: &str) -> io::Result<String> {
        let place = self.root.join(folder);
        fs::create_dir_all(&place)?;
        let name = names::free(&place, name);
        let to = place.join(&name);
        match fs::copy(from, &to) {
            Ok(size) => {
                self.files += 1;
                self.bytes += size;
                crate::app::files::mark(&to, "");
                Ok(format!("{}/{name}", folder.trim_end_matches('/')))
            }
            Err(error) => {
                // Half a file is of no use to anybody.
                let _ = fs::remove_file(&to);
                Err(error)
            }
        }
    }

    pub fn personal(&mut self, me: Me) -> io::Result<()> {
        if let Some(book) = &mut self.json {
            let mut all = Map::new();
            all.insert("user_id".into(), me.id.into());
            let username = if me.username.is_empty() { String::new() } else { format!("@{}", me.username) };
            let parts = [("first_name", &me.first), ("last_name", &me.last), ("phone_number", &me.phone)];
            all.extend(parts.map(|(key, text)| (key.to_string(), text.as_str().into())));
            let rest = [("username", &username), ("bio", &me.bio)];
            all.extend(rest.into_iter().filter(|(_, text)| !text.is_empty()).map(|(key, text)| (key.to_string(), text.as_str().into())));
            book.put(Some("personal_information"), &Value::Object(all))?;
        }
        self.me = Some(me);
        Ok(())
    }

    /// The photo that stands beside the name of the user
    pub fn own_face(&mut self, path: String) {
        self.face.get_or_insert(path);
    }

    /// One of the lists: what it shows in a browser, and what it is for programs
    pub fn list(&mut self, sheet: &Sheet, rows: Vec<(String, Value)>) -> io::Result<()> {
        let (lines, values): (Vec<String>, Vec<Value>) = rows.into_iter().unzip();
        if let Some(book) = &mut self.json {
            if sheet.about.is_empty() {
                book.put(Some(sheet.key), &values.into())?;
            } else {
                book.open(Some(sheet.key), '{')?;
                book.put(Some("about"), &sheet.about.into())?;
                book.put(Some("list"), &values.into())?;
                book.close()?;
            }
        }
        if self.html && !lines.is_empty() {
            self.list_page(sheet, &lines)?;
        }
        Ok(())
    }

    fn list_page(&mut self, sheet: &Sheet, lines: &[String]) -> io::Result<()> {
        let file = format!("lists/{}.html", sheet.file);
        let mut html = page::opening(sheet.title, "../", Some("export_results.html"), " list_page");
        if !sheet.about.is_empty() {
            let _ = write!(html, "<div class=\"page_about details text\">{}</div>", escape(sheet.about));
        }
        html.push_str("<div class=\"entry_list\">\n");
        html.extend(lines.iter().map(String::as_str));
        html.push_str("</div>");
        fs::create_dir_all(self.root.join("lists"))?;
        fs::write(self.root.join(&file), html + page::CLOSING)?;
        let _ = writeln!(
            self.sections,
            "<a class=\"section block_link {}\" href=\"{file}\"><div class=\"counter details\">{}</div><div class=\"label bold\">{}</div></a>",
            sheet.sign,
            lines.len(),
            escape(sheet.title)
        );
        Ok(())
    }

    /// After this only chats come.
    pub fn chats_begin(&mut self) -> io::Result<()> {
        let Some(book) = self.json.as_mut().filter(|_| !self.single) else { return Ok(()) };
        book.open(Some("chats"), '{')?;
        book.put(Some("about"), &t("lng_export_about_chats").into())?;
        book.open(Some("list"), '[')
    }

    /// Lays a part of a chat down until its turn comes.
    pub fn lay(&mut self, part: &[types::Message]) -> io::Result<()> {
        let pile = match self.pile.take() {
            Some(pile) => pile,
            None => Pile::begin(&self.root)?,
        };
        self.pile.insert(pile).put(part)
    }

    /// Takes the oldest part of what was laid down, its oldest message first.
    pub fn pick(&mut self) -> io::Result<Option<Vec<types::Message>>> {
        let Some(pile) = &mut self.pile else { return Ok(None) };
        let part = pile.take()?;
        if part.is_none() {
            self.pile = None;
        }
        Ok(part)
    }

    /// Begins a chat, after which its messages come, the oldest first.
    pub fn chat(&mut self, about: About) -> io::Result<()> {
        if let Some(book) = &mut self.json {
            book.talk(&about)?;
        }
        let folder = self.next_chat();
        let pages = self.html.then(|| {
            let (base, back) = if self.single { ("", None) } else { ("../../", Some("lists/chats.html")) };
            page::Book::new(&about.name, base, back)
        });
        if self.html {
            fs::create_dir_all(self.root.join(&folder))?;
        }
        self.open = Some(Open { about, folder, pages, count: 0 });
        Ok(())
    }

    /// The next messages of the chat
    pub fn add(&mut self, entries: Vec<Entry>) -> io::Result<()> {
        let Some(open) = &mut self.open else { return Ok(()) };
        for entry in entries {
            open.count += 1;
            if let Some(book) = &mut self.json {
                book.put(None, &json::message(&entry))?;
            }
            if let Some((name, html)) = open.pages.as_mut().and_then(|pages| pages.add(entry)) {
                fs::write(self.root.join(&open.folder).join(name), html)?;
            }
        }
        Ok(())
    }

    /// Ends the chat. `cut` when not all of it is there: its first page and its
    /// last one say so.
    pub fn end(&mut self, cut: bool) -> io::Result<()> {
        let Some(Open { about, folder, pages, count }) = self.open.take() else { return Ok(()) };
        if let Some(book) = &mut self.json {
            book.talked(cut)?;
        }
        if let Some(pages) = pages {
            let (name, html) = pages.close();
            let (first, last) = (self.root.join(&folder).join(page::page_name(0)), self.root.join(&folder).join(name));
            fs::write(&last, if cut { page::warned(&html) } else { html })?;
            if cut && first != last {
                fs::write(&first, page::warned(&fs::read_to_string(&first)?))?;
            }
        }
        let link = folder + "messages.html";
        let count = page::counted(count, about.mine);
        let name = if about.name.is_empty() { t("lng_deleted") } else { &about.name };
        let line = Line {
            face: page::entry_face(about.id, name),
            link: Some(&link),
            name,
            second: "",
            details: &[count],
            info: if cut { t("own_export_cut") } else { "" },
        };
        self.chats.push(line.html());
        Ok(())
    }

    /// The contents, and what goes with them. Only now the folder is no longer
    /// marked, if all of it is there. `gaps` tells what Telegram did not give.
    pub fn finish(mut self, done: bool, gaps: &[String]) -> io::Result<()> {
        self.pile = None;
        // It was broken off in the middle.
        self.end(true)?;
        if let Some(mut book) = self.json.take() {
            book.close_all()?;
            book.done()?;
            let part = self.root.join(PART);
            match self.single && self.chats.is_empty() {
                // Nothing was written, and that is no JSON.
                true => fs::remove_file(part)?,
                false => fs::rename(part, self.root.join(if done { RESULT } else { BROKEN }))?,
            }
        }
        if self.html && !self.single {
            let chats = std::mem::take(&mut self.chats);
            let before = std::mem::take(&mut self.sections);
            if !chats.is_empty() {
                let (title, about) = (t("lng_export_state_chats"), t("lng_export_about_chats"));
                self.list_page(&Sheet { file: "chats", key: "chats", sign: "chats", title, about }, &chats)?;
            }
            self.sections += &before;
            fs::write(self.root.join("export_results.html"), self.contents(done, gaps))?;
        }
        if done { fs::remove_file(self.root.join(UNFINISHED)) } else { Ok(()) }
    }

    fn contents(&self, done: bool, gaps: &[String]) -> String {
        let mut html = page::opening(t("own_export_data"), "", None, "");
        let unfinished = (!done).then(|| t("own_export_unfinished"));
        for words in unfinished.into_iter().chain(gaps.iter().map(String::as_str)) {
            let _ = write!(html, "<div class=\"warning\">{}</div>", escape(words));
        }
        if let Some(me) = &self.me {
            let name = format!("{} {}", me.first, me.last);
            let face = match &self.face {
                Some(path) => page::photo_face(path, "", page::OWN_FACE),
                None => page::face(me.id, name.trim(), page::OWN_FACE),
            };
            let _ = write!(html, "<div class=\"personal_info clearfix\"><div class=\"pull_right userpic_wrap\">{face}</div>");
            let username = if me.username.is_empty() { String::new() } else { format!("@{}", me.username) };
            let columns: [(&str, &[(&str, &str)]); 3] = [
                ("names", &[(t("lng_signup_firstname"), &me.first), (t("lng_signup_lastname"), &me.last)]),
                ("info", &[(t("lng_settings_phone_label"), &me.phone), (t("lng_settings_username_label"), &username)]),
                ("bio", &[(t("lng_info_bio_label"), &me.bio)]),
            ];
            for (class, rows) in columns {
                let _ = write!(html, "<div class=\"rows {class}\">");
                for (label, value) in rows.iter().filter(|(_, value)| !value.is_empty()) {
                    let (label, value) = (escape(label), escape(value));
                    let _ = write!(html, "<div class=\"row\"><div class=\"label details\">{label}</div><div class=\"value bold\">{value}</div></div>");
                }
                html.push_str("</div>");
            }
            html.push_str("</div>");
        }
        let about = escape(t("lng_export_about_telegram"));
        let _ = write!(
            html,
            "<div class=\"sections with_divider\">\n{}</div><div class=\"page_about details with_divider text\">{about}</div>",
            self.sections
        );
        html + page::CLOSING
    }
}

/// A row of photos, stories or songs: what it looks like and what it is for
/// programs. `key` is the word for the file there.
pub fn dated(had: &page::Had, date: i64, key: &str, more: Map<String, Value>) -> Value {
    let mut all = Map::new();
    if date != 0 {
        json::put_date(&mut all, "date", date);
    }
    all.extend(more);
    all.insert(key.into(), json::path(had).into());
    all.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::page::{Had, Sort, Why};
    use crate::telegram::model::{Card, CardKind, Message};
    use serde_json::json;

    /// A folder for one test, empty
    fn place(name: &str) -> PathBuf {
        let place = std::env::temp_dir().join(format!("rustgram-export-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&place);
        fs::create_dir_all(&place).unwrap();
        place
    }

    fn said(id: i64, text: &str) -> Entry {
        Entry { message: Message { id: id << 20, text: text.into(), ..Message::default() }, file: None, more: Map::new() }
    }

    fn about(name: &str) -> About {
        About { id: 5, name: name.into(), sort: Sort::Person, mine: false }
    }

    fn sheet() -> Sheet {
        Sheet { file: "contacts", key: "contacts", sign: "contacts", title: "C", about: "why" }
    }

    fn read(path: PathBuf) -> Value {
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    }

    /// Where the links and the pictures of a page lead must be there.
    fn check_links(root: &Path, page: &str) {
        let html = fs::read_to_string(root.join(page)).unwrap();
        let folder = root.join(page).parent().unwrap().to_path_buf();
        for part in html.split("href=\"").skip(1).chain(html.split("src=\"").skip(1)) {
            let link = part.split('"').next().unwrap().split('#').next().unwrap();
            if !link.is_empty() && !link.contains(':') {
                assert!(folder.join(link).exists(), "{page} leads to {link}");
            }
        }
    }

    #[test]
    fn a_whole_export_is_there_and_is_not_marked() {
        let place = place("whole");
        let source = place.join("evil.bin");
        fs::write(&source, "12345").unwrap();
        let mut paper = Paper::begin(&place, "DataExport", true, true, false).unwrap();
        let root = paper.root().to_path_buf();
        assert!(root.join(UNFINISHED).exists() && !root.join(RESULT).exists());
        paper.personal(Me { id: 1, first: "<Я>".into(), username: "me".into(), ..Me::default() }).unwrap();
        paper.list(&sheet(), vec![(page::entry_face(1, "A"), json!({ "first_name": "A" }))]).unwrap();
        paper.chats_begin().unwrap();
        for chat in 1..=2 {
            let folder = format!("{}files", paper.next_chat());
            assert_eq!(folder, format!("chats/chat_{chat:03}/files"));
            // The same name twice, chosen by somebody else
            let name = names::plain("..\\x.bin");
            let files: Vec<Had> = (0..2).map(|_| Ok(paper.take(&source, &folder, &name).unwrap())).collect();
            assert_eq!(files[1], Ok(format!("{folder}/{}", "_x (1).bin")));
            let card = |file: &Had| Entry {
                file: Some(file.clone()),
                message: Message { card: Some(Card { file: 1, size: 5, kind: CardKind::Document { name: "x".into(), thumb: None } }), ..said(1, "").message },
                more: Map::new(),
            };
            paper.chat(about("Чат")).unwrap();
            paper.add(files.iter().map(card).collect()).unwrap();
            paper.end(false).unwrap();
        }
        assert_eq!((paper.files, paper.bytes), (4, 20));
        paper.finish(true, &[]).unwrap();
        assert!(!root.join(UNFINISHED).exists() && !root.join(PART).exists());
        let result = read(root.join(RESULT));
        assert_eq!(result["contacts"]["list"][0]["first_name"], "A");
        assert_eq!(result["chats"]["list"].as_array().unwrap().len(), 2);
        let file = result["chats"]["list"][1]["messages"][1]["file"].as_str().unwrap();
        assert!(root.join(file).exists());
        for page in ["export_results.html", "lists/contacts.html", "lists/chats.html", "chats/chat_002/messages.html"] {
            check_links(&root, page);
        }
        let first = fs::read_to_string(root.join("export_results.html")).unwrap();
        assert!(first.contains("&lt;Я&gt;") && !first.contains("class=\"warning\""));
        // Another one of the same day lies beside it.
        let next = Paper::begin(&place, "DataExport", true, false, false).unwrap();
        assert_eq!(next.root(), place.join("DataExport (1)"));
        fs::remove_dir_all(&place).unwrap();
    }

    /// The same way is gone when the user stops it, when Telegram refuses and
    /// when the disk is full.
    #[test]
    fn what_was_broken_off_says_so() {
        let place = place("broken");
        for single in [false, true] {
            let mut paper = Paper::begin(&place, "Export", true, true, single).unwrap();
            let root = paper.root().to_path_buf();
            paper.chats_begin().unwrap();
            paper.chat(about("Чат")).unwrap();
            // More than a page, and no end of the chat
            paper.add((1..=page::PAGE as i64 + 1).map(|id| said(id, "раз")).collect()).unwrap();
            paper.lay(&[]).unwrap();
            assert!(root.join(super::super::pile::NAME).exists());
            paper.finish(false, &[]).unwrap();
            assert!(root.join(UNFINISHED).exists() && !root.join(RESULT).exists());
            assert!(!root.join(super::super::pile::NAME).exists());
            // What is there can still be read.
            let result = read(root.join(BROKEN));
            let chat = if single { &result } else { &result["chats"]["list"][0] };
            assert!(chat["messages"][0]["text"] == "раз" && chat["not_finished"] == true);
            assert_eq!(chat["messages"].as_array().unwrap().len(), page::PAGE + 1);
            let pages: &[&str] = if single {
                &["messages.html", "messages2.html"]
            } else {
                &["export_results.html", "chats/chat_001/messages.html", "chats/chat_001/messages2.html"]
            };
            for page in pages {
                assert_eq!(fs::read_to_string(root.join(page)).unwrap().matches("class=\"warning\"").count(), 1, "{page}");
                check_links(&root, page);
            }
        }
        // One that was stopped while it was read has nothing of the chat.
        let mut paper = Paper::begin(&place, "Stopped", true, true, true).unwrap();
        let root = paper.root().to_path_buf();
        paper.lay(&[]).unwrap();
        paper.finish(false, &[]).unwrap();
        assert!(root.join(UNFINISHED).exists());
        for gone in [PART, BROKEN, RESULT, "messages.html", super::super::pile::NAME] {
            assert!(!root.join(gone).exists(), "{gone}");
        }
        // One that was never finished at all keeps its mark too.
        let paper = Paper::begin(&place, "Lost", false, true, true).unwrap();
        let root = paper.root().to_path_buf();
        drop(paper);
        assert!(root.join(UNFINISHED).exists() && !root.join(RESULT).exists());
        // Where the chosen folder is no longer there, nothing is made.
        assert!(Paper::begin(&place.join("gone"), "Export", true, true, true).is_err());
        assert!(!place.join("gone").exists());
        fs::remove_dir_all(&place).unwrap();
    }

    #[test]
    fn what_telegram_did_not_give_is_on_the_first_page() {
        let place = place("gaps");
        let done = crate::export::run::Done { lost: 2, missed: vec!["<Чат>".into(), "B".into()], ..Default::default() };
        let gaps = done.gaps(usize::MAX);
        assert!(gaps.len() == 2 && gaps[1].contains("<Чат>, B") && done.gaps(1)[1].contains("<Чат> +1"));
        assert!(crate::export::run::Done::default().gaps(9).is_empty());
        let paper = Paper::begin(&place, "Export", true, false, false).unwrap();
        let root = paper.root().to_path_buf();
        paper.finish(true, &gaps).unwrap();
        // It came to its end, and still says what is not there.
        let first = fs::read_to_string(root.join("export_results.html")).unwrap();
        assert!(!root.join(UNFINISHED).exists() && first.matches("class=\"warning\"").count() == 2);
        assert!(first.contains("&lt;Чат&gt;, B"));
        fs::remove_dir_all(&place).unwrap();
    }

    #[test]
    fn a_missing_photo_says_why() {
        let row = dated(&Err(Why::Large), 0, "photo", Map::new());
        assert_eq!(row, json!({ "photo": "(File exceeds maximum size. Change data exporting settings to download.)" }));
    }
}
