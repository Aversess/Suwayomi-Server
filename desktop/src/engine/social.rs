//! History, updates, bulk chapter actions and engine settings.

use super::{Engine, MANGA_FIELDS, Result, list};
use crate::model::*;
use serde_json::{Value, json};

/// GraphQL returns 64-bit timestamps as strings.
pub(super) fn number(v: &Value) -> i64 {
    v.as_i64().or_else(|| v.as_str()?.parse().ok()).unwrap_or_default()
}

impl Engine {
    fn activity(&self, filter: &str, order: &str, time: &str) -> Result<Vec<Activity>> {
        let query = format!(
            "{{ chapters(filter: {filter}, order: [{{by: {order}, byType: DESC}}], first: 120) \
             {{ nodes {{ id name isRead lastPageRead {time} manga {{ {MANGA_FIELDS} }} }} }} }}"
        );
        let data = self.gql(&query, json!({}))?;
        Ok(list(&data["chapters"]["nodes"])
            .iter()
            .map(|c| Activity {
                manga: self.manga(&c["manga"]),
                chapter: ChapterKey::Remote(number(&c["id"])),
                name: c["name"].as_str().unwrap_or_default().to_owned(),
                page: c["lastPageRead"].as_u64().unwrap_or_default() as usize,
                read: c["isRead"].as_bool().unwrap_or_default(),
                time: number(&c[time]),
            })
            .collect())
    }

    pub fn history(&self) -> Result<Vec<Activity>> {
        let mut all = self.activity("{lastReadAt: {greaterThan: \"0\"}}", "LAST_READ_AT", "lastReadAt")?;
        // One line per series: the chapter read last.
        let mut seen = std::collections::HashSet::new();
        all.retain(|a| seen.insert(match a.manga.key {
            MangaKey::Remote(id) => id,
            MangaKey::Local(_) => 0,
        }));
        Ok(all)
    }

    pub fn updates(&self) -> Result<Vec<Activity>> {
        self.activity("{inLibrary: {equalTo: true}}", "FETCHED_AT", "fetchedAt")
    }

    pub fn mark_chapters(&self, ids: &[i64], patch: Value) -> Result<()> {
        self.gql(
            "mutation($ids: [Int!]!, $patch: UpdateChapterPatchInput!) { updateChapters(input: {ids: $ids, patch: $patch}) { clientMutationId } }",
            json!({ "ids": ids, "patch": patch }),
        )
        .map(|_| ())
    }

    pub fn server_settings(&self) -> Result<ServerSettings> {
        let data = self.gql(
            "{ settings { downloadsPath autoDownloadNewChapters globalUpdateInterval flareSolverrEnabled flareSolverrUrl } }",
            json!({}),
        )?;
        let s = &data["settings"];
        Ok(ServerSettings {
            downloads_path: s["downloadsPath"].as_str().unwrap_or_default().to_owned(),
            auto_download: s["autoDownloadNewChapters"].as_bool().unwrap_or_default(),
            update_hours: s["globalUpdateInterval"].as_f64().unwrap_or_default(),
            flaresolverr: s["flareSolverrEnabled"].as_bool().unwrap_or_default(),
            flaresolverr_url: s["flareSolverrUrl"].as_str().unwrap_or_default().to_owned(),
        })
    }

    pub fn save_server_settings(&self, s: &ServerSettings) -> Result<()> {
        self.gql(
            "mutation($s: PartialSettingsTypeInput!) { setSettings(input: {settings: $s}) { clientMutationId } }",
            json!({ "s": {
                "downloadsPath": s.downloads_path,
                "autoDownloadNewChapters": s.auto_download,
                "globalUpdateInterval": s.update_hours,
                "flareSolverrEnabled": s.flaresolverr,
                "flareSolverrUrl": s.flaresolverr_url,
            }}),
        )
        .map(|_| ())
    }
}
