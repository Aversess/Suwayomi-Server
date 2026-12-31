//! The Mihon engine: Suwayomi-Server running headless (no web UI), which is what executes the
//! Java/Android extensions. This module starts it and talks to its GraphQL API.

pub mod extra;
mod social;

use crate::model::{Chapter, ChapterKey, Extension, ImageRef, Manga, MangaKey, Source};
use serde_json::{Value, json};
use std::io::Read;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub type Result<T> = std::result::Result<T, String>;

pub struct Engine {
    base: String,
    agent: ureq::Agent,
    pid: Option<u32>,
}

/// Every engine process we own, so that quitting can kill them even mid-startup.
static CHILDREN: Mutex<Vec<Child>> = Mutex::new(Vec::new());

pub fn kill_all() {
    for mut child in CHILDREN.lock().unwrap().drain(..) {
        let _ = child.kill();
        let _ = child.wait();
    }
}

const MANGA_FIELDS: &str = "id title author description genre thumbnailUrl inLibrary categories { nodes { id } } unreadCount downloadCount inLibraryAt";

impl Engine {
    fn with_base(base: String, pid: Option<u32>) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(180)))
            // The engine is local: never route it through a system HTTP proxy.
            .proxy(None)
            .build()
            .into();
        Self { base, agent, pid }
    }

    pub fn connect(url: &str) -> Result<Self> {
        let engine = Self::with_base(url.trim().trim_end_matches('/').to_owned(), None);
        engine.ping()?;
        Ok(engine)
    }

    /// Starts the server jar on a free loopback port and waits until it answers.
    pub fn start(java: &str, jar: &Path, root: &Path) -> Result<Self> {
        if !jar.is_file() {
            return Err(format!("Moteur introuvable : {}", jar.display()));
        }
        std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
        let port = TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| e.to_string())?.port();
        let log = std::fs::File::create(root.join("engine.log")).map_err(|e| e.to_string())?;
        let prop = |k: &str, v: &str| format!("-Dsuwayomi.tachidesk.config.server.{k}={v}");
        let mut command = Command::new(java);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // no console window
        let child = command
            .arg(prop("rootDir", &root.to_string_lossy()))
            .arg(prop("ip", "127.0.0.1"))
            .arg(prop("port", &port.to_string()))
            .arg(prop("webUIEnabled", "false"))
            .arg(prop("initialOpenInBrowserEnabled", "false"))
            .arg(prop("systemTrayEnabled", "false"))
            .arg(prop("kcefEnabled", "false"))
            .arg(prop("downloadAsCbz", "true"))
            .arg("-jar")
            .arg(jar)
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(|e| e.to_string())?)
            .stderr(log)
            .spawn()
            .map_err(|e| format!("Impossible de lancer Java ({java}) : {e}"))?;
        let pid = child.id();
        CHILDREN.lock().unwrap().push(child);
        let engine = Self::with_base(format!("http://127.0.0.1:{port}"), Some(pid));
        let started = Instant::now();
        loop {
            if engine.ping().is_ok() {
                return Ok(engine);
            }
            let running = CHILDREN.lock().unwrap().iter_mut().any(|c| c.id() == pid && matches!(c.try_wait(), Ok(None)));
            if !running || started.elapsed() > Duration::from_secs(120) {
                return Err(format!("Le moteur n'a pas démarré, voir {}", root.join("engine.log").display()));
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    pub fn stop(&self) {
        let mut children = CHILDREN.lock().unwrap();
        if let Some(i) = children.iter().position(|c| Some(c.id()) == self.pid) {
            let mut child = children.swap_remove(i);
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn ping(&self) -> Result<()> {
        self.gql("{ aboutServer { version } }", json!({})).map(|_| ())
    }

    fn gql(&self, query: &str, variables: Value) -> Result<Value> {
        let mut response = self
            .agent
            .post(format!("{}/api/graphql", self.base))
            .send_json(json!({ "query": query, "variables": variables }))
            .map_err(|e| format!("Moteur injoignable : {e}"))?;
        let mut body: Value = response.body_mut().read_json().map_err(|e| e.to_string())?;
        if let Some(message) = body["errors"][0]["message"].as_str() {
            return Err(message.lines().next().unwrap_or_default().to_owned());
        }
        Ok(body["data"].take())
    }

    fn absolute(&self, url: &str) -> String {
        if url.starts_with('/') { format!("{}{url}", self.base) } else { url.to_owned() }
    }

    pub fn download(&self, url: &str) -> Result<Vec<u8>> {
        let mut response = self.agent.get(url).call().map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        response.body_mut().as_reader().take(128 << 20).read_to_end(&mut out).map_err(|e| e.to_string())?;
        Ok(out)
    }

    fn manga(&self, v: &Value) -> Manga {
        let text = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
        Manga {
            key: MangaKey::Remote(v["id"].as_i64().unwrap_or_default()),
            title: text("title"),
            author: text("author"),
            description: text("description"),
            genres: list(&v["genre"]).iter().filter_map(|g| g.as_str().map(str::to_owned)).collect(),
            cover: v["thumbnailUrl"].as_str().map(|u| ImageRef::Url(self.absolute(u))),
            in_library: v["inLibrary"].as_bool().unwrap_or_default(),
            unread: v["unreadCount"].as_u64().unwrap_or_default() as usize,
            downloads: v["downloadCount"].as_u64().unwrap_or_default() as usize,
            added: social::number(&v["inLibraryAt"]),
            categories: list(&v["categories"]["nodes"]).iter().filter_map(|c| c["id"].as_i64()).collect(),
        }
    }

    pub fn library(&self) -> Result<Vec<Manga>> {
        let data = self.gql(&format!("{{ mangas(condition: {{inLibrary: true}}) {{ nodes {{ {MANGA_FIELDS} }} }} }}"), json!({}))?;
        Ok(list(&data["mangas"]["nodes"]).iter().map(|m| self.manga(m)).collect())
    }

    pub fn sources(&self) -> Result<Vec<Source>> {
        let data = self.gql("{ sources { nodes { id displayName lang supportsLatest } } }", json!({}))?;
        let mut out: Vec<Source> = list(&data["sources"]["nodes"])
            .iter()
            // Source 0 is the server's own local source; local files are read natively here.
            .filter(|s| s["id"].as_str() != Some("0"))
            .map(|s| Source {
                id: s["id"].as_str().unwrap_or_default().to_owned(),
                name: s["displayName"].as_str().unwrap_or_default().to_owned(),
                lang: s["lang"].as_str().unwrap_or_default().to_owned(),
                supports_latest: s["supportsLatest"].as_bool().unwrap_or_default(),
            })
            .collect();
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        Ok(out)
    }

    /// `kind` is POPULAR, LATEST or SEARCH. Returns the page and whether another one exists.
    pub fn browse(&self, source: &str, kind: &str, query: &str, page: u32, filters: &[Value]) -> Result<(Vec<Manga>, bool)> {
        let data = self.gql(
            &format!("mutation($input: FetchSourceMangaInput!) {{ fetchSourceManga(input: $input) {{ hasNextPage mangas {{ {MANGA_FIELDS} }} }} }}"),
            json!({ "input": { "source": source, "type": kind, "page": page, "query": query, "filters": filters } }),
        )?;
        let result = &data["fetchSourceManga"];
        let mangas = list(&result["mangas"]).iter().map(|m| self.manga(m)).collect();
        Ok((mangas, result["hasNextPage"].as_bool().unwrap_or_default()))
    }

    /// Refreshes details and chapters from the source, falling back to what is already stored.
    pub fn details(&self, id: i64) -> Result<(Manga, Vec<Chapter>, Option<String>)> {
        let refresh = self.gql(
            "mutation($id: Int!) { fetchMangaAndChapters(input: {id: $id, fetchManga: true, fetchChapters: true}) { clientMutationId } }",
            json!({ "id": id }),
        );
        let data = self.gql(
            &format!(
                "query($id: Int!) {{ manga(id: $id) {{ {MANGA_FIELDS} }} \
                 chapters(condition: {{mangaId: $id}}, order: [{{by: SOURCE_ORDER, byType: ASC}}]) {{ nodes {{ id name isRead isBookmarked lastPageRead isDownloaded }} }} }}"
            ),
            json!({ "id": id }),
        )?;
        let chapters = list(&data["chapters"]["nodes"])
            .iter()
            .map(|c| Chapter {
                bookmarked: c["isBookmarked"].as_bool().unwrap_or_default(),
                downloaded: c["isDownloaded"].as_bool().unwrap_or_default(),
                key: ChapterKey::Remote(c["id"].as_i64().unwrap_or_default()),
                name: c["name"].as_str().unwrap_or_default().to_owned(),
                read: c["isRead"].as_bool().unwrap_or_default(),
                last_page: c["lastPageRead"].as_u64().unwrap_or_default() as usize,
            })
            .collect();
        Ok((self.manga(&data["manga"]), chapters, refresh.err()))
    }

    pub fn set_in_library(&self, id: i64, value: bool) -> Result<()> {
        self.gql(
            "mutation($id: Int!, $v: Boolean!) { updateManga(input: {id: $id, patch: {inLibrary: $v}}) { clientMutationId } }",
            json!({ "id": id, "v": value }),
        )
        .map(|_| ())
    }

    pub fn pages(&self, chapter: i64) -> Result<Vec<ImageRef>> {
        let data = self.gql(
            "mutation($id: Int!) { fetchChapterPages(input: {chapterId: $id}) { pages } }",
            json!({ "id": chapter }),
        )?;
        Ok(list(&data["fetchChapterPages"]["pages"])
            .iter()
            .filter_map(|p| p.as_str())
            .map(|p| ImageRef::Url(self.absolute(p)))
            .collect())
    }

    pub fn set_progress(&self, chapter: i64, page: usize, read: bool) -> Result<()> {
        self.gql(
            "mutation($id: Int!, $p: Int!, $r: Boolean!) { updateChapter(input: {id: $id, patch: {lastPageRead: $p, isRead: $r}}) { clientMutationId } }",
            json!({ "id": chapter, "p": page, "r": read }),
        )
        .map(|_| ())
    }

    pub fn add_repo(&self, url: &str) -> Result<()> {
        self.gql(
            "mutation($u: String!) { addExtensionStore(input: {indexUrl: $u}) { clientMutationId } }",
            json!({ "u": url }),
        )
        .map(|_| ())
    }

    pub fn extensions(&self) -> Result<Vec<Extension>> {
        let data = self.gql(
            "mutation { fetchExtensions(input: {}) { extensions { pkgName name lang versionName isInstalled hasUpdate } } }",
            json!({}),
        )?;
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let mut out: Vec<Extension> = list(&data["fetchExtensions"]["extensions"])
            .iter()
            .map(|e| Extension {
                pkg: text(&e["pkgName"]),
                name: text(&e["name"]),
                lang: text(&e["lang"]),
                version: text(&e["versionName"]),
                installed: e["isInstalled"].as_bool().unwrap_or_default(),
                has_update: e["hasUpdate"].as_bool().unwrap_or_default(),
            })
            .collect();
        out.sort_by_key(|e| (!e.installed, e.name.to_lowercase()));
        Ok(out)
    }

    /// `action` is install, update or uninstall.
    pub fn change_extension(&self, pkg: &str, action: &str) -> Result<()> {
        self.gql(
            "mutation($id: String!, $patch: UpdateExtensionPatchInput!) { updateExtension(input: {id: $id, patch: $patch}) { clientMutationId } }",
            json!({ "id": pkg, "patch": { action: true } }),
        )
        .map(|_| ())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
