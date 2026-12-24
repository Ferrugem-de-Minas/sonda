//! Files with data of any size (tables, JSON and text with one record in each line), read a little at a time. The file is copied to a private folder in
//! pieces, written once as a plain CSV with the number of each line, and then read from it in blocks.

use std::cell::Cell;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use calamine::{Data, Reader, Xlsx};
use serde::Serialize;
use serde_json::value::RawValue;
use ts_rs::TS;

use super::import_formats::{excel_cell, open_sheet};
use crate::domain::csv::detect_delimiter_below_titles;
use crate::i18n::tr;

/// The formats that can only be opened whole.
const WHOLE_MAX: u64 = 30 << 20;
const FILE_MAX: u64 = 2 << 30;
/// A line larger than this is a quote that was never closed.
const LINE_MAX: u64 = 16 << 20;
const WIDTH_MAX: usize = 2000;
const BLOCK_ROWS: usize = 5000;
const BLOCK_BYTES: usize = 2 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum SheetKind {
    /// The file has columns.
    Table,
    /// Objects: a column for each key, named in the first line.
    Json,
    /// No columns: each line is a single cell.
    Text,
}

#[derive(Debug, Serialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SheetInfo {
    pub kind: SheetKind,
    pub sheets: Vec<String>,
    pub sheet: Option<String>,
    /// Columns of the widest line.
    pub width: usize,
    /// Lines with something in them.
    pub total: usize,
}

/// Some lines as they are, titles and totals included, all with the same width.
#[derive(Debug, Serialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SheetBlock {
    pub rows: Vec<Vec<String>>,
    /// The number of each of these lines in the file, from 1.
    pub lines: Vec<u32>,
    /// Where the next block starts, while there is one.
    #[ts(type = "number | null")]
    pub next: Option<u64>,
}

type Res<T> = Result<T, String>;
fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn folder(data: &Path) -> PathBuf {
    data.join("files-reading")
}
/// Only what `upload` made up: never a path that came from outside.
fn place(data: &Path, id: &str) -> Res<PathBuf> {
    let id = uuid::Uuid::parse_str(id).map_err(text)?;
    Ok(folder(data).join(id.to_string()))
}

fn private_dir(path: &Path) -> Res<()> {
    fs::create_dir_all(path).map_err(text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(text)?;
    }
    Ok(())
}

/// What a closed app left behind. Another window may be reading what is recent.
fn sweep(data: &Path) {
    for e in fs::read_dir(folder(data)).into_iter().flatten().flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|d| d > Duration::from_secs(86_400)));
        if old && uuid::Uuid::parse_str(&e.file_name().to_string_lossy()).is_ok() {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}

