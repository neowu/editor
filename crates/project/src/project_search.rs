use std::cell::LazyCell;
use std::collections::BTreeSet;
use std::io::Read;
use std::mem;
use std::ops::Range;
use std::path::Path;
use std::path::PathBuf;
use std::pin::pin;
use std::sync::Arc;

use async_channel::Receiver;
use async_channel::Sender;
use async_channel::bounded;
use async_channel::unbounded;
use async_macos::yield_now;
use exception::Exception;
use exception::exception;
use file_content::ByteContent;
use file_content::decode_byte_header;
use file_content::decode_text;
use fs::Fs;
use futures::FutureExt as _;
use futures::StreamExt as _;
use futures::channel::oneshot;
use futures::future;
use futures::select_biased;
use futures::stream::FuturesOrdered;
use gpui::App;
use gpui::AppContext as _;
use gpui::AsyncApp;
use gpui::Entity;
use gpui::Task;
use language::Buffer;
use language::BufferSnapshot;
use path::rel_path::RelPath;
use rope::Rope;
use rustc_hash::FxHashMap;
use text::LineEnding;
use worktree::Entry;
use worktree::ProjectEntryId;
use worktree::Snapshot;
use worktree::Worktree;
use worktree::WorktreeSettings;

use crate::ProjectItem as _;
use crate::ProjectPath;
use crate::buffer_store::BufferStore;
use crate::search::SearchQuery;
use crate::search::SearchResult;
use crate::worktree_store::WorktreeStore;

pub(crate) struct Search {
    buffer_store: Entity<BufferStore>,
    worktree_store: Entity<WorktreeStore>,
    kind: SearchKind,
}

/// Represents search setup, before it is started with [`Search::start`].
enum SearchKind {
    /// Inspects file contents on disk, loading a buffer only once a file is known to match.
    Local { fs: Arc<Fs>, worktrees: Vec<Entity<Worktree>> },
    /// Run search against a known set of candidates.
    OpenBuffersOnly,
}

#[must_use]
pub struct SearchResults {
    /// Keeps the search running; dropping it cancels the search.
    _task_handle: Task<()>,
    pub rx: Receiver<SearchResult>,
}

#[derive(Clone)]
enum FindSearchCandidates {
    Local {
        fs: Arc<Fs>,
        /// All project paths, filtered by include/exclude, open-only and ignored settings without reading contents.
        input_paths_rx: Receiver<InputPath>,
        /// After that, if the buffer is not yet loaded, we'll figure out if it contains at least one match
        /// based on disk contents of a buffer. This step is not performed for buffers we already have in memory.
        confirm_contents_will_match_tx: Sender<MatchingEntry>,
        confirm_contents_will_match_rx: Receiver<MatchingEntry>,
    },
    OpenBuffersOnly,
}

impl Search {
    pub(crate) fn local(
        fs: Arc<Fs>,
        buffer_store: Entity<BufferStore>,
        worktree_store: Entity<WorktreeStore>,
        cx: &App,
    ) -> Self {
        let mut worktrees = worktree_store.read(cx).visible_worktrees(cx).collect::<Vec<_>>();
        worktrees.sort_by_key(|worktree| worktree.read(cx).id());
        Self { kind: SearchKind::Local { fs, worktrees }, buffer_store, worktree_store }
    }

    pub(crate) const fn open_buffers_only(
        buffer_store: Entity<BufferStore>,
        worktree_store: Entity<WorktreeStore>,
    ) -> Self {
        Self { kind: SearchKind::OpenBuffersOnly, buffer_store, worktree_store }
    }

    const MAX_SEARCH_RESULT_FILES: usize = 5_000;
    const MAX_SEARCH_RESULT_RANGES: usize = 10_000;

