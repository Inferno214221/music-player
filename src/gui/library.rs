use std::sync::{Arc, Mutex};

use derive_more::{Display, Error, From};
use diesel::QueryResult;

use crate::library::Library;

#[derive(Debug, Display, Error, From)]
pub(super) enum QueryError {
    #[display("can't read the library: {_0}")]
    Database(diesel::result::Error),
    #[display("a query of the library stopped unexpectedly")]
    Stopped,
}

/// The library, shared with the interface. It is only queried on blocking threads, never in a UI
/// task. Cheap to clone.
#[derive(Clone)]
pub(super) struct SharedLibrary(Arc<Mutex<Library>>);

impl SharedLibrary {
    pub(super) fn new(library: Library) -> Self {
        SharedLibrary(Arc::new(Mutex::new(library)))
    }

    /// Runs a query on a blocking thread, waiting for any other query to finish first.
    pub(super) async fn query<T: Send + 'static>(
        &self,
        query: impl FnOnce(&mut Library) -> QueryResult<T> + Send + 'static,
    ) -> Result<T, QueryError> {
        let library = Arc::clone(&self.0);
        let result = tokio::task::spawn_blocking(move || {
            // The interface only reads, so a query that panicked can't have left changes behind.
            let mut library = library.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            query(&mut library)
        }).await;
        let rows = result.map_err(|_| QueryError::Stopped)?;
        Ok(rows?)
    }
}
