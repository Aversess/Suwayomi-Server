//! Local library, read natively: one folder per series, chapters as sub-folders or CBZ/ZIP.

use crate::model::{Chapter, ChapterKey, ImageRef, Manga, MangaKey};
use std::cmp::Ordering;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const IMAGE_EXTENSIONS: [&str; 6] = ["jpg", "jpeg", "png", "webp", "gif", "bmp"];

fn has_extension(path: &str, list: &[&str]) -> bool {
    path.rsplit_once('.').is_some_and(|(_, e)| list.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

fn is_archive(p: &Path) -> bool {
    p.is_file() && has_extension(&p.to_string_lossy(), &["cbz", "zip"])
}

/// "page 2" sorts before "page 10".
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.next_if(char::is_ascii_digit) {
                        s.push(c);
                    }
                    s.trim_start_matches('0').to_owned()
                };
                let (m, n) = (take(&mut a), take(&mut b));
                match m.len().cmp(&n.len()).then(m.cmp(&n)) {
                    Ordering::Equal => {}
                    other => return other,
                }
            }
            (x, y) => {
                match x.map(|c| c.to_ascii_lowercase()).cmp(&y.map(|c| c.to_ascii_lowercase())) {
                    Ordering::Equal => {}
                    other => return other,
                }
                a.next();
                b.next();
            }
        }
    }
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
        .collect();
    v.sort_by(|a, b| natural(&a.to_string_lossy(), &b.to_string_lossy()));
    v
}

fn name_of(p: &Path) -> String {
    let os = if p.is_file() { p.file_stem() } else { p.file_name() };
    os.unwrap_or_default().to_string_lossy().into_owned()
}

fn is_image(p: &Path) -> bool {
    p.is_file() && has_extension(&p.to_string_lossy(), &IMAGE_EXTENSIONS)
}

fn chapter_paths(series: &Path) -> Vec<PathBuf> {
    if is_archive(series) {
        return vec![series.to_owned()];
    }
    let all = entries(series);
    let found: Vec<PathBuf> = all
        .iter()
        .filter(|p| is_archive(p) || (p.is_dir() && entries(p).iter().any(|f| is_image(f))))
        .cloned()
        .collect();
    // A folder holding only images is a one-shot.
    if found.is_empty() && all.iter().any(|p| is_image(p)) { vec![series.to_owned()] } else { found }
}

pub fn pages(chapter: &Path) -> io::Result<Vec<ImageRef>> {
    if chapter.is_dir() {
        return Ok(entries(chapter).into_iter().filter(|p| is_image(p)).map(ImageRef::File).collect());
    }
    let zip = zip::ZipArchive::new(fs::File::open(chapter)?).map_err(io::Error::other)?;
    let mut names: Vec<String> = zip
        .file_names()
        .filter_map(|n| n.ok())
        .filter(|n| has_extension(n, &IMAGE_EXTENSIONS) && !n.starts_with("__MACOSX"))
        .map(|n| n.into_owned())
        .collect();
    names.sort_by(|a, b| natural(a, b));
    Ok(names.into_iter().map(|n| ImageRef::Zip(chapter.to_owned(), n)).collect())
}

pub fn read_zip(archive: &Path, name: &str) -> io::Result<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(fs::File::open(archive)?).map_err(io::Error::other)?;
    let file = zip.by_name(name).map_err(io::Error::other)?;
    let mut out = Vec::new();
    // Cap a single page so a hostile archive cannot exhaust memory.
    file.take(128 << 20).read_to_end(&mut out)?;
    Ok(out)
}

pub fn scan(root: &Path) -> Vec<Manga> {
    entries(root)
        .into_iter()
        .filter_map(|path| {
            let chapters = chapter_paths(&path);
            let first = chapters.first()?;
            let cover = entries(&path)
                .into_iter()
                .find(|p| is_image(p) && name_of(p).eq_ignore_ascii_case("cover"))
                .map(ImageRef::File)
                .or_else(|| pages(first).ok()?.into_iter().next());
            Some(Manga {
                title: name_of(&path),
                author: String::new(),
                description: format!("{} chapitre(s) sur cet ordinateur.", chapters.len()),
                genres: Vec::new(),
                cover,
                in_library: true,
                categories: Vec::new(),
                unread: 0,
                downloads: 0,
                added: 0,
                key: MangaKey::Local(path),
            })
        })
        .collect()
}

pub fn chapters(series: &Path) -> Vec<Chapter> {
    chapter_paths(series)
        .into_iter()
        .map(|p| Chapter { name: name_of(&p), key: ChapterKey::Local(p), read: false, last_page: 0, downloaded: false, bookmarked: false })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn natural_order() {
        let mut v = vec!["p10.png", "p2.png", "P1.png", "p002b.png"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["P1.png", "p2.png", "p002b.png", "p10.png"]);
    }

    #[test]
    fn scans_folders_and_archives() {
        let root = std::env::temp_dir().join(format!("suwayomi-scan-{}", std::process::id()));
        let series = root.join("Série");
        fs::create_dir_all(series.join("Chapitre 1")).unwrap();
        fs::write(series.join("Chapitre 1/1.png"), b"x").unwrap();
        let mut zip = zip::ZipWriter::new(fs::File::create(series.join("Chapitre 2.cbz")).unwrap());
        for name in ["10.jpg", "9.jpg", "info.txt"] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(name.as_bytes()).unwrap();
        }
        zip.finish().unwrap();

        let found = scan(&root);
        let list = chapters(&series);
        let second = pages(&series.join("Chapitre 2.cbz")).unwrap();
        let bytes = read_zip(&series.join("Chapitre 2.cbz"), "9.jpg").unwrap();
        fs::remove_dir_all(&root).unwrap();

        assert_eq!(found.len(), 1);
        assert_eq!(list.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Chapitre 1", "Chapitre 2"]);
        assert_eq!(second.len(), 2);
        assert!(matches!(&second[0], ImageRef::Zip(_, n) if n == "9.jpg"));
        assert_eq!(bytes, b"9.jpg");
    }
}