    pub(crate) fn start(mut self, query: SearchQuery, cx: &App) -> SearchResults {
        const MAX_CONCURRENT_BUFFER_OPENS: usize = 64;
        // More workers only contend on file reads: about the same wall time for twice the CPU.
        const MAX_WORKERS: usize = 6;

        let mut open_buffers = FxHashMap::default();
        let mut unnamed_buffers = Vec::new();
        let mut entryless_file_buffers = Vec::new();
        let searches_all_unnamed_buffers = !matches!(self.kind, SearchKind::OpenBuffersOnly);
        let buffers = self.buffer_store.read(cx);
        for handle in buffers.buffers() {
            let buffer = handle.read(cx);
            if !buffers.is_searchable(buffer.buffer_id())
                || buffer.file().is_some_and(|file| file.disk_state().is_deleted())
            {
                continue;
            }
            if let Some(entry_id) = buffer.entry_id(cx) {
                open_buffers.insert(entry_id, buffer.as_rope().clone());
            } else if searches_all_unnamed_buffers {
                if let Some(file) = buffer.file() {
                    let sort_key = (file.worktree_id(cx).to_usize(), Arc::clone(file.path()));
                    entryless_file_buffers.push((sort_key, handle));
                } else {
                    unnamed_buffers.push(handle);
                }
            }
        }
        unnamed_buffers.sort_by_cached_key(|buffer| path_key_sort_key(buffer, cx));
        entryless_file_buffers.sort_by(|(key_a, _), (key_b, _)| key_a.cmp(key_b));
        let open_buffers = Arc::new(open_buffers);
        let executor = cx.background_executor().clone();
        let (tx, rx) = unbounded();
        let (grab_buffer_snapshot_tx, grab_buffer_snapshot_rx) = unbounded::<Entity<Buffer>>();
        let task = cx.spawn(async move |cx| {
            for buffer in unnamed_buffers {
                _ = grab_buffer_snapshot_tx.send(buffer).await;
            }

            let (find_all_matches_tx, find_all_matches_rx) = bounded(MAX_CONCURRENT_BUFFER_OPENS);
            let query = Arc::new(query);
            let (candidate_searcher, mut tasks) = match self.kind {
                SearchKind::OpenBuffersOnly => {
                    let open_buffers = cx.update(|cx| self.all_loaded_buffers(&query, cx));
                    let fill_requests = cx
                        .background_spawn(async move {
                            for buffer in open_buffers {
                                if grab_buffer_snapshot_tx.send(buffer).await.is_err() {
                                    return;
                                }
                            }
                        })
                        .boxed_local();
                    (FindSearchCandidates::OpenBuffersOnly, vec![fill_requests])
                }
                SearchKind::Local { fs, ref mut worktrees } => {
                    let (get_buffer_for_full_scan_tx, get_buffer_for_full_scan_rx) = unbounded();
                    let (confirm_contents_will_match_tx, confirm_contents_will_match_rx) = bounded(64);
                    let (sorted_search_results_tx, sorted_search_results_rx) = unbounded();

                    let (input_paths_tx, input_paths_rx) = unbounded();
                    let tasks = vec![
                        cx.spawn(Self::provide_search_paths(
                            mem::take(worktrees),
                            Arc::clone(&query),
                            input_paths_tx,
                            sorted_search_results_tx,
                            tx.clone(),
                        ))
                        .boxed_local(),
                        Self::open_buffers(
                            self.buffer_store,
                            get_buffer_for_full_scan_rx,
                            grab_buffer_snapshot_tx,
                            entryless_file_buffers,
                            cx.clone(),
                        )
                        .boxed_local(),
                        cx.background_spawn(Self::maintain_sorted_search_results(
                            sorted_search_results_rx,
                            get_buffer_for_full_scan_tx,
                        ))
                        .boxed_local(),
                    ];
                    (
                        FindSearchCandidates::Local {
                            fs,
                            confirm_contents_will_match_tx,
                            confirm_contents_will_match_rx,
                            input_paths_rx,
                        },
                        tasks,
                    )
                }
            };

            let worker_executor = executor.clone();
            let worker_pool = executor.spawn(async move {
                let num_cpus = worker_executor.num_cpus();

                assert!(num_cpus > 0);
                worker_executor
                    .scoped(|scope| {
                        let worker_count = (num_cpus - 1).clamp(1, MAX_WORKERS);
                        for _ in 0..worker_count {
                            let worker = Worker {
                                query: Arc::clone(&query),
                                open_buffers: Arc::clone(&open_buffers),
                                candidates: candidate_searcher.clone(),
                                find_all_matches_rx: find_all_matches_rx.clone(),
                            };
                            scope.spawn(worker.run());
                        }

                        drop(find_all_matches_rx);
                        drop(candidate_searcher);
                    })
                    .await;
            });

            let (sorted_matches_tx, sorted_matches_rx) = unbounded();
            tasks.push(worker_pool.boxed_local());
            tasks.push(
                Self::grab_buffer_snapshots(
                    grab_buffer_snapshot_rx,
                    find_all_matches_tx,
                    sorted_matches_tx,
                    cx.clone(),
                )
                .boxed_local(),
            );
            tasks.push(Self::ensure_matched_ranges_are_reported_in_order(sorted_matches_rx, tx).boxed_local());
            future::join_all(tasks).await;
        });

        SearchResults { _task_handle: task, rx }
    }

