//! Per-invocation raw access tracking for session-tree analytics.

use ase_core::{RawStore, Result, SpanRef};
use ase_index::FsRawStore;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub(super) struct TreeAccessTrace {
    pub(super) raw_files: BTreeSet<u32>,
    pub(super) raw_spans: BTreeSet<(u32, u64, u32)>,
    pub(super) projected_files: BTreeSet<u32>,
}

pub(super) struct TreeRawStore<'a> {
    inner: &'a FsRawStore,
    track: bool,
    trace: RefCell<TreeAccessTrace>,
}

impl<'a> TreeRawStore<'a> {
    pub(super) fn new(inner: &'a FsRawStore, track: bool) -> Self {
        Self {
            inner,
            track,
            trace: RefCell::new(TreeAccessTrace::default()),
        }
    }

    pub(super) fn note_projection(&self, file_id: u32) {
        if self.track {
            self.trace.borrow_mut().projected_files.insert(file_id);
        }
    }

    #[cfg(test)]
    pub(super) fn trace(&self) -> TreeAccessTrace {
        self.trace.borrow().clone()
    }
}

impl RawStore for TreeRawStore<'_> {
    fn bytes(&self, file_id: u32) -> Result<Arc<[u8]>> {
        if self.track {
            self.trace.borrow_mut().raw_files.insert(file_id);
        }
        self.inner.bytes(file_id)
    }

    fn span(&self, span: SpanRef) -> Result<Vec<u8>> {
        if self.track {
            self.trace
                .borrow_mut()
                .raw_spans
                .insert((span.file, span.off, span.len));
        }
        self.inner.span(span)
    }
}

#[cfg(test)]
thread_local! {
    static LAST_TREE_ACCESS_TRACE: RefCell<Option<TreeAccessTrace>> = RefCell::new(None);
}

#[cfg(test)]
pub(super) fn record_tree_access_trace(trace: TreeAccessTrace) {
    LAST_TREE_ACCESS_TRACE.with(|slot| *slot.borrow_mut() = Some(trace));
}

#[cfg(test)]
pub(super) fn take_tree_access_trace() -> TreeAccessTrace {
    LAST_TREE_ACCESS_TRACE.with(|slot| {
        slot.borrow_mut()
            .take()
            .expect("tree access trace was recorded")
    })
}
