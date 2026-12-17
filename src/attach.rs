//! Files attached to a message: images, text and PDFs. Checked when they come in, kept in the
//! conversation's own folder, and read again for each reply that still shows the line.

use anyhow::{Result, bail};
use std::path::{Path, PathBuf};

/// Most files one message may carry.
pub const MAX_FILES: usize = 8;
/// Most images and PDFs one reply is sent, newest first: each is sent whole every time.
pub const MAX_SENT: usize = 8;
const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
const MAX_PDF_BYTES: usize = 20 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 200 * 1024;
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
fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.into();
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    (2..).map(|n| format!("{stem} ({n}){ext}")).find(|name| !taken(name)).unwrap()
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
    format!("\n\nFiles attached to the conversation:\n{}", parts.join("\n\n"))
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
    fn a_taken_name_gets_a_number() {
        let taken = ["a.png", "a (2).png", "README"];
        let taken = |name: &str| taken.contains(&name);
        assert_eq!(free_name("b.png", taken), "b.png");
        assert_eq!(free_name("a.png", taken), "a (3).png");
        assert_eq!(free_name("README", taken), "README (2)");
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
