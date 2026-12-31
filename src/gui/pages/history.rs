//! Every play in the history, newest first, read as it is scrolled through.

use dioxus::prelude::*;

use crate::gui::{
    Live,
    components::{artwork::ArtworkImage, item_menu::ItemMenu, notices::NoticeList},
    library::{LibraryDrag, SharedLibrary},
    navigation::{Navigator, Page, View},
    sidebar::enqueue::Enqueuer,
};
use crate::{
    history::{HistoryPage, PlayId, Played},
    queue::Enqueue,
};

/// How many plays are read at a time, including hidden ones.
const PAGE: i64 = 100;

/// The plays read so far, newest first.
#[derive(Default)]
struct Loaded {
    played: Vec<Played>,
    /// How many were left out, because their tracks aren't in the library.
    hidden: usize,
    /// The newest and oldest plays read, including hidden ones.
    newest: Option<PlayId>,
    oldest: Option<PlayId>,
    /// Whether the oldest play has been read.
    complete: bool,
    loading: bool,
    /// Changes whenever the marker at the end of the list should be observed again.
    marker: usize,
}

impl Loaded {
    fn push_older(&mut self, page: HistoryPage) {
        let read = page.played.len() + page.hidden;
        self.complete = i64::try_from(read).unwrap_or(i64::MAX) < PAGE;
        self.newest = self.newest.or(page.newest);
        self.oldest = page.oldest.or(self.oldest);
        self.hidden += page.hidden;
        self.played.extend(page.played);
        self.marker += 1;
    }

    fn push_newer(&mut self, page: HistoryPage) {
        self.newest = page.newest.or(self.newest);
        self.oldest = self.oldest.or(page.oldest);
        self.hidden += page.hidden;
        self.played.splice(0..0, page.played);
    }
}

#[component]
pub(crate) fn HistoryTab() -> Element {
    let library = use_context::<SharedLibrary>();
    let mut notices = use_context::<NoticeList>();
    let enqueuer = use_context::<Enqueuer>();
    let add_title = enqueuer.add_title();
    let item_menu = use_context::<ItemMenu>();
    let library_drag = use_context::<LibraryDrag>();
    let navigator = use_context::<Navigator>();
    let Live { state, .. } = use_context();
    let mut loaded = use_signal(Loaded::default);

    // Reads plays as the player records them, once the tab has some to add to.
    let recorded = use_memo(move || state.read().recorded);
    let mut seen = use_hook(|| CopyValue::new(None::<u64>));
    let shared = library.clone();
    use_effect(move || {
        let count = recorded();
        if seen.replace(Some(count)).is_none_or(|seen| seen == count) {
            return;
        }
        let newest = loaded.peek().newest;
        match newest {
            Some(newest) => {
                let shared = shared.clone();
                spawn(async move {
                    match shared.query_history(move |history, library| history.after(newest, library)).await {
                        Ok(page) => loaded.write().push_newer(page),
                        Err(error) => notices.error(error.to_string()),
                    }
                });
            },
            // Nothing was read, because the history was empty, so it is read from the start.
            None => {
                let mut loaded = loaded.write();
                loaded.complete = false;
                loaded.marker += 1;
            },
        }
    });

    let load_older = move || {
        let (oldest, idle) = {
            let loaded = loaded.peek();
            (loaded.oldest, !loaded.loading && !loaded.complete)
        };
        if !idle {
            return;
        }
        loaded.write().loading = true;
        let library = library.clone();
        spawn(async move {
            let result = library.query_history(move |history, library| {
                history.before(oldest, PAGE, library)
            }).await;
            let mut loaded = loaded.write();
            loaded.loading = false;
            match result {
                Ok(page) => loaded.push_older(page),
                Err(error) => {
                    // Stops reading, rather than failing again for every scroll.
                    loaded.complete = true;
                    notices.error(error.to_string());
                },
            }
        });
    };

    let loaded = loaded.read();
    rsx! {
        Page { class: "history",
            if loaded.hidden > 0 {
                div { class: "status",
                    "{loaded.hidden} plays aren't shown, because their tracks aren't in the library."
                }
            }
            for day in loaded.played.chunk_by(|a, b| date(a) == date(b)) {
                section { key: "{date(&day[0])}",
                    h2 { class: "day", {day_heading(date(&day[0]))} }
                    for played in day {
                        div {
                            key: "{played.id.number()}",
                            class: "history-row",
                            title: add_title.as_str(),
                            onclick: {
                                let item = Enqueue::Track(played.track.path().clone());
                                move |_| enqueuer.push(item.clone())
                            },
                            oncontextmenu: item_menu.opener(Enqueue::Track(played.track.path().clone())),
                            draggable: LibraryDrag::DRAGGABLE,
                            ondragstart: library_drag.starter(Enqueue::Track(played.track.path().clone())),
                            ondragend: library_drag.ender(),
                            span { class: "time", {played.played_at.get(11..16).unwrap_or_default()} }
                            ArtworkImage {
                                path: played.track.album().cover().map(|cover| cover.to_path_buf()),
                                class: "history-cover",
                            }
                            // The track's artist only where it differs from the album's, as on
                            // album pages.
                            div { class: "history-title",
                                "{played.track.title()}"
                                if *played.track.artist_text() != *played.track.artist().name() {
                                    span { class: "detail", " - {played.track.artist_text()}" }
                                }
                            }
                            span {
                                class: "link",
                                onclick: {
                                    let view = View::Artist(played.track.artist().dir().clone());
                                    move |event: MouseEvent| {
                                        event.stop_propagation();
                                        navigator.open(view.clone());
                                    }
                                },
                                "{played.track.artist().name()}"
                            }
                            span {
                                class: "link",
                                onclick: {
                                    let view = View::Album(played.track.album().dir().clone());
                                    move |event: MouseEvent| {
                                        event.stop_propagation();
                                        navigator.open(view.clone());
                                    }
                                },
                                "{played.track.album().title()}"
                            }
                        }
                    }
                }
            }
            if !loaded.complete {
                // Recreated after each read, because the observer only reports changes, and the
                // marker could still be in view.
                for marker in std::iter::once(loaded.marker) {
                    div {
                        key: "{marker}",
                        class: "status",
                        onvisible: {
                            let mut load_older = load_older.clone();
                            move |event: VisibleEvent| {
                                if event.is_intersecting().unwrap_or(false) {
                                    load_older();
                                }
                            }
                        },
                        "Loading..."
                    }
                }
            } else if loaded.played.is_empty() && loaded.hidden == 0 {
                div { class: "status", "Nothing has been played yet." }
            }
        }
    }
}