    fn provide_search_paths(
        worktrees: Vec<Entity<Worktree>>,
        query: Arc<SearchQuery>,
        tx: Sender<InputPath>,
        results: Sender<oneshot::Receiver<ProjectPath>>,
        results_tx: Sender<SearchResult>,
    ) -> impl AsyncFnOnce(&mut AsyncApp) {
        async move |cx| {
            _ = async move {
                let gitignored_tracker = PathInclusionMatcher::new(Arc::clone(&query));
                let include_ignored = query.include_ignored();
                for worktree in worktrees {
                    let mut scan_complete = pin!(worktree.read_with(cx, |worktree, _| worktree.scan_complete()));
                    if scan_complete.as_mut().now_or_never().is_none() {
                        _ = results_tx.send(SearchResult::WaitingForScan).await;
                        scan_complete.await;
                        _ = results_tx.send(SearchResult::Searching).await;
                    }

                    let (mut snapshot, worktree_settings) =
                        worktree.read_with(cx, |this, _| (this.snapshot(), this.settings()));
                    if query.include_ignored() {
                        // Pre-fetch all of the ignored directories as they're going to be searched.
                        let mut entries_to_refresh = vec![];

                        for entry in snapshot.entries(query.include_ignored(), 0) {
                            if gitignored_tracker.should_scan_gitignored_dir(entry, &snapshot, &worktree_settings) {
                                entries_to_refresh.push(Arc::clone(&entry.path));
                            }
                        }
                        let barrier = worktree.update(cx, |this, _| {
                            let barrier = entries_to_refresh
                                .into_iter()
                                .map(|path| this.add_path_prefix_to_scan(path).into_future())
                                .collect::<Vec<_>>();
                            Some(barrier)
                        });
                        if let Some(barriers) = barrier {
                            future::join_all(barriers).await;
                        }
                        snapshot = worktree.read_with(cx, |this, _| this.snapshot());
                    }
                    let tx = tx.clone();
                    let results = results.clone();
                    let snapshot = Arc::new(snapshot);

                    cx.background_executor()
                        .spawn(async move {
                            for entry in snapshot.files(include_ignored, 0) {
                                let (should_scan_tx, should_scan_rx) = oneshot::channel();

                                let Ok(()) = tx
                                    .send(InputPath {
                                        entry: entry.clone(),
                                        snapshot: Arc::clone(&snapshot),
                                        should_scan_tx,
                                    })
                                    .await
                                else {
                                    return;
                                };
                                if results.send(should_scan_rx).await.is_err() {
                                    return;
                                }
                            }
                        })
                        .await;
                }
                Ok::<_, Exception>(())
            }
            .await;
        }
    }

