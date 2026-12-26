//! A live query owns a Ghostty search. Convert transient grid references to
//! immutable viewport spans before another write, scroll or resize.
use super::{Vt, is_wide};
use ghostty_sys::*;
use std::ffi::c_void;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchSpan {
    pub row: u16,
    pub start: u16,
    pub end: u16,
    pub selected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchProgress {
    pub total: usize,
    /// Zero-based index in Ghostty's newest-to-oldest ordering.
    pub selected: Option<usize>,
    pub complete: bool,
}

impl Default for SearchProgress {
    fn default() -> Self {
        Self {
            total: 0,
            selected: None,
            complete: true,
        }
    }
}

#[derive(Default)]
pub(super) struct Search {
    handle: Option<GhosttySearch>,
    progress: SearchProgress,
    pub(super) spans: Rc<[SearchSpan]>,
}

impl Drop for Search {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            unsafe { ghostty_search_free(handle) };
        }
    }
}

fn status(search: GhosttySearch) -> GhosttySearchStatus {
    let mut status = GHOSTTY_SEARCH_STATUS_COMPLETE;
    unsafe {
        ghostty_search_get(
            search,
            GHOSTTY_SEARCH_DATA_STATUS,
            &mut status as *mut _ as *mut c_void,
        );
    }
    status
}

impl Vt {
    pub fn start_search(&mut self, needle: &str) {
        if needle.is_empty() {
            self.clear_search();
            return;
        }
        let handle = match self.search.handle {
            Some(handle) => handle,
            None => {
                let mut handle = std::ptr::null_mut();
                let result =
                    unsafe { ghostty_search_new(std::ptr::null(), &mut handle, self.term) };
                if result != GHOSTTY_SUCCESS || handle.is_null() {
                    tracing::warn!("terminal search: ghostty_search_new failed: {result:?}");
                    return;
                }
                self.search.handle = Some(handle);
                handle
            }
        };
        let value = GhosttyString {
            ptr: needle.as_ptr(),
            len: needle.len(),
        };
        let result = unsafe {
            ghostty_search_set(
                handle,
                GHOSTTY_SEARCH_OPT_NEEDLE,
                &value as *const _ as *const c_void,
            )
        };
        if result != GHOSTTY_SUCCESS {
            self.clear_search();
            return;
        }
        self.feed_search();
        self.progress_search();
    }

    pub fn clear_search(&mut self) {
        if self.search.handle.is_some() {
            self.search = Search::default();
        }
    }

    pub fn search_progress(&self) -> SearchProgress {
        self.search.progress
    }

    /// Make one bounded unit of progress. Interactive searches must not call
    /// Ghostty's blocking `run` on the UI thread.
    pub fn progress_search(&mut self) -> bool {
        let Some(search) = self.search.handle else {
            return false;
        };
        let before = (self.search.progress, self.search.spans.clone());
        let mut status = status(search);
        if status == GHOSTTY_SEARCH_STATUS_FEED_REQUIRED {
            self.feed_search();
        }
        let result = unsafe { ghostty_search_tick(search, &mut status) };
        if result == GHOSTTY_SUCCESS {
            self.read_search_data(search, status);
        }
        before.0 != self.search.progress || !Rc::ptr_eq(&before.1, &self.search.spans)
    }

    /// Navigate only after incremental indexing is complete; the Ghostty
    /// select API catches up synchronously, so calling it early could stall UI.
    pub fn search_navigate(&mut self, previous: bool) -> bool {
        let Some(search) = self.search.handle.filter(|_| self.search.progress.complete) else {
            return false;
        };
        let option = if previous {
            GHOSTTY_SEARCH_OPT_SELECT_PREV
        } else {
            GHOSTTY_SEARCH_OPT_SELECT_NEXT
        };
        if unsafe { ghostty_search_set(search, option, std::ptr::null()) } != GHOSTTY_SUCCESS {
            return false;
        }
        self.feed_search();
        true
    }

    pub(super) fn feed_search(&mut self) {
        let Some(search) = self.search.handle else {
            return;
        };
        if unsafe { ghostty_search_feed(search) } != GHOSTTY_SUCCESS {
            return;
        }
        self.read_search_data(search, status(search));
    }

