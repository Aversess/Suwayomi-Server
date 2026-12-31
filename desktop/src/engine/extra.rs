//! Source filters and preferences, categories, downloads and backups.

use super::{Engine, Result, list};
use crate::model::*;
use serde_json::{Value, json};

const FILTER_FIELDS: &str = "__typename \
    ... on HeaderFilter { name } ... on SeparatorFilter { name } \
    ... on SelectFilter { name values selectDefault: default } \
    ... on TextFilter { name textDefault: default } \
    ... on CheckBoxFilter { name checkDefault: default } \
    ... on TriStateFilter { name triDefault: default } \
    ... on SortFilter { name values sortDefault: default { index ascending } }";

const PREFERENCE_FIELDS: &str = "__typename \
    ... on SwitchPreference { title summary visible switchValue: currentValue switchDefault: default } \
    ... on CheckBoxPreference { title summary visible checkValue: currentValue checkDefault: default } \
    ... on EditTextPreference { title summary visible textValue: currentValue textDefault: default } \
    ... on ListPreference { title summary visible listValue: currentValue listDefault: default entries entryValues } \
    ... on MultiSelectListPreference { title summary visible multiValue: currentValue multiDefault: default entries entryValues }";

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

fn texts(v: &Value) -> Vec<String> {
    list(v).iter().map(text).collect()
}

fn filter(v: &Value, position: usize) -> Filter {
    let kind = match v["__typename"].as_str().unwrap_or_default() {
        "SelectFilter" => FilterKind::Select(texts(&v["values"]), v["selectDefault"].as_u64().unwrap_or(0) as usize),
        "TextFilter" => FilterKind::Text(text(&v["textDefault"])),
        "CheckBoxFilter" => FilterKind::Check(v["checkDefault"].as_bool().unwrap_or(false)),
        "TriStateFilter" => FilterKind::Tri(match v["triDefault"].as_str() {
            Some("INCLUDE") => Tri::Include,
            Some("EXCLUDE") => Tri::Exclude,
            _ => Tri::Ignore,
        }),
        "SortFilter" => FilterKind::Sort(
            texts(&v["values"]),
            v["sortDefault"]["index"].as_u64().map(|i| (i as usize, v["sortDefault"]["ascending"].as_bool().unwrap_or(false))),
        ),
        "GroupFilter" => FilterKind::Group(list(&v["filters"]).iter().enumerate().map(|(i, f)| filter(f, i)).collect()),
        _ => FilterKind::Label,
    };
    Filter { position, name: text(&v["name"]), initial: kind.clone(), kind }
}

/// Only filters the user changed are sent.
pub fn filter_changes(filters: &[Filter]) -> Vec<Value> {
    let mut out = Vec::new();
    for f in filters {
        if let FilterKind::Group(children) = &f.kind {
            out.extend(filter_changes(children).into_iter().map(|c| json!({ "position": f.position, "groupChange": c })));
            continue;
        }
        if f.kind == f.initial {
            continue;
        }
        let (key, value) = match &f.kind {
            FilterKind::Select(_, i) => ("selectState", json!(i)),
            FilterKind::Text(s) => ("textState", json!(s)),
            FilterKind::Check(b) => ("checkBoxState", json!(b)),
            FilterKind::Tri(t) => ("triState", json!(match t {
                Tri::Ignore => "IGNORE",
                Tri::Include => "INCLUDE",
                Tri::Exclude => "EXCLUDE",
            })),
            FilterKind::Sort(_, Some((index, ascending))) => ("sortState", json!({ "index": index, "ascending": ascending })),
            _ => continue,
        };
        out.push(json!({ "position": f.position, key: value }));
    }
    out
}