/// The local date that a track was played on, as `YYYY-MM-DD`.
fn date(played: &Played) -> &str {
    played.played_at.get(..10).unwrap_or_default()
}

/// Heads a day's plays, as in `Thursday 3 December 2026`, from `YYYY-MM-DD`.
fn day_heading(date: &str) -> String {
    const MONTHS: [&str; 12] = [
        "January", "February", "March", "April", "May", "June",
        "July", "August", "September", "October", "November", "December",
    ];
    const WEEKDAYS: [&str; 7] =
        ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

    let part = |range| date.get(range).and_then(|part: &str| part.parse::<usize>().ok());
    let (Some(year), Some(month), Some(day)) = (part(0..4), part(5..7), part(8..10)) else {
        return date.to_owned();
    };
    match (MONTHS.get(month.wrapping_sub(1)), day) {
        (Some(name), 1..=31) => format!("{} {day} {name} {year}", WEEKDAYS[weekday(year, month, day)]),
        _ => date.to_owned(),
    }
}

/// The day of the week, from Sunday as 0, by Sakamoto's method. `month` must be from 1 to 12.
fn weekday(year: usize, month: usize, day: usize) -> usize {
    const OFFSETS: [usize; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let year = if month < 3 { year - 1 } else { year };
    (year + year / 4 - year / 100 + year / 400 + OFFSETS[month - 1] + day) % 7
}

#[cfg(test)]
mod tests {
    use super::day_heading;

    #[test]
    fn days_are_headed_with_their_weekday() {
        for (date, expected) in [
            ("2026-12-03", "Thursday 3 December 2026"),
            ("2000-01-01", "Saturday 1 January 2000"),
            ("2024-02-29", "Thursday 29 February 2024"),
            ("1999-12-31", "Friday 31 December 1999"),
        ] {
            assert_eq!(day_heading(date), expected);
        }
    }

    #[test]
    fn unusual_dates_are_shown_as_they_are() {
        for date in ["2026-13-01", "2026-00-01", "2026-12-00", "nonsense"] {
            assert_eq!(day_heading(date), date);
        }
    }
}
