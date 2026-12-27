//! A Word, Excel or PowerPoint file is a zip of parts that name each other.
//! Every part is kept, so that saving never loses what was not looked at.

use crate::xml::Element;
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Write},
    path::Path,
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

/// More than any ordinary document. A small file can claim to hold far more.
const MOST: u64 = 600_000_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trouble {
    Locked,
    Damaged,
    /// A kind that this can't open.
    Other,
}

#[derive(Clone, Default)]
pub struct Pack {
    parts: Vec<(String, Vec<u8>)>,
    places: HashMap<String, usize>,
}

/// One part's mention of another.
#[derive(Clone, PartialEq, Debug)]
pub struct Link {
    pub id: String,
    /// The last word of its kind, such as "image".
    pub kind: String,
    /// The part it leads to, or the address when it is outside.
    pub to: String,
    pub outside: bool,
}

impl Pack {
    pub fn open(path: &Path) -> Result<Self, Trouble> {
        let bytes = std::fs::read(path).map_err(|_| Trouble::Damaged)?;
        Self::read(&bytes)
    }

    pub fn read(bytes: &[u8]) -> Result<Self, Trouble> {
        // Office puts a document with a password inside an older kind of file.
        if bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
            let name: Vec<u8> = "EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes).collect();
            return Err(if bytes.windows(name.len()).any(|part| part == name) { Trouble::Locked } else { Trouble::Other });
        }
        let mut archive = ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| Trouble::Damaged)?;
        let mut pack = Self::default();
        let mut whole = 0;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).map_err(|_| Trouble::Damaged)?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().map_err(|_| Trouble::Damaged)?.trim_start_matches('/').replace('\\', "/");
            let mut part = Vec::new();
            entry.by_ref().take(MOST - whole + 1).read_to_end(&mut part).map_err(|_| Trouble::Damaged)?;
            whole += part.len() as u64;
            if whole > MOST {
                return Err(Trouble::Damaged);
            }
            pack.put(&name, part);
        }
        Ok(pack)
    }

    /// The file as it will be. Nothing is on the disk yet.
    pub fn bytes(&self) -> Option<Vec<u8>> {
        let mut writer = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, part) in &self.parts {
            // Pictures are already as small as they get.
            let packed = !matches!(name.rsplit('.').next(), Some("png" | "jpg" | "jpeg" | "gif"));
            // OpenDocument wants its kind first, and not packed.
            let packed = packed && name != "mimetype";
            let options = SimpleFileOptions::default().compression_method(if packed { CompressionMethod::Deflated } else { CompressionMethod::Stored });
            writer.start_file(name.as_str(), options).ok()?;
            writer.write_all(part).ok()?;
        }
        Some(writer.finish().ok()?.into_inner())
    }

    pub fn put(&mut self, name: &str, part: Vec<u8>) {
        match self.places.get(&name.to_lowercase()) {
            Some(place) => self.parts[*place].1 = part,
            None => {
                self.places.insert(name.to_lowercase(), self.parts.len());
                self.parts.push((name.into(), part));
            }
        }
    }

    pub fn remove(&mut self, name: &str) {
        let name = name.to_lowercase();
        self.parts.retain(|(own, _)| own.to_lowercase() != name);
        self.places = self.parts.iter().enumerate().map(|(place, (name, _))| (name.to_lowercase(), place)).collect();
    }

    /// The names of all the parts that start like this.
    pub fn names(&self, start: &str) -> Vec<String> {
        self.parts.iter().map(|(name, _)| name).filter(|name| name.starts_with(start)).cloned().collect()
    }

    pub fn part(&self, name: &str) -> Option<&[u8]> {
        self.places.get(&name.to_lowercase()).map(|place| self.parts[*place].1.as_slice())
    }

    pub fn has(&self, name: &str) -> bool {
        self.places.contains_key(&name.to_lowercase())
    }

    pub fn xml(&self, name: &str) -> Option<Element> {
        Element::read(self.part(name)?)
    }

    fn links_name(part: &str) -> String {
        let (folder, name) = part.rsplit_once('/').unwrap_or(("", part));
        if folder.is_empty() { format!("_rels/{name}.rels") } else { format!("{folder}/_rels/{name}.rels") }
    }

    /// What a part mentions. An empty name is the whole file.
    pub fn links(&self, part: &str) -> Vec<Link> {
        let Some(list) = self.xml(&Self::links_name(part)) else { return Vec::new() };
        let folder = part.rsplit_once('/').map_or("", |(folder, _)| folder);
        list.elements()
            .filter_map(|link| {
                let outside = link.attr("TargetMode") == Some("External");
                let to = link.attr("Target")?;
                Some(Link {
                    id: link.attr("Id")?.into(),
                    kind: link.attr("Type")?.rsplit('/').next()?.into(),
                    to: if outside { to.into() } else { joined(folder, to) },
                    outside,
                })
            })
            .collect()
    }

    pub fn linked(&self, part: &str, kind: &str) -> Option<String> {
        self.links(part).into_iter().find(|link| link.kind == kind && !link.outside).map(|link| link.to)
    }

    /// Lets `part` mention another, and gives the name it is known by there.
    pub fn link(&mut self, part: &str, kind: &str, to: &str, outside: bool) -> String {
        if let Some(link) = self.links(part).into_iter().find(|link| link.kind == kind && link.to == to && link.outside == outside) {
            return link.id;
        }
        let name = Self::links_name(part);
        let mut list = self.xml(&name).unwrap_or_else(|| Element::with("Relationships", &[("xmlns", "http://schemas.openxmlformats.org/package/2006/relationships")]));
        let taken: Vec<&str> = list.elements().filter_map(|link| link.attr("Id")).collect();
        let id = (1..).map(|number| format!("rId{number}")).find(|id| !taken.contains(&id.as_str())).unwrap_or_default();
        let kind = format!("http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}");
        let target = if outside { to.to_owned() } else { format!("/{to}") };
        let mut link = Element::with("Relationship", &[("Id", &id), ("Type", &kind), ("Target", &target)]);
        if outside {
            link.set("TargetMode", "External");
        }
        list.push(link);
        self.put(&name, list.write());
        id
    }

    pub fn unlink(&mut self, part: &str, id: &str) {
        let name = Self::links_name(part);
        if let Some(mut list) = self.xml(&name) {
            list.kids.retain(|kid| !matches!(kid, crate::xml::Node::Element(link) if link.attr("Id") == Some(id)));
            self.put(&name, list.write());
        }
    }

    /// Copies what `from` mentions for `to`, which is a copy of it.
    pub fn copy_links(&mut self, from: &str, to: &str) {
        if let Some(list) = self.part(&Self::links_name(from)).map(<[u8]>::to_vec) {
            self.put(&Self::links_name(to), list);
        }
    }

    pub fn drop_part(&mut self, name: &str) {
        self.remove(name);
        self.remove(&Self::links_name(name));
        if let Some(mut kinds) = self.xml("[Content_Types].xml") {
            let full = format!("/{name}").to_lowercase();
            kinds.kids.retain(|kid| !matches!(kid, crate::xml::Node::Element(kind) if kind.attr("PartName").is_some_and(|part| part.to_lowercase() == full)));
            self.put("[Content_Types].xml", kinds.write());
        }
    }

    /// Says what kind of thing a part is, which every part needs.
    pub fn kind(&mut self, part: &str, kind: &str) {
        let Some(mut kinds) = self.xml("[Content_Types].xml") else { return };
        let full = format!("/{part}");
        if kinds.elements().any(|known| known.attr("PartName").is_some_and(|name| name.eq_ignore_ascii_case(&full))) {
            return;
        }
        kinds.push(Element::with("Override", &[("PartName", &full), ("ContentType", kind)]));
        self.put("[Content_Types].xml", kinds.write());
    }

    fn kind_of_ending(&mut self, ending: &str, kind: &str) {
        let Some(mut kinds) = self.xml("[Content_Types].xml") else { return };
        if !kinds.elements().any(|known| known.attr("Extension").is_some_and(|own| own.eq_ignore_ascii_case(ending))) {
            kinds.kids.insert(0, crate::xml::Node::Element(Element::with("Default", &[("Extension", ending), ("ContentType", kind)])));
            self.put("[Content_Types].xml", kinds.write());
        }
    }

    /// A name such as "word/media/image3.png" that nothing has yet.
    pub fn unused(&self, start: &str, ending: &str) -> String {
        (1..).map(|number| format!("{start}{number}.{ending}")).find(|name| !self.has(name)).unwrap_or_default()
    }

    /// Keeps a picture and lets `part` mention it.
    pub fn picture(&mut self, part: &str, bytes: &[u8]) -> String {
        let (ending, kind) = if bytes.starts_with(&[0xff, 0xd8]) { ("jpg", "image/jpeg") } else { ("png", "image/png") };
        let folder = part.split('/').next().unwrap_or("word");
        let name = self.unused(&format!("{folder}/media/image"), ending);
        self.put(&name, bytes.to_vec());
        self.kind_of_ending(ending, kind);
        self.link(part, "image", &name, false)
    }
}

