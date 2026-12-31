//! The open library and its settings, shared with the interface, and choosing, switching and
//! dragging from libraries.

mod drag;
mod images;
mod selection;
mod switch;

use std::{io, sync::{Arc, Mutex}};

use derive_more::{Deref, Display, Error, From};
use diesel::QueryResult;
use dioxus::prelude::*;
use tokio::sync::watch;

use self::images::ImageMaker;
pub(super) use self::{drag::{DropTarget, LibraryDrag}, selection::LibrarySelection, switch::{LibrarySession, LibrarySwitch}};
use super::components::notices::{NoticeList, sentence_case};
use crate::{app_data::Settings, history::History, library::Library, playlist::PlaylistError, storage};

#[derive(Debug, Display, Error, From)]
pub(super) enum QueryError {
    #[display("can't read the library: {_0}")]
    Storage(storage::Error),
    #[display("{_0}")]
    Playlist(PlaylistError),
    #[display("a query of the library stopped unexpectedly")]
    Stopped,
}

impl From<diesel::result::Error> for QueryError {
    fn from(error: diesel::result::Error) -> Self {
        QueryError::Storage(error.into())
    }
}

impl From<io::Error> for QueryError {
    fn from(error: io::Error) -> Self {
        QueryError::Storage(error.into())
    }
}

/// The library that is open and its history, shared with the interface. They are only used on
/// blocking threads, never in a UI task. Cheap to clone.
#[derive(Clone)]
pub(super) struct SharedLibrary {
    library: Arc<Mutex<Library>>,
    /// A connection of its own, as the player core writes through another. Locked before the
    /// library when both are needed.
    history: Arc<Mutex<History>>,
    /// Makes the generated images that queries ask for, once they have finished.
    images: ImageMaker,
}

impl SharedLibrary {
    pub(super) fn new(library: Library, history: History) -> Self {
        let images = ImageMaker::new(library.root().into());
        SharedLibrary {
            library: Arc::new(Mutex::new(library)),
            history: Arc::new(Mutex::new(history)),
            images,
        }
    }

    /// Runs a query on a blocking thread, waiting for any other query to finish first. Any
    /// generated images that it asks for are made afterwards, in the background.
    pub(super) async fn query<T: Send + 'static, E: Into<QueryError> + Send + 'static>(
        &self,
        query: impl FnOnce(&mut Library) -> Result<T, E> + Send + 'static,
    ) -> Result<T, QueryError> {
        let (library, images) = (Arc::clone(&self.library), self.images.clone());
        run_blocking(move || {
            let mut library = lock(&library);
            let result = query(&mut library);
            // Taken while the library is still locked, so that requests arrive in order.
            images.make(library.take_image_requests());
            result
        }).await
    }

    /// Runs a query of the history, which can also read the library.
    pub(super) async fn query_history<T: Send + 'static>(
        &self,
        query: impl FnOnce(&mut History, &mut Library) -> QueryResult<T> + Send + 'static,
    ) -> Result<T, QueryError> {
        let (history, library, images) = (Arc::clone(&self.history), Arc::clone(&self.library), self.images.clone());
        run_blocking(move || {
            let (mut history, mut library) = (lock(&history), lock(&library));
            let result = query(&mut history, &mut library);
            images.make(library.take_image_requests());
            result
        }).await
    }

    /// Changes whenever a playlist's or query's generated image has changed.
    pub(super) fn images_changed(&self) -> watch::Receiver<u64> {
        self.images.subscribe()
    }
}

/// The settings, which are shared between libraries, shared with the interface. They are only used
/// on blocking threads, never in a UI task, except as the app exits. Cheap to clone.
#[derive(Clone)]
pub(super) struct SharedSettings(Arc<Mutex<Settings>>);

impl SharedSettings {
    pub(super) fn new(settings: Settings) -> Self {
        SharedSettings(Arc::new(Mutex::new(settings)))
    }

    /// Saves a setting.
    pub(super) async fn save(&self, name: String, value: String) -> Result<(), QueryError> {
        self.with(move |settings| settings.set(&name, &value)).await
    }

    /// Saves a setting in the background, telling the user if it fails. `what` names it in the
    /// notice.
    pub(super) fn save_later(
        &self,
        mut notices: NoticeList,
        name: impl Into<String>,
        value: String,
        what: &'static str,
    ) {
        let (settings, name) = (self.clone(), name.into());
        spawn(async move {
            if let Err(error) = settings.save(name, value).await {
                notices.error(format!("can't save {what}: {error}"));
            }
        });
    }

    /// Reads or saves settings on a blocking thread.
    pub(super) async fn with<T: Send + 'static>(
        &self,
        query: impl FnOnce(&mut Settings) -> QueryResult<T> + Send + 'static,
    ) -> Result<T, QueryError> {
        let settings = Arc::clone(&self.0);
        run_blocking(move || query(&mut lock(&settings))).await
    }

    /// Reads or saves settings on this thread, waiting for any other query of them to finish. Only
    /// for as the app exits, when nothing else would run, which only desktops save anything for.
    #[cfg(desktop)]
    pub(super) fn with_now<T>(&self, query: impl FnOnce(&mut Settings) -> QueryResult<T>) -> QueryResult<T> {
        query(&mut lock(&self.0))
    }
}

/// The settings of the library that is open, such as its open tab, as opposed to those shared
/// between libraries. Cheap to clone.
#[derive(Clone, Deref)]
pub(super) struct LibrarySettings(SharedSettings);

impl LibrarySettings {
    pub(super) fn new(settings: Settings) -> Self {
        LibrarySettings(SharedSettings::new(settings))
    }
}

/// Runs `query` on a blocking thread.
async fn run_blocking<T: Send + 'static, E: Into<QueryError> + Send + 'static>(
    query: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> Result<T, QueryError> {
    let result = tokio::task::spawn_blocking(query).await;
    let rows = result.map_err(|_| QueryError::Stopped)?;
    rows.map_err(Into::into)
}

/// Queries return errors rather than panicking, so a poisoned lock means a bug, which could have left
/// a transaction open. Rather than hide that, every later query panics too, on its blocking thread,
/// and is reported as having stopped.
pub(super) fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().expect("an earlier query panicked")
}

/// Reads from the library with the query that `make` returns. Signals read by `make` read it again
/// whenever they change. Otherwise, it is only read again if the component is recreated.
pub(super) fn use_query<T, E, Q>(mut make: impl FnMut() -> Q + 'static) -> Resource<Result<T, QueryError>>
where
    T: Send + 'static,
    E: Into<QueryError> + Send + 'static,
    Q: FnOnce(&mut Library) -> Result<T, E> + Send + 'static,
{
    let library = use_context::<SharedLibrary>();
    use_resource(move || {
        let (library, query) = (library.clone(), make());
        async move { library.query(query).await }
    })
}

/// Shows rows once they have been read, or why they couldn't be.
pub(super) fn loaded<T>(
    rows: &Option<Result<T, QueryError>>,
    show: impl FnOnce(&T) -> Element,
) -> Element {
    match rows {
        None => rsx! {
            div { class: "loading", role: "status", aria_label: "Loading",
                div { class: "spinner" }
            }
        },
        Some(Err(error)) => rsx! { div { class: "status", {sentence_case(&error.to_string())} } },
        Some(Ok(rows)) => show(rows),
    }
}
