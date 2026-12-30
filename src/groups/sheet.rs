//! A file of tables for Excel. statistics/statistics_xlsx.cpp.

use flate2::{Compression, Crc, write::DeflateEncoder};
use std::io::Write;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Cell {
    #[default]
    Empty,
    Text(String),
    Header(String),
    Number(f64),
    /// Milliseconds of Unix time
    Date(i64),
    DateTime(i64),
}

pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<Cell>>,
}

const XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const DOCUMENT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";

/// Usual words, a date, a date with its time, a header, and one on the right
const STYLES: &str = concat!(
    r#"<fonts count="2"><font><sz val="11"/><name val="Calibri"/></font>"#,
    r#"<font><b/><sz val="11"/><name val="Calibri"/></font></fonts>"#,
    r#"<fills count="2"><fill><patternFill patternType="none"/></fill>"#,
    r#"<fill><patternFill patternType="gray125"/></fill></fills>"#,
    r#"<borders count="1"><border/></borders>"#,
    r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#,
    r#"<cellXfs count="5"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#,
    r#"<xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>"#,
    r#"<xf numFmtId="22" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>"#,
    r#"<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/>"#,
    r#"<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1" applyAlignment="1">"#,
    r#"<alignment horizontal="right"/></xf></cellXfs></styleSheet>"#,
);

/// A, B, ... Z, AA, AB
fn column(index: usize) -> String {
    let (mut name, mut rest) = (String::new(), index + 1);
    while rest > 0 {
        name.insert(0, (b'A' + ((rest - 1) % 26) as u8) as char);
        rest = (rest - 1) / 26;
    }
    name
}

fn escaped(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => result.push_str("&amp;"),
            '<' => result.push_str("&lt;"),
            '>' => result.push_str("&gt;"),
            '"' => result.push_str("&quot;"),
            '\'' => result.push_str("&apos;"),
            letter if letter >= ' ' || "\t\n\r".contains(letter) => result.push(letter),
            _ => {}
        }
    }
    result
}

fn number(value: f64, digits: usize) -> String {
    if value.fract() == 0. && value.abs() < 1e15 { format!("{value:.0}") } else { format!("{value:.digits$}") }
}

/// Names that Excel takes: short, without some signs, and all different
fn names(sheets: &[Sheet]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (at, sheet) in sheets.iter().enumerate() {
        let short = |limit: usize| {
            let allowed = sheet.name.chars().filter(|letter| !r":\/?*[]".contains(*letter));
            let name: String = allowed.collect::<String>().trim().chars().take(limit).collect();
            if name.trim().is_empty() { format!("Sheet{}", at + 1) } else { name.trim().to_string() }
        };
        let mut name = short(31);
        for attempt in 2.. {
            // Excel does not tell large letters from small ones.
            if !names.iter().any(|taken| taken.to_lowercase() == name.to_lowercase()) {
                break;
            }
            let end = format!(" ({attempt})");
            name = short(31 - end.len()) + &end;
        }
        names.push(name);
    }
    names
}

