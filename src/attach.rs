//! Files attached to a message: images, text and PDFs. Checked when they come in, kept in the
//! conversation's own folder, and read again for each reply that still shows the line.

use anyhow::{Result, bail};
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Most files one message may carry.
pub const MAX_FILES: usize = 8;
/// Most images and PDFs one reply is sent, newest first: each is sent whole every time.
pub const MAX_SENT: usize = 8;
pub(crate) const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
const MAX_PDF_BYTES: usize = 20 * 1024 * 1024;
pub const MAX_TEXT_BYTES: usize = 200 * 1024;
/// Most characters of all text files and PDF text in one prompt; the oldest go first.
pub const MAX_TEXT_CHARS: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Image(&'static str),
    Text,
    Pdf,
}

impl Kind {
    /// What the page calls it.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Image(_) => "image",
            Kind::Text => "text",
            Kind::Pdf => "pdf",
        }
    }
}

/// A file as it came in, from the picker, a paste or a drop.
#[derive(Clone, Debug)]
pub struct Upload {
    pub name: String,
    pub kind: Kind,
    pub bytes: Vec<u8>,
}

/// A kept file, read again for a reply.
#[derive(Clone, Debug)]
pub struct Attachment {
    pub name: String,
    pub kind: Kind,
    pub bytes: Vec<u8>,
}

/// What a file is, by its first bytes: an image, a PDF, or else text if it reads as such.
pub fn kind_of(bytes: &[u8]) -> Option<Kind> {
    let image = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    };
    if let Some(mime) = image {
        return Some(Kind::Image(mime));
    }
    if bytes.starts_with(b"%PDF-") {
        return Some(Kind::Pdf);
    }
    let text = std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).is_ok() && !bytes.contains(&0);
    text.then_some(Kind::Text)
}

/// A plain file name: no folders, no characters Windows refuses, never empty.
pub fn clean_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = last
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        .collect::<String>()
        .trim()
        .trim_matches('.')
        .chars()
        .take(120)
        .collect();
    if clean.is_empty() { "file".into() } else { clean }
}

/// Check a file that came in: a kind we take, and not too big for it.
pub fn upload(name: &str, bytes: Vec<u8>) -> Result<Upload> {
    let name = clean_name(name);
    let Some(kind) = kind_of(&bytes) else {
        bail!("{name} is not an image, a text file or a PDF");
    };
    let limit = match kind {
        Kind::Image(_) => MAX_IMAGE_BYTES,
        Kind::Pdf => MAX_PDF_BYTES,
        Kind::Text => MAX_TEXT_BYTES,
    };
    if bytes.len() > limit {
        bail!("{name} is over {} for a {}", size(limit as u64), kind.label());
    }
    if bytes.is_empty() {
        bail!("{name} is empty");
    }
    Ok(Upload { name, kind, bytes })
}

static FILE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<file\s+name\s*=\s*["']([^"'>]*)["']\s*>(.*?)(?:</file(?:\s[^<>]*)?>|$)"#).unwrap()
});

/// Take the `<file name="...">` blocks a seat wrote out of its reply. Returns the rest, the
/// files as if uploaded (text only, checked as `upload` checks), and why any was left out.
pub fn take_files(raw: &str) -> (String, Vec<Upload>, Vec<String>) {
    let (mut files, mut refused) = (Vec::new(), Vec::new());
    for found in FILE.captures_iter(raw) {
        let text = found[2].strip_prefix("\r\n").or_else(|| found[2].strip_prefix('\n')).unwrap_or(&found[2]);
        let text = text.trim_end_matches([' ', '\t']).trim_end_matches(['\r', '\n']);
        let name = clean_name(&found[1]);
        if files.len() == MAX_FILES {
            refused.push(format!("{name} left out: more than {MAX_FILES} files"));
            continue;
        }
        match upload(&name, format!("{text}\n").into_bytes()) {
            Ok(file) if file.kind == Kind::Text => files.push(file),
            Ok(_) => refused.push(format!("{name} left out: not text")),
            Err(why) => refused.push(format!("{why:#}")),
        }
    }
    (FILE.replace_all(raw, " ").into_owned(), files, refused)
}