    fn read_search_data(&mut self, search: GhosttySearch, status: GhosttySearchStatus) {
        let mut total = 0usize;
        let _ = unsafe {
            ghostty_search_get(
                search,
                GHOSTTY_SEARCH_DATA_TOTAL_MATCHES,
                &mut total as *mut _ as *mut c_void,
            )
        };
        let mut selected_index = 0usize;
        let selected = unsafe {
            ghostty_search_get(
                search,
                GHOSTTY_SEARCH_DATA_SELECTED_INDEX,
                &mut selected_index as *mut _ as *mut c_void,
            ) == GHOSTTY_SUCCESS
        }
        .then_some(selected_index);
        self.search.progress = SearchProgress {
            total,
            selected,
            complete: status == GHOSTTY_SEARCH_STATUS_COMPLETE,
        };

        let spans = self.viewport_matches(search);
        if self.search.spans.as_ref() != spans {
            self.search.spans = spans.into();
        }
    }

    fn viewport_matches(&self, search: GhosttySearch) -> Vec<SearchSpan> {
        let mut buffer = GhosttySelectionBuffer {
            ptr: std::ptr::null_mut(),
            cap: 0,
            len: 0,
        };
        let result = unsafe {
            ghostty_search_get(
                search,
                GHOSTTY_SEARCH_DATA_VIEWPORT_MATCHES,
                &mut buffer as *mut _ as *mut c_void,
            )
        };
        let mut matches = Vec::new();
        if result == GHOSTTY_OUT_OF_SPACE && buffer.len > 0 {
            matches = std::iter::repeat_with(|| GhosttySelection {
                size: std::mem::size_of::<GhosttySelection>(),
                ..Default::default()
            })
            .take(buffer.len)
            .collect();
            buffer.ptr = matches.as_mut_ptr();
            buffer.cap = matches.len();
            buffer.len = 0;
            if unsafe {
                ghostty_search_get(
                    search,
                    GHOSTTY_SEARCH_DATA_VIEWPORT_MATCHES,
                    &mut buffer as *mut _ as *mut c_void,
                )
            } != GHOSTTY_SUCCESS
            {
                return Vec::new();
            }
        } else if result != GHOSTTY_SUCCESS {
            return Vec::new();
        }

        let mut selected_match = GhosttySelection {
            size: std::mem::size_of::<GhosttySelection>(),
            ..Default::default()
        };
        let has_selected_match = unsafe {
            ghostty_search_get(
                search,
                GHOSTTY_SEARCH_DATA_SELECTED_MATCH,
                &mut selected_match as *mut _ as *mut c_void,
            ) == GHOSTTY_SUCCESS
        };
        let mut spans = Vec::new();
        for matched in matches.iter().take(buffer.len) {
            let selected = if has_selected_match {
                let mut equal = false;
                unsafe {
                    ghostty_terminal_selection_equal(
                        self.term,
                        matched,
                        &selected_match,
                        &mut equal,
                    );
                }
                equal
            } else {
                false
            };
            let mut start = GhosttyPointCoordinate::default();
            let mut end = GhosttyPointCoordinate::default();
            let (start_ok, end_ok) = unsafe {
                (
                    ghostty_terminal_point_from_grid_ref(
                        self.term,
                        &matched.start,
                        GHOSTTY_POINT_TAG_VIEWPORT,
                        &mut start,
                    ),
                    ghostty_terminal_point_from_grid_ref(
                        self.term,
                        &matched.end,
                        GHOSTTY_POINT_TAG_VIEWPORT,
                        &mut end,
                    ),
                )
            };
            if start_ok != GHOSTTY_SUCCESS || end_ok != GHOSTTY_SUCCESS {
                continue;
            }
            let swapped = (start.y, start.x) > (end.y, end.x);
            if swapped {
                std::mem::swap(&mut start, &mut end);
            }
            // A match ends on a wide character's first cell; cover its second too.
            if is_wide(if swapped {
                &matched.start
            } else {
                &matched.end
            }) {
                end.x = end.x.saturating_add(1);
            }
            let last_row = end.y.min(self.rows.saturating_sub(1) as u32);
            if start.y >= self.rows as u32 || start.y > last_row {
                continue;
            }
            for row in start.y..=last_row {
                let first = if row == start.y { start.x } else { 0 };
                let last = if row == end.y {
                    end.x
                } else {
                    self.cols.saturating_sub(1)
                };
                if first <= last && first < self.cols {
                    spans.push(SearchSpan {
                        row: row as u16,
                        start: first,
                        end: last.min(self.cols.saturating_sub(1)),
                        selected,
                    });
                }
            }
        }
        spans
    }
}