impl Cell {
    /// Its text, style and how wide it is
    fn parts(&self, right: bool) -> Option<(String, usize, usize)> {
        let text = |text: &str| format!(r#"<is><t xml:space="preserve">{}</t></is>"#, escaped(text));
        // Days since the end of 1899
        let days = |time: i64| format!("<v>{}</v>", number(time as f64 / 86_400_000. + 25_569., 10));
        Some(match self {
            Cell::Empty => return None,
            Cell::Text(words) => (text(words), 0, words.chars().count() + 2),
            Cell::Header(words) => (text(words), if right { 4 } else { 3 }, words.chars().count() + 3),
            Cell::Number(value) => {
                let value = number(*value, 6);
                (format!("<v>{value}</v>"), 0, value.len() + 2)
            }
            Cell::Date(time) => (days(*time), 1, 12),
            Cell::DateTime(time) => (days(*time), 2, 18),
        })
    }
}

fn sheet(sheet: &Sheet) -> String {
    let (mut widths, mut data) = (Vec::<usize>::new(), String::new());
    // The headers of columns with numbers stand on the right.
    let numbers = |at: usize| {
        let mut cells = sheet.rows.iter().skip(1).filter_map(|row| row.get(at)).filter(|cell| **cell != Cell::Empty);
        let first = cells.next();
        let is = |cell: &Cell| matches!(cell, Cell::Number(_) | Cell::Date(_) | Cell::DateTime(_));
        first.is_some_and(is) && cells.all(is)
    };
    for (y, row) in sheet.rows.iter().enumerate() {
        data += &format!(r#"<row r="{}">"#, y + 1);
        for (x, cell) in row.iter().enumerate() {
            if widths.len() <= x {
                widths.push(8);
            }
            let Some((inside, style, width)) = cell.parts(matches!(cell, Cell::Header(_)) && numbers(x)) else { continue };
            widths[x] = widths[x].max(width).min(48);
            let style = if style > 0 { format!(r#" s="{style}""#) } else { String::new() };
            let kind = if inside.starts_with("<is>") { r#" t="inlineStr""# } else { "" };
            data += &format!(r#"<c r="{}{}"{style}{kind}>{inside}</c>"#, column(x), y + 1);
        }
        data += "</row>";
    }
    let headed = sheet.rows.first().is_some_and(|row| row.iter().any(|cell| matches!(cell, Cell::Header(_))));
    let pane = match headed {
        true => concat!(
            r#"<sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2""#,
            r#" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews>"#
        ),
        false => "",
    };
    let widths: String = widths
        .iter()
        .enumerate()
        .map(|(at, width)| format!(r#"<col min="{0}" max="{0}" width="{width}" customWidth="1"/>"#, at + 1))
        .collect();
    let widths = if widths.is_empty() { widths } else { format!("<cols>{widths}</cols>") };
    format!(r#"{XML}<worksheet xmlns="{MAIN}">{pane}{widths}<sheetData>{data}</sheetData></worksheet>"#)
}

fn related(id: usize, kind: &str, target: &str) -> String {
    format!(r#"<Relationship Id="rId{id}" Type="{DOCUMENT}/{kind}" Target="{target}"/>"#)
}

/// The whole file
pub fn book(sheets: &[Sheet]) -> Vec<u8> {
    let kinds = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let count = sheets.len();
    let related_all = |inside: &str| format!(r#"{XML}<Relationships xmlns="{PACKAGE}/relationships">{inside}</Relationships>"#);
    let (mut types, mut listed, mut links) = (String::new(), String::new(), String::new());
    for (at, name) in names(sheets).iter().enumerate() {
        let id = at + 1;
        types += &format!(
            r#"<Override PartName="/xl/worksheets/sheet{id}.xml" ContentType="{kinds}.worksheet+xml"/>"#
        );
        listed += &format!(r#"<sheet name="{}" sheetId="{id}" r:id="rId{id}"/>"#, escaped(name));
        links += &related(id, "worksheet", &format!("worksheets/sheet{id}.xml"));
    }
    links += &related(count + 1, "styles", "styles.xml");
    let types = format!(
        concat!(
            r#"{XML}<Types xmlns="{PACKAGE}/content-types"><Default Extension="rels""#,
            r#" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>"#,
            r#"<Default Extension="xml" ContentType="application/xml"/>"#,
            r#"<Override PartName="/xl/workbook.xml" ContentType="{kinds}.sheet.main+xml"/>"#,
            r#"<Override PartName="/xl/styles.xml" ContentType="{kinds}.styles+xml"/>{types}</Types>"#
        ),
        XML = XML,
        PACKAGE = PACKAGE,
        kinds = kinds,
        types = types
    );
    let mut files = vec![
        ("[Content_Types].xml".to_string(), types),
        ("_rels/.rels".into(), related_all(&related(1, "officeDocument", "xl/workbook.xml"))),
        (
            "xl/workbook.xml".into(),
            format!(r#"{XML}<workbook xmlns="{MAIN}" xmlns:r="{DOCUMENT}"><sheets>{listed}</sheets></workbook>"#),
        ),
        ("xl/_rels/workbook.xml.rels".into(), related_all(&links)),
        ("xl/styles.xml".into(), format!(r#"{XML}<styleSheet xmlns="{MAIN}">{STYLES}"#)),
    ];
    files.extend(sheets.iter().enumerate().map(|(at, one)| (format!("xl/worksheets/sheet{}.xml", at + 1), sheet(one))));
    zip(&files)
}

/// The files in one archive: each after its header, and then all headers again
fn zip(files: &[(String, String)]) -> Vec<u8> {
    let (mut all, mut list) = (Vec::new(), Vec::new());
    for (name, content) in files {
        let content = content.as_bytes();
        let mut crc = Crc::new();
        crc.update(content);
        let mut packed = DeflateEncoder::new(Vec::new(), Compression::default());
        // Nothing can fail while it is written into memory.
        let _ = packed.write_all(content);
        let packed = packed.finish().unwrap_or_default();
        let start = all.len() as u32;
        // Version 2.0, no flags, deflated, midnight of the first of January of 1980
        let mut header: Vec<u8> = [20u16, 0, 8, 0, 0x21].iter().flat_map(|part| part.to_le_bytes()).collect();
        for part in [crc.sum(), packed.len() as u32, content.len() as u32] {
            header.extend(part.to_le_bytes());
        }
        header.extend((name.len() as u16).to_le_bytes());
        header.extend(0u16.to_le_bytes());
        all.extend(*b"PK\x03\x04");
        all.extend(&header);
        all.extend(name.as_bytes());
        all.extend(packed);
        list.extend(*b"PK\x01\x02");
        list.extend(20u16.to_le_bytes());
        list.extend(&header);
        // No comment, the first disk, no attributes
        list.extend([0; 10]);
        list.extend(start.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let (start, size, count) = (all.len() as u32, list.len() as u32, files.len() as u16);
    all.extend(list);
    all.extend(*b"PK\x05\x06\0\0\0\0");
    all.extend(count.to_le_bytes());
    all.extend(count.to_le_bytes());
    all.extend(size.to_le_bytes());
    all.extend(start.to_le_bytes());
    all.extend([0; 2]);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_has_its_cells_and_columns() {
        let rows = vec![
            vec![Cell::Header("Date".into()), Cell::Header("A & B".into())],
            vec![Cell::Date(1_700_006_400_000), Cell::Number(12.)],
            vec![Cell::DateTime(1_700_049_600_000), Cell::Number(0.5)],
        ];
        let xml = sheet(&Sheet { name: "One".into(), rows });
        assert!(xml.contains(r#"<c r="A2" s="1"><v>45245</v></c><c r="B2"><v>12</v></c>"#), "{xml}");
        assert!(xml.contains(r#"<c r="A3" s="2"><v>45245.5000000000</v></c><c r="B3"><v>0.500000</v></c>"#), "{xml}");
        assert!(xml.contains(r#"s="4" t="inlineStr"><is><t xml:space="preserve">A &amp; B</t></is>"#), "{xml}");
        assert_eq!((column(0), column(25), column(26), column(702)), ("A".into(), "Z".into(), "AA".into(), "AAA".into()));
    }

    #[test]
    fn sheets_have_different_names() {
        let long = "Источники новых подписчиков канала";
        let sheets = ["a/b", "AB", "", long, long].map(|name| Sheet { name: name.into(), rows: Vec::new() });
        let names = names(&sheets);
        assert_eq!(names[..3], ["ab", "AB (2)", "Sheet3"]);
        assert!(names[4].ends_with(" (2)") && names.iter().all(|name| name.chars().count() <= 31));
    }

    #[test]
    fn the_archive_can_be_read_back() {
        let file = book(&[Sheet { name: "One".into(), rows: vec![vec![Cell::Text("x".into())]] }]);
        let read = |at: usize, count: usize| file[at..at + count].iter().rev().fold(0, |all, byte| all << 8 | *byte as usize);
        let end = file.len() - 22;
        assert_eq!((&file[end..end + 4], read(end + 10, 2)), (&b"PK\x05\x06"[..], 6));
        // The last file by the list at the end
        let mut at = read(end + 16, 4);
        for _ in 0..5 {
            at += 46 + read(at + 28, 2);
        }
        let start = read(at + 42, 4);
        assert_eq!((&file[start..start + 4], at + 46 + read(at + 28, 2)), (&b"PK\x03\x04"[..], end));
        let from = start + 30 + read(start + 26, 2);
        let mut text = String::new();
        let mut packed = flate2::read::DeflateDecoder::new(&file[from..from + read(start + 18, 4)]);
        std::io::Read::read_to_string(&mut packed, &mut text).unwrap();
        assert!(text.contains(">x</t>"));
        assert_eq!(text.len(), read(start + 22, 4));
    }
}