    async fn maintain_sorted_search_results(
        rx: Receiver<oneshot::Receiver<ProjectPath>>,
        paths_for_full_scan: Sender<ProjectPath>,
    ) {
        // One file past the limit tells a full result from a truncated one.
        const LIMIT: usize = Search::MAX_SEARCH_RESULT_FILES + 1;
        let mut rx = pin!(rx);
        let mut matched = 0;
        while let Some(next_path_result) = rx.next().await {
            let Ok(successful_path) = next_path_result.await else {
                // This file did not produce a match, hence skip it.
                continue;
            };
            if paths_for_full_scan.send(successful_path).await.is_err() {
                return;
            }
            matched += 1;
            if matched >= LIMIT {
                break;
            }
        }
    }

    /// Background workers cannot open buffers by themselves, hence main thread will do it on their behalf.
    async fn open_buffers(
        buffer_store: Entity<BufferStore>,
        rx: Receiver<ProjectPath>,
        find_all_matches_tx: Sender<Entity<Buffer>>,
        sorted_entryless_file_buffers: Vec<((usize, Arc<RelPath>), Entity<Buffer>)>,
        mut cx: AsyncApp,
    ) {
        let mut entryless_file_buffers = sorted_entryless_file_buffers.into_iter().peekable();
        let mut rx = pin!(rx.ready_chunks(64));
        _ = async move {
            while let Some(requested_paths) = rx.next().await {
                let mut buffers = buffer_store.update(&mut cx, |this, cx| {
                    requested_paths.iter().map(|path| this.open_buffer(path.clone(), cx)).collect::<FuturesOrdered<_>>()
                });
                let mut sort_keys =
                    requested_paths.iter().map(|path| (path.worktree_id.to_usize(), Arc::clone(&path.path)));
                while let Some(buffer) = buffers.next().await {
                    if let Some(sort_key) = sort_keys.next() {
                        while let Some((_, entryless_buffer)) =
                            entryless_file_buffers.next_if(|(key, _)| *key < sort_key)
                        {
                            find_all_matches_tx.send(entryless_buffer).await?;
                        }
                    }
                    match buffer {
                        Ok(buffer) => find_all_matches_tx.send(buffer).await?,
                        Err(error) => log::error!("{error:#}"),
                    }
                }
            }
            for (_, entryless_buffer) in entryless_file_buffers {
                find_all_matches_tx.send(entryless_buffer).await?;
            }
            Result::<_, Exception>::Ok(())
        }
        .await;
    }

    async fn grab_buffer_snapshots(
        rx: Receiver<Entity<Buffer>>,
        find_all_matches_tx: Sender<FindAllMatchesRequest>,
        results: Sender<oneshot::Receiver<(Entity<Buffer>, Vec<Range<text::Anchor>>)>>,
        cx: AsyncApp,
    ) {
        _ = async move {
            while let Ok(buffer) = rx.recv().await {
                let snapshot = buffer.read_with(&cx, |buffer, _| buffer.snapshot());
                let (tx, rx) = oneshot::channel();
                find_all_matches_tx.send(FindAllMatchesRequest { buffer, snapshot, report_matches: tx }).await?;
                results.send(rx).await?;
            }
            Result::<_, Exception>::Ok(())
        }
        .await;
    }

    async fn ensure_matched_ranges_are_reported_in_order(
        rx: Receiver<oneshot::Receiver<(Entity<Buffer>, Vec<Range<text::Anchor>>)>>,
        tx: Sender<SearchResult>,
    ) {
        _ = async move {
            let mut budget = ResultBudget::new();
            while let Ok(next_buffer_matches) = rx.recv().await {
                let Ok((buffer, mut ranges)) = next_buffer_matches.await else {
                    continue;
                };

                let omitted = budget.take(&mut ranges);
                if !ranges.is_empty() {
                    tx.send(SearchResult::Buffer { buffer, ranges }).await?;
                }
                if omitted {
                    _ = tx.send(SearchResult::LimitReached).await;
                    break;
                }
            }
            Ok::<_, Exception>(())
        }
        .await;
    }