pub fn upload(data: &Path, id: Option<&str>, base64: &str) -> Res<String> {
    use base64::Engine;
    let id = match id {
        Some(id) => id.to_string(),
        None => {
            sweep(data);
            private_dir(&folder(data))?;
            let id = uuid::Uuid::new_v4().to_string();
            private_dir(&place(data, &id)?)?;
            id
        }
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(base64)
        .map_err(text)?;
    let mut f = File::options()
        .create(true)
        .append(true)
        .open(place(data, &id)?.join("file"))
        .map_err(text)?;
    if f.metadata().map_err(text)?.len() + bytes.len() as u64 > FILE_MAX {
        return Err(tr(
            "O arquivo tem mais de 2 GB. Divida-o em partes menores.",
            "The file is larger than 2 GB. Split it into smaller parts.",
        )
        .into());
    }
    f.write_all(&bytes).map_err(text)?;
    Ok(id)
}

pub fn close(data: &Path, id: &str) -> Res<()> {
    let dir = place(data, id)?;
    if dir.exists() {
        fs::remove_dir_all(dir).map_err(text)?;
    }
    Ok(())
}

/// The plain CSV: the number of the line and its cells.
struct Plain {
    out: csv::Writer<BufWriter<File>>,
    width: usize,
    total: usize,
}
impl Plain {
    fn add(&mut self, line: u32, cells: &[String]) -> Res<()> {
        let used = cells
            .iter()
            .rposition(|c| !c.trim().is_empty())
            .map_or(0, |i| i + 1);
        if used == 0 {
            return Ok(());
        }
        if used > WIDTH_MAX {
            return Err(crate::trf!(
                "A linha {line} tem mais de {WIDTH_MAX} colunas.",
                "Line {line} has more than {WIDTH_MAX} columns."
            ));
        }
        self.width = self.width.max(used);
        self.total += 1;
        self.out.write_field(line.to_string()).map_err(text)?;
        self.out.write_record(&cells[..used]).map_err(text)
    }
}

pub fn prepare(data: &Path, id: &str, name: &str, sheet: Option<&str>) -> Res<SheetInfo> {
    let dir = place(data, id)?;
    let file = dir.join("file");
    let out = File::create(dir.join("plain.csv")).map_err(text)?;
    let mut plain = Plain {
        out: csv::WriterBuilder::new()
            .flexible(true)
            .from_writer(BufWriter::new(out)),
        width: 0,
        total: 0,
    };
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    let mut kind = SheetKind::Table;
    let (sheets, sheet) = match ext.as_str() {
        "csv" | "tsv" | "txt" | "log" => {
            kind = from_text(&file, matches!(ext.as_str(), "csv" | "tsv"), &mut plain)?;
            (vec![], None)
        }
        "json" | "jsonl" | "ndjson" => {
            kind = SheetKind::Json;
            from_json(&file, ext != "json", &mut plain)?;
            (vec![], None)
        }
        "xlsx" | "xlsm" => from_xlsx(&file, sheet, &mut plain)?,
        "xlsb" | "xls" | "ods" => from_whole(&file, sheet, &mut plain)?,
        _ => {
            return Err(crate::trf!(
                "Não leio arquivos .{ext}.",
                "Files .{ext} can't be read."
            ))
        }
    };
    plain.out.flush().map_err(text)?;
    Ok(SheetInfo {
        kind,
        sheets,
        sheet,
        width: plain.width,
        total: plain.total,
    })
}

pub fn rows(data: &Path, id: &str, width: usize, from: u64) -> Res<SheetBlock> {
    let mut f = File::open(place(data, id)?.join("plain.csv")).map_err(text)?;
    let end = f.metadata().map_err(text)?.len();
    f.seek(SeekFrom::Start(from)).map_err(text)?;
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(f);
    let mut block = SheetBlock {
        rows: vec![],
        lines: vec![],
        next: None,
    };
    let (mut r, mut size) = (csv::StringRecord::new(), 0);
    while block.rows.len() < BLOCK_ROWS && size < BLOCK_BYTES {
        if !reader.read_record(&mut r).map_err(text)? {
            return Ok(block);
        }
        let mut cells: Vec<String> = r.iter().skip(1).map(str::to_string).collect();
        cells.resize(width.min(WIDTH_MAX), String::new());
        size += r.as_slice().len() + cells.len();
        block.lines.push(r[0].parse().map_err(text)?);
        block.rows.push(cells);
    }
    let next = from + reader.position().byte();
    block.next = (next < end).then_some(next);
    Ok(block)
}

/// Stops a line that never ends before it fills the memory.
struct Bounded<R> {
    max: u64,
    inner: R,
    since: Rc<Cell<u64>>,
}
impl<R: Read> Read for Bounded<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.since.get() > self.max {
            return Err(std::io::Error::other(tr(
                "Um só registro passa do tamanho que cabe na memória: deve haver aspas que abrem e não fecham.",
                "A single record is larger than what fits in the memory: there must be a quote that opens and never closes.",
            )));
        }
        let n = self.inner.read(buf)?;
        self.since.set(self.since.get() + n as u64);
        Ok(n)
    }
}

/// UTF-8, or else the encoding of Windows, that has a letter for every byte.
fn is_utf8(path: &Path) -> Res<bool> {
    let mut f = File::open(path).map_err(text)?;
    let mut buf = vec![0u8; 1 << 16];
    let mut kept = 0;
    loop {
        let n = f.read(&mut buf[kept..]).map_err(text)?;
        if n == 0 {
            return Ok(kept == 0);
        }
        let len = kept + n;
        match std::str::from_utf8(&buf[..len]) {
            Ok(_) => kept = 0,
            Err(e) if e.error_len().is_some() => return Ok(false),
            Err(e) => {
                // A letter cut by the end of the piece.
                kept = len - e.valid_up_to();
                buf.copy_within(e.valid_up_to()..len, 0);
            }
        }
    }
}
fn decode(bytes: &[u8], utf8: bool) -> String {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    if utf8 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    bytes
        .iter()
        .map(|b| match b {
            0x80..=0x9f => HIGH[(b - 0x80) as usize],
            b => *b as char,
        })
        .collect()
}

