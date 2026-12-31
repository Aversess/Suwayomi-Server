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
    pub categories: Vec<i64>,
    pub unread: usize,
    pub downloads: usize,
    pub added: i64,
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
    pub downloaded: bool,
    pub bookmarked: bool,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tri {
    Ignore,
    Include,
    Exclude,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterKind {
    Label,
    Select(Vec<String>, usize),
    Text(String),
    Check(bool),
    Tri(Tri),
    Sort(Vec<String>, Option<(usize, bool)>),
    Group(Vec<Filter>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filter {
    pub position: usize,
    pub name: String,
    pub initial: FilterKind,
    pub kind: FilterKind,
}

#[derive(Debug, Clone)]
pub enum PreferenceKind {
    Switch(bool),
    Check(bool),
    Text(String),
    /// Selected value and (label, value) entries.
    List(String, Vec<(String, String)>),
    Multi(Vec<String>, Vec<(String, String)>),
}

#[derive(Debug, Clone)]
pub struct Preference {
    pub position: usize,
    pub title: String,
    pub summary: String,
    pub kind: PreferenceKind,
}

#[derive(Debug, Clone)]
pub struct Category {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct Download {
    pub manga: String,
    pub chapter: String,
    pub state: String,
    pub progress: f32,
}

/// A line of the history or updates feeds. `time` is in seconds since the epoch.
#[derive(Debug, Clone)]
pub struct Activity {
    pub manga: Manga,
    pub chapter: ChapterKey,
    pub name: String,
    pub page: usize,
    pub read: bool,
    pub time: i64,
}

#[derive(Debug, Clone, Default)]
pub struct ServerSettings {
    pub downloads_path: String,
    pub auto_download: bool,
    /// 0 disables automatic library updates.
    pub update_hours: f64,
    pub flaresolverr: bool,
    pub flaresolverr_url: String,
}