    fn all_loaded_buffers(&self, search_query: &SearchQuery, cx: &App) -> Vec<Entity<Buffer>> {
        let worktree_store = self.worktree_store.read(cx);
        let mut buffers = search_query
            .buffers()
            .into_iter()
            .flatten()
            .filter(|buffer| {
                let b = buffer.read(cx);
                if let Some(file) = b.file() {
                    if file.disk_state().is_deleted() {
                        return false;
                    }
                    if !search_query.match_path(file.path()) {
                        return false;
                    }
                    if !search_query.include_ignored()
                        && let Some(entry) =
                            b.entry_id(cx).and_then(|entry_id| worktree_store.entry_for_id(entry_id, cx))
                        && entry.is_ignored
                    {
                        return false;
                    }
                }
                true
            })
            .cloned()
            .collect::<Vec<_>>();
        buffers.sort_by_cached_key(|buffer| path_key_sort_key(buffer, cx));
        buffers.dedup_by_key(|buffer| buffer.entity_id());

        buffers
    }
}

fn path_key_sort_key(buffer: &Entity<Buffer>, cx: &App) -> (Option<usize>, Option<Arc<RelPath>>, String) {
    let buffer = buffer.read(cx);
    match buffer.file() {
        Some(file) => (Some(file.worktree_id(cx).to_usize()), Some(Arc::clone(file.path())), String::new()),
        None => (None, None, buffer.buffer_id().to_string()),
    }
}

struct Worker {
    query: Arc<SearchQuery>,
    open_buffers: Arc<FxHashMap<ProjectEntryId, Rope>>,
    candidates: FindSearchCandidates,
    /// Ok, we're back in background: run full scan & find all matches in a given buffer snapshot.
    /// Then, when you're done, share them via the channel you were given.
    find_all_matches_rx: Receiver<FindAllMatchesRequest>,
}

impl Worker {
    async fn run(self) {
        let (input_paths_rx, confirm_contents_will_match_rx, mut confirm_contents_will_match_tx, fs) =
            match self.candidates {
                FindSearchCandidates::Local {
                    fs,
                    input_paths_rx,
                    confirm_contents_will_match_rx,
                    confirm_contents_will_match_tx,
                } => (input_paths_rx, confirm_contents_will_match_rx, confirm_contents_will_match_tx, Some(fs)),
                FindSearchCandidates::OpenBuffersOnly => (unbounded().1, unbounded().1, unbounded().0, None),
            };
        // WorkerA: grabs a request for "find all matches in file/a" <- takes 5 minutes
        // right after: WorkerB: grabs a request for "find all matches in file/b" <- takes 5 seconds
        let mut find_all_matches = pin!(self.find_all_matches_rx.fuse());
        let mut find_first_match = pin!(confirm_contents_will_match_rx.fuse());
        let mut scan_path = pin!(input_paths_rx.fuse());

        loop {
            let handler = RequestHandler {
                query: &self.query,
                open_entries: &self.open_buffers,
                fs: fs.as_deref(),
                confirm_contents_will_match_tx: &confirm_contents_will_match_tx,
            };
            // On a closed stage, swap in a dummy pipe instead of closing the next stage: another worker may
            // still push there, so a next-stage channel closes only when all workers do.
            select_biased! {
                find_all_matches = find_all_matches.next() => {
                    let Some(matches) = find_all_matches else {
                        continue;
                    };
                    handler.handle_find_all_matches(matches).await;
                },
                find_first_match = find_first_match.next() => {
                    if let Some(buffer_with_at_least_one_match) = find_first_match {
                        handler.handle_find_first_match(buffer_with_at_least_one_match).await;
                    }
                },
                scan_path = scan_path.next() => {
                    if let Some(path_to_scan) = scan_path {
                        handler.handle_scan_path(path_to_scan).await;
                    } else {
                        // If we're the last worker to notice that this is not producing values, close the upstream.
                        confirm_contents_will_match_tx = bounded(1).0;
                    }

                 }
                 complete => {
                     break
                },

            }
        }
    }
}

struct RequestHandler<'worker> {
    query: &'worker SearchQuery,
    fs: Option<&'worker Fs>,
    open_entries: &'worker FxHashMap<ProjectEntryId, Rope>,
    confirm_contents_will_match_tx: &'worker Sender<MatchingEntry>,
}

