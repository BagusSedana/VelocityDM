use crate::error::CoreError;
use crate::models::Category;
use crate::storage::StateStore;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct CategoryService {
    store: Arc<StateStore>,
}

impl CategoryService {
    pub fn new(store: Arc<StateStore>) -> Result<Self, CoreError> {
        let svc = Self { store };
        svc.seed_defaults()?;
        Ok(svc)
    }

    pub fn seed_defaults(&self) -> Result<(), CoreError> {
        let existing = self.store.list_categories()?;
        if !existing.is_empty() {
            return Ok(());
        }
        for cat in default_categories() {
            self.store.upsert_category(&cat)?;
        }
        Ok(())
    }

    pub fn list_categories(&self) -> Result<Vec<Category>, CoreError> {
        self.store.list_categories()
    }

    pub fn upsert_category(&self, category: &Category) -> Result<(), CoreError> {
        self.store.upsert_category(category)
    }

    pub fn get_by_id(&self, id: &str) -> Result<Option<Category>, CoreError> {
        Ok(self
            .store
            .list_categories()?
            .into_iter()
            .find(|c| c.id == id))
    }

    pub fn match_category_for_filename(&self, filename: &str) -> Category {
        let categories = self.store.list_categories().unwrap_or_else(|_| default_categories());
        let ext = Path::new(filename)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());

        if let Some(ext) = ext {
            // Prefer custom categories first, then built-ins
            if let Some(found) = categories
                .iter()
                .filter(|c| !c.is_builtin)
                .find(|c| c.extensions.iter().any(|x| x.eq_ignore_ascii_case(&ext)))
            {
                return found.clone();
            }
            if let Some(found) = categories
                .iter()
                .filter(|c| c.is_builtin)
                .find(|c| c.extensions.iter().any(|x| x.eq_ignore_ascii_case(&ext)))
            {
                return found.clone();
            }
        }

        categories
            .into_iter()
            .find(|c| c.id == "general")
            .unwrap_or_else(general_category)
    }

    pub fn resolve_output_folder(&self, category: &Category, default_folder: &Path) -> PathBuf {
        let tmpl = category.folder_template.trim();
        if tmpl.is_empty() || tmpl == "{default}" {
            return default_folder.to_path_buf();
        }
        if let Some(rest) = tmpl
            .strip_prefix("{default}/")
            .or_else(|| tmpl.strip_prefix("{default}\\"))
        {
            let mut out = default_folder.to_path_buf();
            for part in rest.split(['/', '\\']).filter(|p| !p.is_empty()) {
                out.push(part);
            }
            return out;
        }
        PathBuf::from(tmpl)
    }
}

fn general_category() -> Category {
    Category {
        id: "general".to_string(),
        name: "General".to_string(),
        extensions: vec![],
        folder_template: "{default}".to_string(),
        is_builtin: true,
    }
}

pub fn default_categories() -> Vec<Category> {
    vec![
        Category {
            id: "compressed".to_string(),
            name: "Compressed".to_string(),
            extensions: vec!["zip", "rar", "7z", "tar", "gz", "bz2", "xz", "zst"]
                .into_iter()
                .map(String::from)
                .collect(),
            folder_template: "{default}/Compressed".to_string(),
            is_builtin: true,
        },
        Category {
            id: "documents".to_string(),
            name: "Documents".to_string(),
            extensions: vec![
                "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "md", "csv",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            folder_template: "{default}/Documents".to_string(),
            is_builtin: true,
        },
        Category {
            id: "music".to_string(),
            name: "Music".to_string(),
            extensions: vec!["mp3", "flac", "wav", "aac", "ogg", "m4a", "opus"]
                .into_iter()
                .map(String::from)
                .collect(),
            folder_template: "{default}/Music".to_string(),
            is_builtin: true,
        },
        Category {
            id: "programs".to_string(),
            name: "Programs".to_string(),
            extensions: vec!["exe", "msi", "iso", "dmg", "apk", "deb", "rpm"]
                .into_iter()
                .map(String::from)
                .collect(),
            folder_template: "{default}/Programs".to_string(),
            is_builtin: true,
        },
        Category {
            id: "video".to_string(),
            name: "Video".to_string(),
            extensions: vec!["mp4", "mkv", "avi", "webm", "mov", "wmv", "flv", "ts"]
                .into_iter()
                .map(String::from)
                .collect(),
            folder_template: "{default}/Video".to_string(),
            is_builtin: true,
        },
        general_category(),
    ]
}
