use std::sync::{Arc, Mutex};

use derive_more::{Display, Error, From};
use diesel::QueryResult;
use dioxus::prelude::*;

use crate::{history::History, library::Library};

#[derive(Debug, Display, Error, From)]
pub(super) enum QueryError {
    #[display("can't read the library: {_0}")]
    Database(diesel::result::Error),
    #[display("a query of the library stopped unexpectedly")]
    Stopped,
}

/// The library and its history, shared with the interface. They are only queried on blocking
/// threads, never in a UI task. Cheap to clone.
#[derive(Clone)]
pub(super) struct SharedLibrary {
    library: Arc<Mutex<Library>>,
    /// A connection of its own, as the player core writes through another. Locked before the
    /// library when both are needed.
    history: Arc<Mutex<History>>,
}

impl SharedLibrary {
    pub(super) fn new(library: Library, history: History) -> Self {
        SharedLibrary {
            library: Arc::new(Mutex::new(library)),
            history: Arc::new(Mutex::new(history)),
        }
    }

    /// Runs a query on a blocking thread, waiting for any other query to finish first.
    pub(super) async fn query<T: Send + 'static>(
        &self,
        query: impl FnOnce(&mut Library) -> QueryResult<T> + Send + 'static,
    ) -> Result<T, QueryError> {
        let library = Arc::clone(&self.library);
        Self::run(move || query(&mut lock(&library))).await
    }

    /// Runs a query of the history, which can also read the library.
    pub(super) async fn query_history<T: Send + 'static>(
        &self,
        query: impl FnOnce(&mut History, &mut Library) -> QueryResult<T> + Send + 'static,
    ) -> Result<T, QueryError> {
        let (history, library) = (Arc::clone(&self.history), Arc::clone(&self.library));
        Self::run(move || query(&mut lock(&history), &mut lock(&library))).await
    }

    async fn run<T: Send + 'static>(
        query: impl FnOnce() -> QueryResult<T> + Send + 'static,
    ) -> Result<T, QueryError> {
        let result = tokio::task::spawn_blocking(query).await;
        let rows = result.map_err(|_| QueryError::Stopped)?;
        Ok(rows?)
    }
}

/// Queries return errors rather than panicking, so a poisoned lock means a bug, which could have left
/// a transaction open. Rather than hide that, every later query panics too, on its blocking thread,
/// and is reported as having stopped.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().expect("an earlier query panicked")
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
