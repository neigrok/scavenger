use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::error::Error;

// the folder this scout keeps all it remembers in: beside the executable, so a copy in another folder is another scout
pub struct Home {
    folder: PathBuf,
}

impl Home {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    pub fn beside_executable() -> Result<Self, Error> {
        let executable =
            std::env::current_exe().map_err(|error| Error::Homeless(error.to_string()))?;
        let Some(folder) = executable.parent() else {
            return Err(Error::Homeless(format!(
                "{} is in no folder",
                executable.display()
            )));
        };

        Ok(Self::new(folder.join(".scout")))
    }

    // what it holds is for this person alone, and never for git
    pub fn prepare(&self) -> Result<(), Error> {
        let unwritable = |error: std::io::Error| Error::Unwritable {
            path: self.folder.clone(),
            reason: error.to_string(),
        };

        fs::create_dir_all(&self.folder).map_err(unwritable)?;
        fs::set_permissions(&self.folder, fs::Permissions::from_mode(0o700)).map_err(unwritable)?;

        fs::write(self.folder.join(".gitignore"), "*\n").map_err(unwritable)
    }

    pub fn database(&self) -> PathBuf {
        self.folder.join("scout.db")
    }

    pub fn write_result(&self, name: &str, text: &str) -> Result<PathBuf, Error> {
        self.write(&self.folder.join("results"), name, text.as_bytes())
    }

    // a source names its files itself, so a name is taken only as far as it is plain
    pub fn write_file(&self, item: &str, name: &str, bytes: &[u8]) -> Result<PathBuf, Error> {
        let plain = |letter: char| match letter {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '-' => letter,
            _ => '_',
        };
        let name = name.chars().map(plain).collect::<String>();
        let name = match name.trim_start_matches('.') {
            "" => "unnamed",
            name => name,
        };

        self.write(&self.folder.join("files").join(item), name, bytes)
    }

    fn write(&self, folder: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, Error> {
        let path = folder.join(name);

        fs::create_dir_all(folder).and_then(|()| fs::write(&path, bytes)).map_err(|error| {
            Error::Unwritable {
                path: path.clone(),
                reason: error.to_string(),
            }
        })?;

        Ok(path)
    }
}
