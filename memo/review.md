# Review of 81a7131 · Treat all text as UTF-8

Keep the single UTF-8 read path and explicit conversion. I'd take the same
idea one step further. **Decide whether text is safe to write when decoding
the bytes. Keep that decision with the text wherever it can be reused.**
The editor already does this on open. Git throws the answer away, and undo
can separate it from the text.

## Fix first

### 1. Keep lossy diff bases out of hunk writes

[Git decoding](../crates/project/src/git_store.rs#L173) drops
`DecodedText::is_lossy`. [The index writer](../crates/project/src/git_store.rs#L2427)
then looks for U+FFFD in the result and rereads the index and file. It
misses a third source, HEAD.

Commit `b"caf\xE9\n"`, replace it with `b"cafe\n"` and stage the file.
Now unstage that hunk. [Unstage](../crates/buffer_diff/src/buffer_diff.rs#L727)
copies `caf�` from decoded HEAD. The index and file are both valid UTF-8,
so the check passes and writes `EF BF BD` in place of HEAD's `E9`.
[Restore](../crates/editor/src/git.rs#L426) can copy the same text straight
into a writable buffer.

Keep the loss flag on each [diff base](../crates/project/src/git_store/diff_base_load.rs#L40),
including when deciding whether HEAD and index are equal. Disable hunk
writes that use a lossy source before applying optimistic edits. Keep the
diff visible and offer whole-file Git operations. This gives up some safe
partial edits but removes the character scan, extra Git process and disk
reread. Test the example above and a file containing a genuine UTF-8 U+FFFD.

There's also a deletion here independent of the fix. The [only caller](../crates/project/src/git_store/diffs.rs#L206)
of `compute_uncommitted_index_edits` passes `stage = false`. Staging already
has its own path. Rename this function for unstage and remove the `stage`
and `file_exists` arguments and the unreachable staging branches.

### 2. Make a guessed conversion safe to inspect

[Conversion](../crates/language/src/buffer.rs#L622) clears the lock and
edits the original buffer. If the guess changes the text, switching apps
to check it can already overwrite the original. [Autosave](../spec/configuration.md#L54)
runs on focus loss, window deactivation and close. Reload can no longer
recover the bytes as [the conversion spec](../spec/model.md#L116) promises.

I'd open the result in an [untitled buffer](../crates/editor/src/workspace_actions.rs#L84)
and call the action **Open UTF-8 Copy**. The original stays locked, the
user picks the destination, and conversion needs no diff, version check
or undo exception. The trade-off is an extra Save As step. If in-place
conversion matters, require an explicit first save and prompt on close.
Test switching windows and closing before accepting the conversion.

Also fix [UTF-16 conversion](../crates/file_content/src/file_content.rs#L95).
`FF FE 61 00 62` produces just `a`. The final byte silently disappears.
Show a trailing U+FFFD for an incomplete unit or report a conversion error.

### 3. Keep lossy text out of undo history

Open a file with bytes `61 FF`, replace it externally with
`ab`, let it reload, then Undo. [Reload](../crates/language/src/buffer.rs#L596)
clears the loss flag and [keeps the transaction](../crates/project/src/project.rs#L1420).
Undo restores `a�` while the buffer stays writable. Conversion already
takes care to avoid exactly this.

Skip history for reloads crossing the lossy boundary in either direction.
Forget only the transaction returned by `apply_diff` and return no project
transaction. Test an empty diff too. Replacing invalid bytes with a literal
UTF-8 U+FFFD can change writability without changing the displayed text.

## Smaller cuts

- **Classify once, before decoding.** [Search](../crates/project/src/project_search.rs#L625)
  checks the prefix, then `decode_text` checks it again. Git checks for NUL
  in both raw and decoded data on the commit path. Neither consistently
  excludes recognized UTF-16. `FF FE 41 42 43 44` matches `ABCD` in search
  and passes both Git binary checks. Use the prefix verdict directly.
  Open recognized UTF-16 read-only, skip it in project search (including
  [open buffers](../crates/project/src/project_search.rs#L127)), and treat
  it as binary in Git. Keep Latin-1 ASCII hits. Git's 8,000-byte NUL check
  belongs on the raw bytes. Drop the redundant [blame check](../crates/project/src/git_store.rs#L2794).
- **Read directly into one buffer.** [Worktree loading](../crates/worktree/src/worktree.rs#L4768)
  copies the prefix into `pending`, then reads up to another full MiB into
  `buf` and copies it across. Fill only the remaining space in `pending`
  with a bounded read, keeping the incomplete suffix for the next fill.
  This also fixes the [boundary test](../crates/worktree/src/worktree.rs#L4961).
  All six inputs fit in the current first fill of 1 KiB plus 1 MiB.
  Assert that at least one byte remains for the next read in each split case.
- **Move reload decoding off the UI thread.** [Reload](../crates/language/src/buffer.rs#L594)
  awaits the read, decodes the whole file on the foreground task, then
  sends the diff to the background. Decode and normalize in the same
  background task as the diff. Reuse the owned string to avoid the
  [second full copy](../crates/language/src/buffer.rs#L962).
- **Dispatch one terminal character directly.** [VTE](../crates/vte/src/lib.rs#L578)
  extracts a `char`, encodes it back to UTF-8, then iterates its characters.
  Share the existing print/execute match in a function taking a `char`.
  Keep the split-point test, especially the C1 control case.

## Verification

All 70 VTE tests passed in an isolated Cargo workspace. A standalone Rust
probe using the commit's decoder and first-read logic confirmed the UTF-16
examples and the six unsplit inputs. I traced the Git, undo and autosave
paths in source. I couldn't run the macOS editor or Foundation on Linux.