fn preference(v: &Value, position: usize) -> Option<Preference> {
    let pick = |a: &str, b: &str| if v[a].is_null() { &v[b] } else { &v[a] };
    let entries = || texts(&v["entries"]).into_iter().zip(texts(&v["entryValues"])).collect();
    let kind = match v["__typename"].as_str()? {
        "SwitchPreference" => PreferenceKind::Switch(pick("switchValue", "switchDefault").as_bool().unwrap_or(false)),
        "CheckBoxPreference" => PreferenceKind::Check(pick("checkValue", "checkDefault").as_bool().unwrap_or(false)),
        "EditTextPreference" => PreferenceKind::Text(text(pick("textValue", "textDefault"))),
        "ListPreference" => PreferenceKind::List(text(pick("listValue", "listDefault")), entries()),
        "MultiSelectListPreference" => PreferenceKind::Multi(texts(pick("multiValue", "multiDefault")), entries()),
        _ => return None,
    };
    v["visible"].as_bool().unwrap_or(true).then(|| Preference { position, title: text(&v["title"]), summary: text(&v["summary"]), kind })
}

fn preferences_of(v: &Value) -> Vec<Preference> {
    list(v).iter().enumerate().filter_map(|(i, p)| preference(p, i)).collect()
}

impl Engine {
    pub fn filters(&self, source: &str) -> Result<Vec<Filter>> {
        let query = format!(
            "query($id: LongString!) {{ source(id: $id) {{ filters {{ {FILTER_FIELDS} ... on GroupFilter {{ name filters {{ {FILTER_FIELDS} }} }} }} }} }}"
        );
        let data = self.gql(&query, json!({ "id": source }))?;
        Ok(list(&data["source"]["filters"]).iter().enumerate().map(|(i, f)| filter(f, i)).collect())
    }

    pub fn preferences(&self, source: &str) -> Result<Vec<Preference>> {
        let query = format!("query($id: LongString!) {{ source(id: $id) {{ preferences {{ {PREFERENCE_FIELDS} }} }} }}");
        let data = self.gql(&query, json!({ "id": source }))?;
        Ok(preferences_of(&data["source"]["preferences"]))
    }

    pub fn set_preference(&self, source: &str, position: usize, kind: &PreferenceKind) -> Result<Vec<Preference>> {
        let (key, value) = match kind {
            PreferenceKind::Switch(b) => ("switchState", json!(b)),
            PreferenceKind::Check(b) => ("checkBoxState", json!(b)),
            PreferenceKind::Text(s) => ("editTextState", json!(s)),
            PreferenceKind::List(s, _) => ("listState", json!(s)),
            PreferenceKind::Multi(s, _) => ("multiSelectState", json!(s)),
        };
        let query = format!(
            "mutation($input: UpdateSourcePreferenceInput!) {{ updateSourcePreference(input: $input) {{ preferences {{ {PREFERENCE_FIELDS} }} }} }}"
        );
        let data = self.gql(&query, json!({ "input": { "source": source, "change": { "position": position, key: value } } }))?;
        Ok(preferences_of(&data["updateSourcePreference"]["preferences"]))
    }

    pub fn categories(&self) -> Result<Vec<Category>> {
        let data = self.gql("{ categories { nodes { id name } } }", json!({}))?;
        Ok(list(&data["categories"]["nodes"])
            .iter()
            .map(|c| Category { id: c["id"].as_i64().unwrap_or_default(), name: text(&c["name"]) })
            // 0 is the implicit "uncategorised" bucket.
            .filter(|c| c.id != 0)
            .collect())
    }

    pub fn create_category(&self, name: &str) -> Result<()> {
        self.gql("mutation($n: String!) { createCategory(input: {name: $n}) { clientMutationId } }", json!({ "n": name })).map(|_| ())
    }

    pub fn delete_category(&self, id: i64) -> Result<()> {
        self.gql("mutation($id: Int!) { deleteCategory(input: {categoryId: $id}) { clientMutationId } }", json!({ "id": id })).map(|_| ())
    }

    pub fn set_category(&self, manga: i64, category: i64, member: bool) -> Result<()> {
        let key = if member { "addToCategories" } else { "removeFromCategories" };
        self.gql(
            "mutation($input: UpdateMangaCategoriesInput!) { updateMangaCategories(input: $input) { clientMutationId } }",
            json!({ "input": { "id": manga, "patch": { key: [category] } } }),
        )
        .map(|_| ())
    }