/// Columns, or lines that are each a single cell.
fn from_text(path: &Path, columns: bool, plain: &mut Plain) -> Res<SheetKind> {
    let mut head = vec![];
    let file = File::open(path).map_err(text)?;
    file.take(1 << 16).read_to_end(&mut head).map_err(text)?;
    if head.starts_with(&[0xff, 0xfe]) || head.starts_with(&[0xfe, 0xff]) {
        return Err(tr(
            "O arquivo está em UTF-16. Salve-o como UTF-8 e tente de novo.",
            "The file is in UTF-16. Save it as UTF-8 and try again.",
        )
        .into());
    }
    if head.contains(&0) {
        return Err(tr("O arquivo não é de texto.", "The file is not text.").into());
    }
    let utf8 = is_utf8(path)?;
    let (delimiter, agree) = detect_delimiter_below_titles(&decode(&head, utf8));
    if columns || agree >= 0.8 {
        from_csv(path, delimiter, utf8, plain)?;
        return Ok(SheetKind::Table);
    }
    let mut lines = Lines::open(path, LINE_MAX)?;
    while let Some((line, bytes)) = lines.next()? {
        let cell = decode(bytes, utf8);
        plain.add(line, &[cell.trim_start_matches('\u{FEFF}').to_string()])?;
    }
    Ok(SheetKind::Text)
}

/// The lines of a file, with their numbers from 1 and no line break.
struct Lines {
    file: BufReader<Bounded<File>>,
    buf: Vec<u8>,
    line: u32,
}
impl Lines {
    fn open(path: &Path, max: u64) -> Res<Self> {
        let inner = File::open(path).map_err(text)?;
        let since = Rc::new(Cell::new(0));
        Ok(Lines {
            file: BufReader::new(Bounded { max, inner, since }),
            buf: vec![],
            line: 0,
        })
    }
    fn next(&mut self) -> Res<Option<(u32, &[u8])>> {
        self.file.get_ref().since.set(0);
        self.buf.clear();
        if self.file.read_until(b'\n', &mut self.buf).map_err(text)? == 0 {
            return Ok(None);
        }
        self.line += 1;
        Ok(Some((self.line, self.buf.trim_ascii_end())))
    }
}

/// Runs over the objects of a file, one at a time: an object in each line, a list, or an object that holds a
/// list, which has to fit in the memory.
fn each_object(path: &Path, by_line: bool, see: &mut dyn FnMut(u32, Raw) -> Res<()>) -> Res<()> {
    let bad = |n: u32, e: &dyn std::fmt::Display| {
        crate::trf!(
            "Registro {n}: JSON inválido: {e}",
            "Record {n}: invalid JSON: {e}"
        )
    };
    if by_line {
        let mut lines = Lines::open(path, LINE_MAX)?;
        while let Some((n, bytes)) = lines.next()? {
            let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
            if !bytes.is_empty() {
                see(n, serde_json::from_slice(bytes).map_err(|e| bad(n, &e))?)?;
            }
        }
        return Ok(());
    }
    let since = Rc::new(Cell::new(0));
    let mut file = BufReader::new(Bounded {
        max: WHOLE_MAX,
        inner: File::open(path).map_err(text)?,
        since: since.clone(),
    });
    if file.fill_buf().map_err(text)?.starts_with(b"\xef\xbb\xbf") {
        file.consume(3);
    }
    let first = loop {
        match file.fill_buf().map_err(text)?.first() {
            Some(b) if b.is_ascii_whitespace() => file.consume(1),
            b => break b.copied(),
        }
    };
    let mut n = 0;
    if first == Some(b'[') {
        let mut json = serde_json::Deserializer::from_reader(file);
        let list = Each(|v| {
            since.set(0);
            n += 1;
            see(n, v)
        });
        return serde::Deserializer::deserialize_seq(&mut json, list).map_err(|e| bad(n, &e));
    }
    let mut alone = None;
    for v in serde_json::Deserializer::from_reader(file).into_iter::<Raw>() {
        since.set(0);
        n += 1;
        let v = v.map_err(|e| bad(n, &e))?;
        if n == 1 {
            alone = Some(v);
            continue;
        }
        if let Some(first) = alone.take() {
            see(1, first)?;
        }
        see(n, v)?;
    }
    let Some(alone) = alone else { return Ok(()) };
    let list = pairs(&alone).into_iter().flatten().find_map(|(_, v)| {
        let list = serde_json::from_str::<Vec<Raw>>(v.get()).ok()?;
        list.iter()
            .any(|v| v.get().starts_with('{'))
            .then_some(list)
    });
    for (i, v) in list.unwrap_or_else(|| vec![alone]).into_iter().enumerate() {
        see(i as u32 + 1, v)?;
    }
    Ok(())
}

