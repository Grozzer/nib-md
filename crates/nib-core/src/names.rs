//! File and folder names: what is allowed, and what new files are called.
//! Names Windows does not allow are refused on every platform, so a project
//! can move between computers.

/// Extensions shown in file lists, lower case.
pub const TEXT_EXTENSIONS: [&str; 3] = ["md", "markdown", "txt"];

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Check a file or folder name. The error is one line for the user.
pub fn check(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("Type a name.".into());
    }
    if let Some(c) = name.chars().find(|c| "<>:\"/\\|?*".contains(*c)) {
        return Err(format!("Names cannot contain {c}"));
    }
    if name.chars().any(char::is_control) {
        return Err("Names cannot contain control characters.".into());
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err("Names cannot end with a dot or a space.".into());
    }
    if name.starts_with('.') {
        return Err("Names starting with a dot are hidden.".into());
    }
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem)) {
        return Err(format!("{stem} is a name Windows keeps for itself."));
    }
    if name.len() > 200 {
        return Err("That name is too long.".into());
    }
    Ok(())
}

/// True if `name` has one of the text extensions.
pub fn is_text_file(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| TEXT_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)))
}

/// The file name for a new file the user called `typed`: `.md` is added
/// unless it already ends in a text extension.
pub fn new_file_name(typed: &str) -> Result<String, String> {
    let typed = typed.trim_start();
    let name = if is_text_file(typed) {
        typed.to_string()
    } else {
        format!("{typed}.md")
    };
    check(typed)?;
    check(&name)?;
    Ok(name)
}

/// How a file list shows a file: Markdown files without `.md`, others whole.
pub fn display_name(file_name: &str) -> &str {
    match file_name.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case("md") && !stem.is_empty() => stem,
        _ => file_name,
    }
}

/// Where `path` is after `from` was renamed to `to`, if it was inside it (or
/// was it). Never adds a trailing separator.
pub fn rebase(
    path: &std::path::Path,
    from: &std::path::Path,
    to: &std::path::Path,
) -> Option<std::path::PathBuf> {
    let rest = path.strip_prefix(from).ok()?;
    Some(if rest.as_os_str().is_empty() {
        to.to_path_buf()
    } else {
        to.join(rest)
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_rules_apply_everywhere() {
        assert!(check("chapter-03").is_ok());
        assert!(check("Café notes").is_ok());
        assert!(check("a:b").unwrap_err().contains(':'));
        assert!(check("what?").is_err());
        assert!(check("a/b").is_err());
        assert!(check("trailing.").is_err());
        assert!(check("trailing ").is_err());
        assert!(check("CON").is_err());
        assert!(check("nul.md").is_err());
        assert!(check("Com1").is_err());
        assert!(check("console").is_ok());
        assert!(check(".hidden").is_err());
        assert!(check("   ").is_err());
        assert!(check("tab\there").is_err());
    }

    #[test]
    fn new_files_get_md() {
        assert_eq!(new_file_name("2026-12-21").unwrap(), "2026-12-21.md");
        assert_eq!(new_file_name("notes.txt").unwrap(), "notes.txt");
        assert_eq!(new_file_name("draft.MD").unwrap(), "draft.MD");
        assert_eq!(new_file_name("v1.2").unwrap(), "v1.2.md");
        assert!(new_file_name("aux").is_err());
        assert!(new_file_name("bad.").is_err());
    }

    #[test]
    fn rebase_adds_no_trailing_separator() {
        use std::path::Path;
        let r = |p: &str| rebase(Path::new(p), Path::new("lib/a"), Path::new("lib/b"));
        assert_eq!(r("lib/a"), Some(Path::new("lib/b").to_path_buf()));
        assert_eq!(r("lib/a/x.md"), Some(Path::new("lib/b/x.md").to_path_buf()));
        assert_eq!(r("lib/ab"), None);
        assert!(
            !r("lib/a")
                .unwrap()
                .to_string_lossy()
                .ends_with(std::path::MAIN_SEPARATOR)
        );
    }

    #[test]
    fn lists_hide_md() {
        assert_eq!(display_name("chapter-03.md"), "chapter-03");
        assert_eq!(display_name("notes.txt"), "notes.txt");
        assert_eq!(display_name("x.markdown"), "x.markdown");
        assert!(is_text_file("A.MARKDOWN"));
        assert!(!is_text_file("photo.jpg"));
    }
}
