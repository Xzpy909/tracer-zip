//! Paths in archives, and what is selected of an archive.

use std::collections::HashSet;

/// The parts of a path in an archive. Archives write the same path in different ways, for example
/// with `./` in front.
pub fn parts(path: &str) -> impl Iterator<Item = &str> {
    path.split('/').filter(|p| !p.is_empty() && *p != ".")
}

/// Something in a folder. A folder and a file can have the same name in an archive.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub name: String,
    pub is_dir: bool,
}

/// A part of an archive: what is in a folder, or only some of it.
#[derive(Clone, Debug, Default)]
pub struct Part {
    folder: Vec<String>,
    picked: Option<HashSet<Key>>,
}

impl Part {
    /// Without `picked`, this is everything in the folder.
    pub fn new(folder: Vec<String>, picked: Option<HashSet<Key>>) -> Self {
        Part { folder, picked }
    }

    /// A single file in a folder.
    pub fn file(folder: Vec<String>, name: &str) -> Self {
        let key = Key {
            name: name.to_owned(),
            is_dir: false,
        };
        Part::new(folder, Some([key].into()))
    }

    /// Whether this is only some of what is in the folder.
    pub fn is_picked(&self) -> bool {
        self.picked.is_some()
    }

    /// The path of an entry from the folder on, if it belongs to this part.
    pub fn relative(&self, path: &str, is_dir: bool) -> Option<String> {
        let path = self.inside(path)?;
        let (first, rest) = match path.split_once('/') {
            Some((first, _)) => (first, true),
            None => (&path[..], false),
        };
        let is_wanted = self.picked.as_ref().is_none_or(|picked| {
            picked.contains(&Key {
                name: first.to_owned(),
                is_dir: rest || is_dir,
            })
        });
        is_wanted.then_some(path)
    }

    /// The path from the folder on, if it is in there.
    pub fn inside(&self, path: &str) -> Option<String> {
        let mut rest = parts(path);
        if !self.folder.iter().all(|f| rest.next() == Some(f)) {
            return None;
        }
        let rest: Vec<_> = rest.collect();
        (!rest.is_empty()).then(|| rest.join("/"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str, is_dir: bool) -> Key {
        Key {
            name: name.into(),
            is_dir,
        }
    }

    #[test]
    fn relative_paths() {
        let all = Part::default();
        assert_eq!(
            all.relative("./Moonforge//a", false).unwrap(),
            "Moonforge/a"
        );
        assert_eq!(all.relative("./", true), None);

        let folder = Part::new(vec!["Moonforge".into()], None);
        assert_eq!(
            folder.relative("Moonforge/levels/a", false).unwrap(),
            "levels/a"
        );
        assert_eq!(folder.relative("Moonforge/", true), None);
        assert_eq!(folder.relative("Moonforge2/a", false), None);
        // The library for extracting refuses this one.
        assert_eq!(folder.relative("Moonforge/../a", false).unwrap(), "../a");

        let picked = [key("levels", true), key("notes", false)].into();
        let some = Part::new(vec!["Moonforge".into()], Some(picked));
        assert!(some.relative("Moonforge/levels", true).is_some());
        assert!(some.relative("Moonforge/levels/a/b", false).is_some());
        assert!(some.relative("Moonforge/levels", false).is_none());
        assert!(some.relative("Moonforge/notes", false).is_some());
        assert!(some.relative("Moonforge/notes/a", false).is_none());
    }
}
