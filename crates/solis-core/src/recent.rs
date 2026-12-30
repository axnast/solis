//! Recent-files list with bounded size and de-duplication.

use std::path::{Path, PathBuf};

pub fn push_recent(list: &mut Vec<PathBuf>, path: &Path, max: usize) {
    let p = path.to_path_buf();
    list.retain(|x| x != &p);
    list.insert(0, p);
    list.truncate(max);
}

pub fn prune_missing(list: &mut Vec<PathBuf>) {
    list.retain(|p| p.exists());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recent_dedup() {
        let mut v = Vec::new();
        push_recent(&mut v, Path::new("a.solis"), 3);
        push_recent(&mut v, Path::new("b.solis"), 3);
        push_recent(&mut v, Path::new("a.solis"), 3);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0], PathBuf::from("a.solis"));
    }
}