impl RequestHandler<'_> {
    async fn handle_find_all_matches(&self, request: FindAllMatchesRequest) {
        let FindAllMatchesRequest { buffer, snapshot, report_matches } = request;
        // One range past the limit tells a full result from a truncated one.
        let ranges = self
            .query
            .search(&snapshot, None, Search::MAX_SEARCH_RESULT_RANGES + 1)
            .await
            .iter()
            .map(|range| snapshot.anchor_before(range.start)..snapshot.anchor_after(range.end))
            .collect::<Vec<_>>();

        _ = report_matches.send((buffer, ranges));
    }

    async fn handle_find_first_match(&self, entry: MatchingEntry) {
        async move {
            let abs_path = entry.worktree_root.join(entry.path.path.as_std_path());
            let fs = self.fs.ok_or_else(|| exception!("no filesystem for an open-buffers-only search"))?;
            let mut file = match fs.open_sync(&abs_path) {
                Ok(file) => file,
                Err(error) => {
                    log::error!("{error:#}");
                    return Ok::<_, Exception>(());
                }
            };

            let Some(text) = read_text(&mut file).await? else {
                log::debug!("Skipping binary file {abs_path:?}");
                return Ok(());
            };
            if self.query.is_match(&text) {
                // Yes, we should scan the whole file.
                _ = entry.should_scan_tx.send(entry.path);
            }
            Ok(())
        }
        .await
        .ok();
    }

    async fn handle_scan_path(&self, req: InputPath) {
        _ = async move {
            let InputPath { entry, snapshot, should_scan_tx } = req;

            if entry.is_fifo || !entry.is_file() {
                return Ok(());
            }

            if self.query.filters_path() {
                let matched_path = if self.query.match_full_paths() {
                    let mut full_path = snapshot.root_name().to_owned();
                    full_path.push(&entry.path);
                    self.query.match_path(&full_path)
                } else {
                    self.query.match_path(&entry.path)
                };
                if !matched_path {
                    return Ok(());
                }
            }

            if let Some(text) = self.open_entries.get(&entry.id) {
                if !self.query.is_match(&text.to_string()) {
                    return Ok(());
                }
                _ = should_scan_tx.send(ProjectPath { worktree_id: snapshot.id(), path: Arc::clone(&entry.path) });
            } else {
                self.confirm_contents_will_match_tx
                    .send(MatchingEntry {
                        should_scan_tx,
                        worktree_root: Arc::clone(snapshot.abs_path()),
                        path: ProjectPath { worktree_id: snapshot.id(), path: Arc::clone(&entry.path) },
                    })
                    .await?;
            }

            Ok::<_, Exception>(())
        }
        .await;
    }
}

/// The text of a file as its buffer would have it, or `None` if the file is binary.
async fn read_text(file: &mut (dyn Read + Send)) -> Result<Option<String>, Exception> {
    const PREFIX_BYTES: usize = 8 * 1024;
    const BLOCK_BYTES: usize = 64 * 1024;
    let mut bytes = Vec::with_capacity(PREFIX_BYTES);
    file.take(PREFIX_BYTES as u64).read_to_end(&mut bytes)?;
    if decode_byte_header(&bytes).1 == ByteContent::Binary {
        return Ok(None);
    }
    while file.take(BLOCK_BYTES as u64).read_to_end(&mut bytes)? == BLOCK_BYTES {
        yield_now().await;
    }
    let mut text = decode_text(bytes)?;
    LineEnding::normalize(&mut text);
    Ok(Some(text))
}

struct InputPath {
    entry: Entry,
    snapshot: Arc<Snapshot>,
    should_scan_tx: oneshot::Sender<ProjectPath>,
}

struct MatchingEntry {
    worktree_root: Arc<Path>,
    path: ProjectPath,
    should_scan_tx: oneshot::Sender<ProjectPath>,
}