    pub fn update_library(&self) -> Result<()> {
        self.gql("mutation { updateLibrary(input: {}) { clientMutationId } }", json!({})).map(|_| ())
    }

    pub fn download_chapters(&self, ids: &[i64]) -> Result<()> {
        self.gql("mutation($ids: [Int!]!) { enqueueChapterDownloads(input: {ids: $ids}) { clientMutationId } }", json!({ "ids": ids }))
            .map(|_| ())
    }

    pub fn delete_download(&self, id: i64) -> Result<()> {
        self.gql("mutation($id: Int!) { deleteDownloadedChapter(input: {id: $id}) { clientMutationId } }", json!({ "id": id })).map(|_| ())
    }

    /// Returns whether the downloader is running, and its queue.
    pub fn downloads(&self) -> Result<(bool, Vec<Download>)> {
        let data = self.gql("{ downloadStatus { state queue { state progress chapter { name } manga { title } } } }", json!({}))?;
        let status = &data["downloadStatus"];
        let queue = list(&status["queue"])
            .iter()
            .map(|d| Download {
                manga: text(&d["manga"]["title"]),
                chapter: text(&d["chapter"]["name"]),
                state: text(&d["state"]),
                progress: d["progress"].as_f64().unwrap_or_default() as f32,
            })
            .collect();
        Ok((status["state"].as_str() == Some("STARTED"), queue))
    }

    /// `action` is startDownloader, stopDownloader or clearDownloader.
    pub fn downloader(&self, action: &str) -> Result<()> {
        self.gql(&format!("mutation {{ {action}(input: {{}}) {{ clientMutationId }} }}"), json!({})).map(|_| ())
    }

    /// Creates a Mihon-compatible backup and returns its bytes.
    pub fn create_backup(&self) -> Result<Vec<u8>> {
        let data = self.gql("mutation { createBackup(input: {}) { url } }", json!({}))?;
        let url = self.absolute(data["createBackup"]["url"].as_str().ok_or("Sauvegarde refusée")?);
        self.download(&url)
    }

    pub fn restore_backup(&self, backup: &[u8]) -> Result<()> {
        // GraphQL multipart request: the query, a map of the file variable, then the file.
        let operations = json!({
            "query": "mutation($backup: Upload!) { restoreBackup(input: {backup: $backup}) { id } }",
            "variables": { "backup": null }
        });
        let boundary = "suwayomi-desktop-boundary-7f3a9c";
        let mut body = Vec::new();
        for (name, value) in [("operations", operations.to_string()), ("map", r#"{"0":["variables.backup"]}"#.to_owned())] {
            body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").bytes());
        }
        body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"0\"; filename=\"backup.tachibk\"\r\nContent-Type: application/octet-stream\r\n\r\n").bytes());
        body.extend_from_slice(backup);
        body.extend(format!("\r\n--{boundary}--\r\n").bytes());
        let mut response = self
            .agent
            .post(format!("{}/api/graphql", self.base))
            .header("Content-Type", &format!("multipart/form-data; boundary={boundary}"))
            .send(&body[..])
            .map_err(|e| e.to_string())?;
        let answer: Value = response.body_mut().read_json().map_err(|e| e.to_string())?;
        match answer["errors"][0]["message"].as_str() {
            Some(e) => Err(e.to_owned()),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changed_filters_are_sent() {
        let raw = json!({ "__typename": "GroupFilter", "name": "Genres", "filters": [
            { "__typename": "CheckBoxFilter", "name": "a", "checkDefault": false },
            { "__typename": "TriStateFilter", "name": "b", "triDefault": "IGNORE" },
        ]});
        let mut f = filter(&raw, 3);
        assert!(filter_changes(std::slice::from_ref(&f)).is_empty());
        let FilterKind::Group(children) = &mut f.kind else { panic!() };
        children[1].kind = FilterKind::Tri(Tri::Exclude);
        assert_eq!(filter_changes(&[f]), [json!({ "position": 3, "groupChange": { "position": 1, "triState": "EXCLUDE" } })]);
    }
}