/// Where "../media/image1.png" is when it is said in "ppt/slides".
fn joined(folder: &str, to: &str) -> String {
    if let Some(whole) = to.strip_prefix('/') {
        return whole.into();
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in to.split('/') {
        match part {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            part => parts.push(part),
        }
    }
    parts.join("/")
}

/// Writes a file only when all of it can be written, and swaps it in at once.
pub fn swap_in(path: &Path, bytes: &[u8]) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let part = path.with_file_name(format!(".~{name}.part"));
    let written = File::create(&part).and_then(|mut file| {
        // Whoever could read the document before still can, and nobody else.
        if let Ok(old) = std::fs::metadata(path) {
            let _ = file.set_permissions(old.permissions());
        }
        file.write_all(bytes)?;
        file.sync_all()
    });
    let done = written.is_ok() && std::fs::read(&part).is_ok_and(|now| now == bytes) && std::fs::rename(&part, path).is_ok();
    if !done {
        let _ = std::fs::remove_file(&part);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_and_their_links_go_round() {
        let mut pack = Pack::default();
        pack.put("[Content_Types].xml", br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#.to_vec());
        pack.put("ppt/slides/slide1.xml", b"<a/>".to_vec());
        let id = pack.picture("ppt/slides/slide1.xml", &[0xff, 0xd8, 1]);
        let again = Pack::read(&pack.bytes().unwrap()).unwrap();
        let link = &again.links("ppt/slides/slide1.xml")[0];
        assert_eq!((link.id.as_str(), link.kind.as_str(), link.to.as_str()), (id.as_str(), "image", "ppt/media/image1.jpg"));
        assert_eq!(again.part("PPT/media/image1.jpg"), Some(&[0xff, 0xd8, 1][..]));
        assert_eq!(joined("ppt/slides", "../media/a.png"), "ppt/media/a.png");
        assert_eq!(Pack::read(b"not a zip").err(), Some(Trouble::Damaged));
    }
}
