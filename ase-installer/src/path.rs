use std::path::Path;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PathValue {
    pub value: String,
    pub expandable: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PathError {
    Conflict(String),
}

pub fn equivalent_entry(left: &str, right: &str) -> bool {
    normalize_entry(left) == normalize_entry(right)
}

fn normalize_entry(value: &str) -> String {
    let trimmed = value.trim().trim_matches('"').trim_end_matches(['\\', '/']);
    trimmed.replace('/', "\\").to_lowercase()
}

fn split_entries(value: &str) -> Vec<&str> {
    value.split(';').filter(|entry| !entry.is_empty()).collect()
}

pub fn add_owned_entry(current: &PathValue, entry: &str) -> Result<PathValue, PathError> {

    if split_entries(&current.value)
        .iter()
        .any(|candidate| equivalent_entry(candidate, entry))
    {
        return Ok(current.clone());
    }
    if let Some(conflict) = conflicting_executable(&current.value, entry) {
        return Err(PathError::Conflict(conflict));
    }
    let mut value = current.value.clone();
    if !value.is_empty() && !value.ends_with(';') {
        value.push(';');
    }
    value.push_str(entry);
    Ok(PathValue { value, expandable: current.expandable })
}

pub fn contains_entry(value: &str, entry: &str) -> bool {
    split_entries(value)
        .iter()
        .any(|candidate| equivalent_entry(candidate, entry))
}

pub fn remove_owned_entry(current: &PathValue, entry: &str) -> PathValue {
    let mut parts = current.value.split(';').collect::<Vec<_>>();
    if let Some(position) = parts.iter().rposition(|candidate| equivalent_entry(candidate, entry)) {
        parts.remove(position);
    }
    PathValue {
        value: parts.join(";"),
        expandable: current.expandable,
    }
}



pub fn has_conflicting_executable(value: &str, installation_dir: &str) -> Option<String> {
    conflicting_executable(value, installation_dir)
}
fn conflicting_executable(value: &str, installation_dir: &str) -> Option<String> {
    let variables = std::env::vars().collect::<Vec<_>>();
    for candidate in split_entries(value) {
        if equivalent_entry(candidate, installation_dir) {
            continue;
        }
        let candidate = expand_variables(candidate.trim().trim_matches('"'), &variables);
        if Path::new(&candidate).join("ase.exe").exists() {
            return Some(candidate);
        }
    }
    None
}

fn expand_variables(value: &str, variables: &[(String, String)]) -> String {
    let mut expanded = String::with_capacity(value.len());
    let mut remaining = value;
    while let Some(start) = remaining.find('%') {
        expanded.push_str(&remaining[..start]);
        let rest = &remaining[start + 1..];
        let Some(end) = rest.find('%') else {
            expanded.push_str(&remaining[start..]);
            return expanded;
        };
        let name = &rest[..end];
        if let Some((_, replacement)) = variables.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)) {
            expanded.push_str(replacement);
        } else {
            expanded.push_str(&remaining[start..start + end + 2]);
        }
        remaining = &rest[end + 1..];
    }
    expanded.push_str(remaining);
    expanded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_preserves_original_entries_and_registry_kind() {
        let original = PathValue {
            value: "%SystemRoot%\\system32;C:\\Tools\\;".to_owned(),
            expandable: true,
        };
        let added = add_owned_entry(&original, "C:\\Program Files\\ASE").unwrap();
        assert_eq!(added.value, "%SystemRoot%\\system32;C:\\Tools\\;C:\\Program Files\\ASE");
        assert!(added.expandable);
    }

    #[test]
    fn equivalent_case_and_separator_forms_do_not_duplicate() {
        let original = PathValue { value: "C:/Program Files/ASE/".to_owned(), expandable: false };
        let added = add_owned_entry(&original, "c:\\program files\\ase").unwrap();
        assert_eq!(added, original);
    }

    #[test]
    fn remove_only_filters_the_owned_entry_and_keeps_other_order() {
        let original = PathValue {
            value: "A;%SystemRoot%\\system32;c:/program files/ase/;B".to_owned(),
            expandable: true,
        };
        let removed = remove_owned_entry(&original, "C:\\Program Files\\ASE");
        assert_eq!(removed.value, "A;%SystemRoot%\\system32;B");
        assert!(removed.expandable);
    }


    #[test]
    fn removal_deletes_only_one_matching_entry_and_preserves_other_text() {
        let original = PathValue {
            value: "A;;%SystemRoot%\\system32;C:\\Program Files\\ASE;c:/program files/ase/;B;".to_owned(),
            expandable: true,
        };
        let removed = remove_owned_entry(&original, "C:\\Program Files\\ASE");
        assert_eq!(removed.value, "A;;%SystemRoot%\\system32;C:\\Program Files\\ASE;B;");
        assert!(removed.expandable);
    }

    #[test]
    fn variable_expansion_is_case_insensitive_and_keeps_unknown_tokens() {
        let variables = vec![("Programs".to_owned(), "C:\\Program Files".to_owned())];
        let expanded = expand_variables("\"%PROGRAMS%/Tool\";%UNKNOWN%", &variables);
        assert_eq!(expanded, "\"C:\\Program Files/Tool\";%UNKNOWN%");
    }

    #[test]
    fn existing_path_executable_conflict_is_refused() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("target")
            .join(format!("ase-path-conflict-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&directory).expect("create isolated PATH entry");
        std::fs::write(directory.join("ase.exe"), b"canary").expect("write conflicting executable");
        let value = PathValue { value: directory.to_string_lossy().into_owned(), expandable: false };

        let result = add_owned_entry(&value, "C:\\Program Files\\ASE");

        assert!(matches!(result, Err(PathError::Conflict(_))));
        std::fs::remove_dir_all(directory).expect("remove isolated PATH entry");
    }
}