/// A value as it was written: no digit of a number is lost, and the keys keep their order.
type Raw = Box<RawValue>;
struct Pairs(Vec<(String, Raw)>);
impl<'de> serde::Deserialize<'de> for Pairs {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Pairs;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<Pairs, A::Error> {
                let mut all = vec![];
                while let Some(p) = m.next_entry()? {
                    all.push(p);
                }
                Ok(Pairs(all))
            }
        }
        d.deserialize_map(V)
    }
}
fn pairs(v: &RawValue) -> Option<Vec<(String, Raw)>> {
    v.get().starts_with('{').then_some(())?;
    serde_json::from_str::<Pairs>(v.get()).ok().map(|p| p.0)
}

struct Each<F>(F);
impl<'de, F: FnMut(Raw) -> Res<()>> serde::de::Visitor<'de> for Each<F> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a list")
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(mut self, mut list: A) -> Result<(), A::Error> {
        while let Some(v) = list.next_element::<Raw>()? {
            (self.0)(v).map_err(serde::de::Error::custom)?;
        }
        Ok(())
    }
}

/// The values of an object by the path of their keys; lists stay as JSON.
fn flat(prefix: &str, v: &RawValue, out: &mut Vec<(String, String)>) {
    if let Some(all) = pairs(v).filter(|p| !p.is_empty() || prefix.is_empty()) {
        for (k, v) in all {
            let path = match prefix {
                "" => k,
                p => format!("{p}.{k}"),
            };
            flat(&path, &v, out);
        }
        return;
    }
    let name = if prefix.is_empty() { "value" } else { prefix };
    let said = match v.get() {
        "null" => String::new(),
        s if s.starts_with('"') => serde_json::from_str(s).unwrap_or_default(),
        s => s.to_string(),
    };
    out.push((name.into(), said));
}

/// Twice over the file: the names of the columns are only known at the end.
fn from_json(path: &Path, by_line: bool, plain: &mut Plain) -> Res<()> {
    let mut names: Vec<String> = vec![];
    let mut at = std::collections::HashMap::<String, usize>::new();
    let mut found = vec![];
    each_object(path, by_line, &mut |n, v| {
        found.clear();
        flat("", &v, &mut found);
        for (k, _) in found.drain(..) {
            if !at.contains_key(&k) {
                at.insert(k.clone(), names.len());
                names.push(k);
            }
        }
        if names.len() > WIDTH_MAX {
            return Err(crate::trf!(
                "Até o registro {n} já são mais de {WIDTH_MAX} chaves diferentes.",
                "Up to the record {n} there are already more than {WIDTH_MAX} different keys."
            ));
        }
        Ok(())
    })?;
    if names.is_empty() {
        return Ok(());
    }
    plain.add(0, &names)?;
    each_object(path, by_line, &mut |n, v| {
        let mut row = vec![String::new(); names.len()];
        flat("", &v, &mut found);
        for (k, said) in found.drain(..) {
            row[at[&k]] = said;
        }
        plain.add(n, &row)
    })
}

fn from_csv(path: &Path, delimiter: char, utf8: bool, plain: &mut Plain) -> Res<()> {
    let since = Rc::new(Cell::new(0));
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter as u8)
        .has_headers(false)
        .flexible(true)
        .from_reader(Bounded {
            max: LINE_MAX,
            inner: File::open(path).map_err(text)?,
            since: since.clone(),
        });
    // A record starts where the last one ended: the blank lines before it count too.
    let mut ahead = BufReader::new(File::open(path).map_err(text)?);
    let mut at = 0u64;
    let mut r = csv::ByteRecord::new();
    while reader.read_byte_record(&mut r).map_err(text)? {
        since.set(0);
        let Some(p) = r.position() else { continue };
        ahead
            .seek_relative(p.byte() as i64 - at as i64)
            .map_err(text)?;
        at = p.byte();
        let mut line = p.line() as u32;
        while let Some(b @ (b'\r' | b'\n')) = ahead.fill_buf().map_err(text)?.first().copied() {
            line += (b == b'\n') as u32;
            ahead.consume(1);
            at += 1;
        }
        let cells: Vec<String> = r.iter().map(|c| decode(c, utf8)).collect();
        plain.add(line, &cells)?;
    }
    Ok(())
}