/// Whether a text file is an SVG drawing: its first element, after any declaration, comments
/// or doctype, is `<svg`.
pub fn is_svg(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)) else {
        return false;
    };
    let mut rest = text.trim_start();
    loop {
        let skip = [("<?", "?>"), ("<!--", "-->"), ("<!", ">")].iter().find(|(open, _)| rest.starts_with(open));
        match skip {
            Some((_, close)) => match rest.find(close) {
                Some(at) => rest = rest[at + close.len()..].trim_start(),
                None => return false,
            },
            None => break,
        }
    }
    rest.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("<svg"))
        && rest[4..].starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/')
}

/// Whether a kept file is safe to open in its viewer: an image or a PDF by its bytes and by its
/// name, since the name picks the program that opens it.
pub fn viewable(name: &Path, bytes: &[u8]) -> bool {
    let ext = name.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match kind_of(bytes) {
        Some(Kind::Image(_)) => ["png", "jpg", "jpeg", "gif", "webp"].contains(&ext.as_str()),
        Some(Kind::Pdf) => ext == "pdf",
        _ => false,
    }
}

/// A size the way people read it.
pub fn size(bytes: u64) -> String {
    match bytes {
        b if b >= 1024 * 1024 => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
        b if b >= 1024 => format!("{} KB", b.div_ceil(1024)),
        b => format!("{b} bytes"),
    }
}

/// The folder a conversation's files are kept in.
pub fn folder(conversations: &Path, id: u64) -> PathBuf {
    conversations.join(id.to_string())
}

/// Keep the files of one message in the conversation's folder, each under a name not taken
/// yet there. Returns the names they were kept under.
pub fn store(dir: &Path, uploads: &[Upload]) -> Result<Vec<String>> {
    std::fs::create_dir_all(dir)?;
    let mut names = Vec::new();
    for upload in uploads {
        let name = free_name(&upload.name, |name| dir.join(name).exists());
        std::fs::write(dir.join(&name), &upload.bytes)?;
        names.push(name);
    }
    Ok(names)
}

/// `name`, or `name (2).ext` and so on while it is taken.
pub fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.into();
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    (2..).map(|n| format!("{stem} ({n}){ext}")).find(|name| !taken(name)).unwrap()
}

/// A path in `dir` like `name` that is not taken yet: `name (2).ext` and on if it is.
pub fn untaken(dir: &Path, name: &str) -> PathBuf {
    dir.join(free_name(name, |name| dir.join(name).exists()))
}

/// Read kept files back for a reply. One gone or unreadable is left out.
pub fn load(dir: &Path, names: &[String]) -> Vec<Attachment> {
    names
        .iter()
        .filter_map(|name| {
            let bytes = std::fs::read(dir.join(clean_name(name))).ok()?;
            let kind = kind_of(&bytes)?;
            Some(Attachment { name: name.clone(), kind, bytes })
        })
        .collect()
}

/// The text of a text file or a PDF, for the prompt. None for an image, or a PDF with no text.
pub fn text_of(file: &Attachment) -> Option<String> {
    match file.kind {
        Kind::Text => {
            let bytes = file.bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&file.bytes);
            Some(String::from_utf8_lossy(bytes).into_owned())
        }
        Kind::Pdf => {
            // The PDF parser panics on some broken files.
            let bytes = file.bytes.clone();
            let text = std::panic::catch_unwind(move || pdf_extract::extract_text_from_mem(&bytes)).ok()?.ok()?;
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_string())
        }
        Kind::Image(_) => None,
    }
}

