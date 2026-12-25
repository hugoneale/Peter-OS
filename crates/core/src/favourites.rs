//! Pictures and documents the user has marked with a star. Only where they are is
//! kept, and the files themselves are never changed.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Eq, Debug)]
#[serde(transparent)]
pub struct Files(Vec<PathBuf>);

impl Files {
    pub fn has(&self, path: &Path) -> bool {
        self.0.iter().any(|kept| kept == path)
    }

    pub fn add(&mut self, path: &Path) {
        if !self.has(path) {
            self.0.push(path.into());
        }
    }

    pub fn remove(&mut self, path: &Path) {
        self.0.retain(|kept| kept != path);
    }

    /// A file, or a folder with files in it, is somewhere else now. Gives back
    /// whether that changed anything.
    pub fn moved(&mut self, from: &Path, to: &Path) -> bool {
        let mut changed = false;
        for kept in &mut self.0 {
            let Ok(rest) = kept.strip_prefix(from) else { continue };
            // Joining nothing would leave a stroke at the end of a file's name.
            *kept = if rest.as_os_str().is_empty() { to.into() } else { to.join(rest) };
            changed = true;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_star_stays_with_a_file_that_is_moved() {
        let mut files = Files::default();
        files.add(Path::new("/p/Wales/Beach.png"));
        files.add(Path::new("/p/Wales/Beach.png"));
        files.add(Path::new("/p/Walesby.png"));
        assert!(files.moved(Path::new("/p/Wales"), Path::new("/p/Tenby")));
        assert!(files.moved(Path::new("/p/Tenby/Beach.png"), Path::new("/p/Beach.png")));
        assert!(!files.moved(Path::new("/p/Wales"), Path::new("/p/Tenby")));
        assert_eq!(files, Files(vec!["/p/Beach.png".into(), "/p/Walesby.png".into()]));
        files.remove(Path::new("/p/Beach.png"));
        assert!(!files.has(Path::new("/p/Beach.png")) && files.has(Path::new("/p/Walesby.png")));
    }
}
