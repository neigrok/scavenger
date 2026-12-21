use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the skills in {folder} can't be read: {reason}")]
pub struct SkillsError {
    folder: String,
    reason: String,
}

impl SkillsError {
    fn new(folder: &Path, reason: &str) -> Self {
        Self {
            folder: folder.display().to_string(),
            reason: reason.to_owned(),
        }
    }
}

#[derive(Clone, Debug)]
struct Skill {
    description: String,
    page: String,
}

#[derive(Clone, Debug, Default)]
pub struct Skills {
    skills: BTreeMap<String, Skill>,
}

impl Skills {
    pub fn load(folder: &Path) -> Result<Self, SkillsError> {
        if !folder.exists() {
            return Ok(Self::default());
        }

        let entries = std::fs::read_dir(folder)
            .map_err(|error| SkillsError::new(folder, &error.to_string()))?;
        let mut skills = BTreeMap::new();
        for entry in entries {
            let entry = entry.map_err(|error| SkillsError::new(folder, &error.to_string()))?;
            let path = entry.path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("md") {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            let page = std::fs::read_to_string(&path)
                .map_err(|error| SkillsError::new(&path, &error.to_string()))?;
            let description = page.lines().next().unwrap_or("").trim().to_owned();
            if description.is_empty() {
                return Err(SkillsError::new(
                    &path,
                    "its first line describes nothing of the skill",
                ));
            }
            skills.insert(name.to_owned(), Skill { description, page });
        }

        Ok(Self { skills })
    }

    pub fn index(&self) -> String {
        if self.skills.is_empty() {
            return "No skills are written yet.".to_owned();
        }

        self.skills
            .iter()
            .map(|(name, skill)| format!("- {name}: {}", skill.description))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn names(&self) -> Vec<String> {
        self.skills.keys().cloned().collect()
    }

    pub fn page(&self, name: &str) -> Option<&str> {
        self.skills.get(name).map(|skill| skill.page.as_str())
    }
}
