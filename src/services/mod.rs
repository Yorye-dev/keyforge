pub mod capabilities;
pub mod discovery;
pub mod identification;
mod physical_id;
pub mod session;
pub mod via;

use crate::domain::devices::KeyboardModel;

pub trait QmkMetadataRepository {
    fn models(&self) -> &[KeyboardModel];
    fn find(&self, id: &str) -> Option<&KeyboardModel> {
        self.models().iter().find(|m| m.id == id)
    }
}
pub mod editor;
pub mod file_jobs;