struct FindAllMatchesRequest {
    buffer: Entity<Buffer>,
    snapshot: BufferSnapshot,
    report_matches: oneshot::Sender<(Entity<Buffer>, Vec<Range<text::Anchor>>)>,
}

/// Inverse glob: whether a gitignored dir may contain include/exclude hits and so must be scanned.
struct PathInclusionMatcher {
    included: BTreeSet<PathBuf>,
    query: Arc<SearchQuery>,
}

impl PathInclusionMatcher {
    fn new(query: Arc<SearchQuery>) -> Self {
        let mut included = BTreeSet::new();
        // Keep each glob's literal prefix (`src/**/*.rs` -> `src/`); a dir is scanned if it's a non-empty
        // substring of any prefix.
        if query.filters_path() {
            included.extend(query.files_to_include().sources().map(glob_literal_prefix));
        }
        Self { included, query }
    }

    fn should_scan_gitignored_dir(
        &self,
        entry: &Entry,
        snapshot: &Snapshot,
        worktree_settings: &WorktreeSettings,
    ) -> bool {
        if !entry.is_ignored || !entry.kind.is_unloaded() {
            return false;
        }
        if !self.query.include_ignored() {
            return false;
        }
        if worktree_settings.is_path_excluded(&entry.path) {
            return false;
        }
        if !self.query.filters_path() {
            return true;
        }

        let as_abs_path = LazyCell::new(move || snapshot.absolutize(&entry.path));
        let entry_path = &entry.path;
        // 3. Check Exclusions (Pruning)
        // If the current path is a child of an excluded path, we stop.
        let is_excluded = self.path_is_definitely_excluded(entry_path, snapshot);

        if is_excluded {
            return false;
        }

        // 4. Check Inclusions (Traversal)
        if self.included.is_empty() {
            return true;
        }

        // We scan if the current path is a descendant of an include prefix
        // OR if the current path is an ancestor of an include prefix (we need to go deeper to find it).

        self.included.iter().any(|prefix| {
            let (prefix_matches_entry, entry_matches_prefix) = if prefix.is_absolute() {
                (prefix.starts_with(&**as_abs_path), as_abs_path.starts_with(prefix))
            } else {
                RelPath::new(prefix)
                    .map_or((false, false), |prefix| (prefix.starts_with(entry_path), entry_path.starts_with(&prefix)))
            };

            // Keep scanning inside the target zone (glob `src/`, at `src/lib/`) or above it (glob `src/foo/`, at
            // `src/`).
            prefix_matches_entry || entry_matches_prefix
        })
    }
    fn path_is_definitely_excluded(&self, path: &RelPath, snapshot: &Snapshot) -> bool {
        if !self.query.files_to_exclude().sources().next().is_none() {
            let mut path = if self.query.match_full_paths() {
                let mut full_path = snapshot.root_name().to_owned();
                full_path.push(path);
                full_path
            } else {
                path.to_owned()
            };
            loop {
                if self.query.files_to_exclude().is_match(&path) {
                    return true;
                } else if !path.pop() {
                    return false;
                }
            }
        }
        false
    }
}

/// The leading path components of `glob` that contain no glob syntax, e.g. `src` for `src/**/*.rs`.
fn glob_literal_prefix(glob: &str) -> PathBuf {
    let mut prefix = if glob.starts_with('/') { PathBuf::from("/") } else { PathBuf::new() };
    for component in glob.split('/').filter(|component| !component.is_empty()) {
        let mut literal = String::new();
        let mut chars = component.chars();
        while let Some(character) = chars.next() {
            match character {
                '\\' => literal.extend(chars.next()),
                '*' | '?' | '[' | '{' => return prefix,
                _ => literal.push(character),
            }
        }
        prefix.push(literal);
    }
    prefix
}

/// The files and ranges a search may still report.
struct ResultBudget {
    files: usize,
    ranges: usize,
}

impl ResultBudget {
    const fn new() -> Self {
        Self { files: Search::MAX_SEARCH_RESULT_FILES, ranges: Search::MAX_SEARCH_RESULT_RANGES }
    }