fn from_xlsx(
    path: &Path,
    sheet: Option<&str>,
    plain: &mut Plain,
) -> Res<(Vec<String>, Option<String>)> {
    let file = BufReader::new(File::open(path).map_err(text)?);
    let mut book = Xlsx::new(file).map_err(|e| {
        crate::trf!(
            "Não consegui abrir a planilha: {e}",
            "Couldn't open the spreadsheet: {e}"
        )
    })?;
    let sheets = book.sheet_names();
    let wanted: Vec<String> = match sheet {
        Some(s) => vec![s.into()],
        None => sheets.clone(),
    };
    // With no sheet named, the first one that has data.
    for name in &wanted {
        let mut cells = match book.worksheet_cells_reader(name) {
            Ok(c) => c,
            Err(e) if sheet.is_some() => return Err(text(e)),
            Err(_) => continue,
        };
        let (mut line, mut row) = (0u32, Vec::<String>::new());
        while let Some(c) = cells.next_cell().map_err(text)? {
            let (y, x) = c.get_position();
            if y != line {
                plain.add(line + 1, &row)?;
                row.clear();
                line = y;
            }
            let Some(v) = excel_cell(&Data::from(c.get_value().clone())) else {
                continue;
            };
            let x = x as usize;
            if row.len() <= x {
                row.resize(x + 1, String::new());
            }
            row[x] = v;
        }
        plain.add(line + 1, &row)?;
        if plain.total > 0 {
            return Ok((sheets, Some(name.clone())));
        }
    }
    let first = sheet
        .map(str::to_string)
        .or_else(|| sheets.first().cloned());
    Ok((sheets, first))
}