/// The files written out for the prompt, oldest left out first past `MAX_TEXT_CHARS`. `seen`
/// says whether a model takes this kind whole (and is not given its text); an image it does
/// not take is named with a note.
pub fn written(files: &[Attachment], seen: impl Fn(Kind) -> bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut chars = 0;
    for file in files.iter().rev() {
        let part = if seen(file.kind) {
            continue;
        } else if let Kind::Image(_) = file.kind {
            format!("(Image {}: you cannot see images here.)", file.name)
        } else if let Some(text) = text_of(file) {
            format!("<file name=\"{}\">\n{}\n</file>", file.name.replace('"', "'"), text)
        } else {
            format!("(File {}: no text could be read from it.)", file.name)
        };
        chars += part.chars().count();
        if chars > MAX_TEXT_CHARS {
            parts.push(format!("(File {}: left out, too much text.)", file.name));
            continue;
        }
        parts.push(part);
    }
    parts.reverse();
    if parts.is_empty() {
        return String::new();
    }
    format!("Files attached to the conversation:\n{}\n\n", parts.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_go_by_the_first_bytes() {
        assert_eq!(kind_of(b"\x89PNG\r\n\x1a\nrest"), Some(Kind::Image("image/png")));
        assert_eq!(kind_of(&[0xff, 0xd8, 0xff, 0xe0]), Some(Kind::Image("image/jpeg")));
        assert_eq!(kind_of(b"RIFF\0\0\0\0WEBPVP8 "), Some(Kind::Image("image/webp")));
        assert_eq!(kind_of(b"%PDF-1.7"), Some(Kind::Pdf));
        assert_eq!(kind_of("fn main() {} // æøå".as_bytes()), Some(Kind::Text));
        assert_eq!(kind_of(b"MZ\x90\0\x03"), None);
        assert_eq!(kind_of(&[0xc3, 0x28]), None);
    }

    #[test]
    fn names_are_plain_file_names() {
        assert_eq!(clean_name(r"C:\Users\me\shot.png"), "shot.png");
        assert_eq!(clean_name("../../etc/passwd"), "passwd");
        assert_eq!(clean_name("a<b>:c?.txt"), "abc.txt");
        assert_eq!(clean_name(".."), "file");
        assert_eq!(clean_name(""), "file");
    }

    #[test]
    fn uploads_are_checked() {
        assert!(upload("x.exe", b"MZ\x90\0".to_vec()).is_err());
        assert!(upload("big.txt", vec![b'a'; MAX_TEXT_BYTES + 1]).is_err());
        assert!(upload("empty.txt", Vec::new()).is_err());
        let ok = upload("dir/notes.md", b"# Hi".to_vec()).unwrap();
        assert_eq!((ok.name.as_str(), ok.kind), ("notes.md", Kind::Text));
    }

    #[test]
    fn a_seats_files_are_taken_out_of_its_reply() {
        let raw = "Here it is. <file name=\"../house.svg\">\n<svg></svg>\n</file> And <file name='a.md'>\n# A";
        let (rest, files, refused) = take_files(raw);
        assert_eq!(rest, "Here it is.   And  ");
        assert_eq!(files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["house.svg", "a.md"]);
        assert_eq!(files[0].bytes, b"<svg></svg>\n");
        assert_eq!(files[1].bytes, b"# A\n");
        assert!(refused.is_empty());
        let big = format!("<file name=\"big.txt\">{}</file>", "a".repeat(MAX_TEXT_BYTES + 1));
        let (_, files, refused) = take_files(&big);
        assert!(files.is_empty() && refused[0].starts_with("big.txt is over"), "{refused:?}");
        let many = "<file name=\"x.txt\">x</file>".repeat(MAX_FILES + 1);
        let (_, files, refused) = take_files(&many);
        assert_eq!((files.len(), refused.len()), (MAX_FILES, 1));
        assert_eq!(take_files("No files.").0, "No files.");
        // The closing tag may repeat the name; a longer tag in the text does not close it.
        let (rest, files, _) = take_files("<file name=\"a.xml\"><file-list></file-list></file name=\"a.xml\"> Done.");
        assert_eq!((rest.trim(), &files[0].bytes[..]), ("Done.", &b"<file-list></file-list>\n"[..]));
    }

    #[test]
    fn svg_goes_by_its_first_element() {
        assert!(is_svg(b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>"));
        assert!(is_svg(b"\xef\xbb\xbf<?xml version=\"1.0\"?>\n<!-- drawn -->\n<!DOCTYPE svg>\n<SVG>"));
        assert!(!is_svg(b"<svgx>"));
        assert!(!is_svg(b"<html><svg></svg></html>"));
        assert!(!is_svg(b"<!-- never closed <svg>"));
        assert!(!is_svg(b"\x89PNG"));
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let taken = ["a.png", "a (2).png", "README"];
        let taken = |name: &str| taken.contains(&name);
        assert_eq!(free_name("b.png", taken), "b.png");
        assert_eq!(free_name("a.png", taken), "a (3).png");
        assert_eq!(free_name("README", taken), "README (2)");
    }

    #[test]
    fn a_taken_path_gets_a_number() {
        let dir = std::env::temp_dir().join(format!("roundtable-untaken-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Talk")).unwrap();
        std::fs::write(dir.join("a.zip"), b"").unwrap();
        assert_eq!(untaken(&dir, "b.zip"), dir.join("b.zip"));
        assert_eq!(untaken(&dir, "a.zip"), dir.join("a (2).zip"));
        assert_eq!(untaken(&dir, "Talk"), dir.join("Talk (2)"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_images_and_pdfs_open_in_a_viewer() {
        let png = b"\x89PNG\r\n\x1a\nrest";
        assert!(viewable(Path::new("a.PNG"), png));
        assert!(viewable(Path::new("a.pdf"), b"%PDF-1.7"));
        assert!(!viewable(Path::new("a.bat"), png));
        assert!(!viewable(Path::new("a.png"), b"%PDF-1.7"));
        assert!(!viewable(Path::new("a.pdf"), b"@echo off"));
        assert!(!viewable(Path::new("a.txt"), b"text"));
        assert!(!viewable(Path::new("png"), png));
    }

    #[test]
    fn files_are_kept_and_read_back() {
        let dir = std::env::temp_dir().join(format!("roundtable-attach-{}", std::process::id()));
        let files = [upload("a.txt", b"one".to_vec()).unwrap(), upload("a.txt", b"two".to_vec()).unwrap()];
        let names = store(&dir, &files).unwrap();
        assert_eq!(names, ["a.txt", "a (2).txt"]);
        let back = load(&dir, &[names[1].clone(), "gone.txt".into()]);
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].bytes, b"two");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_goes_in_the_prompt_and_unseen_images_are_named() {
        let file = |name: &str, kind, bytes: &[u8]| Attachment { name: name.into(), kind, bytes: bytes.to_vec() };
        let files = [file("shot.png", Kind::Image("image/png"), b""), file("notes.md", Kind::Text, b"# Plan")];
        let blind = written(&files, |_| false);
        assert!(blind.contains("(Image shot.png: you cannot see images here.)"));
        assert!(blind.contains("<file name=\"notes.md\">\n# Plan\n</file>"));
        let sees = written(&files, |kind| matches!(kind, Kind::Image(_)));
        assert!(!sees.contains("shot.png") && sees.contains("notes.md"));
        assert_eq!(written(&files[..1], |_| true), "");
    }

    #[test]
    fn too_much_text_leaves_the_oldest_out() {
        let big = vec![b'a'; MAX_TEXT_CHARS / 2 + 100];
        let files = [
            Attachment { name: "old.txt".into(), kind: Kind::Text, bytes: big.clone() },
            Attachment { name: "new.txt".into(), kind: Kind::Text, bytes: big },
        ];
        let shown = written(&files, |_| false);
        assert!(shown.contains("(File old.txt: left out, too much text.)"));
        assert!(shown.contains("<file name=\"new.txt\">"));
    }
}
