use std::sync::{Arc, Mutex};

use derive_more::{Display, Error, From};
use diesel::QueryResult;
use dioxus::prelude::*;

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

/// Reads from the library once, and again only if the component is recreated.
pub(super) fn use_query<T, Q>(query: Q) -> Resource<Result<T, QueryError>>
where
    T: Send + 'static,
    Q: Fn(&mut Library) -> QueryResult<T> + Clone + Send + 'static,
{
    let library = use_context::<SharedLibrary>();
    use_resource(move || {
        let (library, query) = (library.clone(), query.clone());
        async move { library.query(query).await }
    })
}

/// Shows rows once they have been read, or why they couldn't be.
pub(super) fn loaded<T>(
    rows: &Option<Result<T, QueryError>>,
    show: impl FnOnce(&T) -> Element,
) -> Element {
    match rows {
        None => rsx! { div { class: "status", "Loading…" } },
        Some(Err(error)) => rsx! { div { class: "status", "{error}" } },
        Some(Ok(rows)) => show(rows),
    }
}
