//! Refs like `e12` point at elements from the last `read_ui`. The MCP server keeps the element
//! handles in memory; a file lets separate CLI calls find them again by path.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::platform::{AppRef, Platform};
use crate::ui::RefEntry;
use crate::util::{Result, fail, log, temp_dir};

/// How to find an element again: its app, and its path of child indices from the window list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RefRecord {
    #[serde(rename = "ref")]
    pub id: String,
    pub pid: i32,
    pub path: Vec<usize>,
    pub kind: String,
    pub summary: String,
    pub label: Option<String>,
}

pub struct RefStore<E> {
    file: PathBuf,
    records: HashMap<String, RefRecord>,
    elements: HashMap<String, E>,
}

impl<E: Clone> RefStore<E> {
    pub fn new(file: PathBuf) -> Self {
        Self { file, records: HashMap::new(), elements: HashMap::new() }
    }

    pub fn default_file() -> PathBuf {
        temp_dir().join("refs.json")
    }

    pub fn replace(&mut self, entries: Vec<RefEntry<E>>) {
        self.records.clear();
        self.elements.clear();
        let records: Vec<RefRecord> = entries.iter().map(|entry| entry.record.clone()).collect();
        for entry in entries {
            self.elements.insert(entry.record.id.clone(), entry.element);
            self.records.insert(entry.record.id.clone(), entry.record);
        }
        let saved = std::fs::create_dir_all(self.file.parent().unwrap_or(&self.file))
            .and_then(|_| std::fs::write(&self.file, serde_json::to_vec(&records).unwrap_or_default()));
        if let Err(error) = saved {
            log(&format!("Couldn't save refs: {error}"));
        }
    }

    /// The element behind a ref, checked to still be the same kind of thing with the same name, so
    /// a changed interface gives an error instead of a wrong click.
    pub fn resolve<P: Platform<Element = E>>(&mut self, platform: &P, raw: &str) -> Result<(E, RefRecord)> {
        let id = normalize(raw);
        if self.records.is_empty() {
            if let Some(saved) =
                std::fs::read(&self.file).ok().and_then(|data| serde_json::from_slice::<Vec<RefRecord>>(&data).ok())
            {
                self.records = saved.into_iter().map(|record| (record.id.clone(), record)).collect();
            }
        }
        let Some(record) = self.records.get(&id).cloned() else {
            return fail(format!("There's no ref {raw}. Call read_ui first and use a ref from its latest output."));
        };
        let matches = |element: &E| {
            platform
                .ui_node(element)
                .is_some_and(|node| node.kind == record.kind && node.label().map(String::from) == record.label)
        };
        if let Some(element) = self.elements.get(&id).filter(|element| matches(element)) {
            return Ok((element.clone(), record));
        }
        if let Some(element) = find(platform, &record).filter(|element| matches(element)) {
            self.elements.insert(id, element.clone());
            return Ok((element, record));
        }
        fail(format!("{id} ({}) is gone or has changed. Call read_ui again for fresh refs.", record.summary))
    }
}

pub fn normalize(raw: &str) -> String {
    let trimmed = raw.trim_matches(|c: char| c == '[' || c == ']' || c.is_whitespace()).to_lowercase();
    if trimmed.starts_with('e') { trimmed } else { format!("e{trimmed}") }
}

fn find<P: Platform>(platform: &P, record: &RefRecord) -> Option<P::Element> {
    let (window, path) = record.path.split_first()?;
    let app = AppRef { pid: record.pid, name: String::new() };
    let mut element = platform.ui_windows(&app).into_iter().nth(*window)?;
    for index in path {
        element = platform.ui_children(&element).into_iter().nth(*index)?;
    }
    Some(element)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fake::fixture;
    use crate::ui::snapshot;

    fn store() -> RefStore<crate::platform::fake::Id> {
        RefStore::new(temp_dir().join(format!("test-refs-{}.json", std::process::id() as u64 * 1000 + rand_suffix())))
    }

    fn rand_suffix() -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos() as u64
    }

    #[test]
    fn normalizes_refs() {
        assert_eq!(normalize("e12"), "e12");
        assert_eq!(normalize("12"), "e12");
        assert_eq!(normalize("[E7]"), "e7");
    }

    #[test]
    fn unknown_refs_explain_what_to_do() {
        let fake = fixture();
        let error = store().resolve(&fake, "e1").unwrap_err();
        assert!(error.0.contains("Call read_ui first"));
    }

    #[test]
    fn resolves_from_memory_and_from_the_saved_file() {
        let fake = fixture();
        let snapshot = snapshot(&fake, &fake.app(), &fake.screen(), false, 400).unwrap();
        let mut first = store();
        first.replace(snapshot.refs);
        let (_, record) = first.resolve(&fake, "e2").unwrap();
        assert_eq!(record.summary, "Button \"Press me\"");

        // A separate CLI call only has the file, and walks the saved path.
        let mut second: RefStore<crate::platform::fake::Id> = RefStore::new(first.file.clone());
        let (element, _) = second.resolve(&fake, "e2").unwrap();
        assert_eq!(fake.ui_node(&element).unwrap().title.as_deref(), Some("Press me"));
    }

    #[test]
    fn a_changed_interface_is_an_error_not_a_wrong_click() {
        let fake = fixture();
        let snapshot = snapshot(&fake, &fake.app(), &fake.screen(), false, 400).unwrap();
        let mut refs = store();
        refs.replace(snapshot.refs);
        fake.rename(3, "Delete everything");
        assert!(refs.resolve(&fake, "e2").unwrap_err().0.contains("is gone or has changed"));
    }
}
