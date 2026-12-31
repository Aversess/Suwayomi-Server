//! Types shared by the local library and the Mihon engine.

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ImageRef {
    File(PathBuf),
    Zip(PathBuf, String),
    Url(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MangaKey {
    Local(PathBuf),
    Remote(i64),
}

#[derive(Debug, Clone)]
pub struct Manga {
    pub key: MangaKey,
    pub title: String,
    pub author: String,
    pub description: String,
    pub genres: Vec<String>,
    pub cover: Option<ImageRef>,
    pub in_library: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChapterKey {
    Local(PathBuf),
    Remote(i64),
}

#[derive(Debug, Clone)]
pub struct Chapter {
    pub key: ChapterKey,
    pub name: String,
    pub read: bool,
    pub last_page: usize,
}

#[derive(Debug, Clone)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub lang: String,
    pub supports_latest: bool,
}

#[derive(Debug, Clone)]
pub struct Extension {
    pub pkg: String,
    pub name: String,
    pub lang: String,
    pub version: String,
    pub installed: bool,
    pub has_update: bool,
}