fn from_whole(
    path: &Path,
    sheet: Option<&str>,
    plain: &mut Plain,
) -> Res<(Vec<String>, Option<String>)> {
    if fs::metadata(path).map_err(text)?.len() > WHOLE_MAX {
        return Err(tr(
            "Neste formato o arquivo pode ter até 30 MB. Salve-o como .xlsx ou CSV, que não têm esse limite.",
            "In this format the file can have up to 30 MB. Save it as .xlsx or CSV, which don't have this limit.",
        )
        .into());
    }
    let (sheets, pick, range) = open_sheet(&fs::read(path).map_err(text)?, sheet)?;
    let first = range.start().map_or(0, |(row, _)| row) + 1;
    for (i, r) in range.rows().enumerate() {
        let cells: Vec<String> = r
            .iter()
            .map(|c| excel_cell(c).unwrap_or_default())
            .collect();
        plain.add(first + i as u32, &cells)?;
    }
    Ok((sheets, Some(pick)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    fn load(name: &str, pieces: &[&[u8]]) -> (tempfile_dir::Dir, String, Res<SheetInfo>) {
        let dir = tempfile_dir::Dir::new();
        let mut id = None;
        for p in pieces {
            let b = base64::engine::general_purpose::STANDARD.encode(p);
            id = Some(upload(&dir.0, id.as_deref(), &b).unwrap());
        }
        let id = id.unwrap();
        let info = prepare(&dir.0, &id, name, None);
        (dir, id, info)
    }
    mod tempfile_dir {
        pub struct Dir(pub std::path::PathBuf);
        impl Dir {
            pub fn new() -> Self {
                let d = std::env::temp_dir().join(format!("sonda-sheet-{}", uuid::Uuid::new_v4()));
                std::fs::create_dir_all(&d).unwrap();
                Dir(d)
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    #[test]
    fn lines_come_as_they_are_with_their_numbers() {
        // The file arrives cut in the middle of a letter.
        let all = "Relatório de vendas\n\nCPF;Valor;Dia\n012;\"1.234,50\nx\";03/02/2026\r\n\r\nTotal;1.234,50\n".as_bytes();
        let (dir, id, info) = load("a.csv", &[&all[..7], &all[7..]]);
        let info = info.unwrap();
        assert_eq!((info.width, info.total), (3, 4));
        let b = rows(&dir.0, &id, info.width, 0).unwrap();
        assert_eq!(b.lines, [1, 3, 4, 7]);
        assert_eq!(b.rows[0], ["Relatório de vendas", "", ""]);
        assert_eq!(b.rows[2], ["012", "1.234,50\nx", "03/02/2026"]);
        assert_eq!(b.rows[3], ["Total", "1.234,50", ""]);
        assert_eq!(b.next, None);
        close(&dir.0, &id).unwrap();
        assert!(rows(&dir.0, &id, 3, 0).is_err());
    }

    #[test]
    fn a_long_file_comes_in_blocks_without_losing_a_line() {
        let mut t = String::from("n,name\n");
        for i in 0..12_345 {
            t += &format!("{i},\"a, {i}\"\n");
        }
        let (dir, id, info) = load("a.csv", &[t.as_bytes()]);
        let info = info.unwrap();
        let (mut from, mut seen, mut blocks) = (Some(0), vec![], 0);
        while let Some(f) = from {
            let b = rows(&dir.0, &id, info.width, f).unwrap();
            assert!(b.rows.len() <= BLOCK_ROWS);
            seen.extend(b.rows.into_iter().zip(b.lines));
            from = b.next;
            blocks += 1;
        }
        assert_eq!((blocks, seen.len(), info.total), (3, 12_346, 12_346));
        assert_eq!(
            seen[12_345],
            (vec!["12344".into(), "a, 12344".into()], 12_346)
        );
    }

    #[test]
    fn reads_the_encoding_of_windows() {
        let (dir, id, info) = load("a.csv", &[b"nome;pre\xe7o\nJo\xe3o;5 \x80\n"]);
        let b = rows(&dir.0, &id, info.unwrap().width, 0).unwrap();
        assert_eq!(b.rows, [["nome", "preço"], ["João", "5 €"]]);
    }

    #[test]
    fn a_quote_that_never_closes_does_not_fill_the_memory() {
        let mut t = b"a,b\n1,\"open\n".to_vec();
        t.resize(20 << 20, b'x');
        assert!(load("a.csv", &[&t]).2.is_err());
    }

    fn all(name: &str, t: &str) -> (SheetKind, Vec<Vec<String>>, Vec<u32>) {
        let (dir, id, info) = load(name, &[t.as_bytes()]);
        let info = info.unwrap();
        let b = rows(&dir.0, &id, info.width, 0).unwrap();
        (info.kind, b.rows, b.lines)
    }

    #[test]
    fn json_becomes_columns_in_any_of_its_shapes() {
        let want = vec![
            vec!["id", "who.name", "tags", "x"],
            vec!["1", "Ana", "[1,2]", ""],
            vec!["2.50", "", "", "true"],
        ];
        let (a, b) = (
            r#"{"id":1,"who":{"name":"Ana"},"tags":[1,2]}"#,
            r#"{"id":2.50,"who":{"name":null},"x":true}"#,
        );
        for (name, t) in [
            ("a.jsonl", format!("{a}\n\n{b}\n")),
            ("a.json", format!("[{a},\n {b}]")),
            ("a.json", format!("{a}\n{b}")),
            ("a.json", format!(r#"{{"page":1,"data":[{a},{b}]}}"#)),
        ] {
            let (kind, rows, _) = all(name, &t);
            assert_eq!(
                (kind, &rows),
                (
                    SheetKind::Json,
                    &want
                        .iter()
                        .map(|r| r.iter().map(|c| c.to_string()).collect())
                        .collect()
                ),
                "{t}"
            );
        }
        assert_eq!(all("a.jsonl", &format!("{a}\n\n{b}\n")).2, [0, 1, 3]);
        let e = load("a.jsonl", &[format!("{a}\n{{\"id\":").as_bytes()]).2;
        assert!(e.unwrap_err().contains('2'));
    }

    #[test]
    fn text_without_columns_keeps_each_line_whole() {
        let t =
            "2026-01-02 10:00 INFO  user=ana took 12ms\n\n2026-01-02 10:01 WARN  disk, at \"90%\n";
        let (kind, rows, lines) = all("a.log", t);
        assert_eq!(kind, SheetKind::Text);
        assert_eq!(rows[1], ["2026-01-02 10:01 WARN  disk, at \"90%"]);
        assert_eq!(lines, [1, 3]);
        assert_eq!(all("a.txt", "a;b\n1;2\n").0, SheetKind::Table);
        assert!(load("a.pdf", &[b"%PDF"]).2.is_err());
        assert!(load("a.txt", &[b"a\0b"]).2.is_err());
    }

    #[test]
    fn an_id_is_never_a_path() {
        assert!(rows(Path::new("/"), "../etc", 1, 0).is_err());
        assert!(close(Path::new("/"), "/tmp").is_err());
    }
}
