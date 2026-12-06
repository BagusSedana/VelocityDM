use crate::packs::DownloadPack;
use std::sync::Arc;

pub struct PackRegistry {
    packs: Vec<Arc<dyn DownloadPack>>,
}

impl PackRegistry {
    pub fn new() -> Self {
        Self { packs: Vec::new() }
    }

    pub fn register(&mut self, pack: Arc<dyn DownloadPack>) {
        self.packs.push(pack);
        self.packs.sort_by(|a, b| b.priority().cmp(&a.priority()));
    }

    pub fn resolve_for_url(&self, url: &str) -> Option<Arc<dyn DownloadPack>> {
        self.packs.iter().find(|p| p.matches(url)).cloned()
    }

    pub fn get_by_id(&self, id: &str) -> Option<Arc<dyn DownloadPack>> {
        self.packs.iter().find(|p| p.id() == id).cloned()
    }
}

impl Default for PackRegistry {
    fn default() -> Self {
        Self::new()
    }
}