    /// Cuts one file's ranges to what is left; returns whether any were left out.
    fn take<T>(&mut self, ranges: &mut Vec<T>) -> bool {
        if ranges.is_empty() {
            return false;
        }
        let allowed = if self.files == 0 { 0 } else { self.ranges };
        let omitted = ranges.len() > allowed;
        ranges.truncate(allowed);
        self.files = self.files.saturating_sub(1);
        self.ranges -= ranges.len();
        omitted
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::io::Read;
    use std::iter::repeat_n;

    use futures::executor::block_on;

    use super::PathBuf;
    use super::ResultBudget;
    use super::glob_literal_prefix;
    use super::read_text;

    /// Total ranges reported for files with these hit counts, and whether the limit was reached.
    fn report(hits_per_file: impl IntoIterator<Item = usize>) -> (usize, bool) {
        let mut budget = ResultBudget::new();
        let mut reported = 0;
        for hits in hits_per_file {
            let mut ranges = vec![(); hits];
            let omitted = budget.take(&mut ranges);
            reported += ranges.len();
            if omitted {
                return (reported, true);
            }
        }
        (reported, false)
    }

    #[test]
    fn result_budget_caps_ranges_across_files() {
        assert_eq!(report([10_000]), (10_000, false));
        assert_eq!(report([10_001]), (10_000, true));
        assert_eq!(report([9_999, 2]), (10_000, true));
        assert_eq!(report([10_000, 0]), (10_000, false));
        assert_eq!(report([10_000, 0, 1]), (10_000, true));
    }

    #[test]
    fn result_budget_counts_only_files_with_hits() {
        assert_eq!(report(repeat_n(1, 5_000)), (5_000, false));
        assert_eq!(report(repeat_n(1, 5_001)), (5_000, true));
        assert_eq!(report(repeat_n(0, 6_000).chain(repeat_n(1, 5_000))), (5_000, false));
    }

    #[test]
    fn read_text_decodes_like_a_buffer() {
        let read = |bytes: &[u8]| block_on(read_text(&mut { bytes })).expect("reading bytes can't fail");
        assert_eq!(read(b"a\r\nb").as_deref(), Some("a\nb"));
        assert_eq!(read(b"").as_deref(), Some(""));
        assert_eq!(read(b"%PDF-1.7 needle"), None);
        // Longer than the prefix that tells binary files apart, and than one block.
        let long = "é needle\n".repeat(20_000);
        assert_eq!(read(long.as_bytes()).as_deref(), Some(long.as_str()));
        // Latin-1 past the prefix, and an encoding whose bytes are valid UTF-8.
        let latin1 = [vec![b'a'; 8 * 1024], b"\xe9 needle".to_vec()].concat();
        assert!(read(&latin1).is_some_and(|text| text.ends_with("é needle")));
        assert_eq!(read(b"\x1b$BF|K\\8l\x1b(B").as_deref(), Some("日本語"));
    }

    #[test]
    fn read_text_reports_a_failing_file() {
        struct FailingReader;
        impl Read for FailingReader {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("disk gone"))
            }
        }
        block_on(read_text(&mut FailingReader)).unwrap_err();
    }

    #[test]
    fn glob_literal_prefix_stops_at_first_glob_component() {
        assert_eq!(glob_literal_prefix("src/**/*.rs"), PathBuf::from("src"));
        assert_eq!(glob_literal_prefix("crates/editor/"), PathBuf::from("crates/editor"));
        assert_eq!(glob_literal_prefix("crates/edi*/src"), PathBuf::from("crates"));
        assert_eq!(glob_literal_prefix("crates/{a,b}"), PathBuf::from("crates"));
        assert_eq!(glob_literal_prefix("*.rs"), PathBuf::new());
        assert_eq!(glob_literal_prefix("/abs/path/*.rs"), PathBuf::from("/abs/path"));
        assert_eq!(glob_literal_prefix("a\\*b/c"), PathBuf::from("a*b/c"));
    }
}
