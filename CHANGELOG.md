# Changelog

## 0.9.3

### Fixed

- **The GitHub Action runs on Windows again.** It unpacked the release with `unzip`, which GitHub's current Windows image does not have; it now uses the `tar` that comes with Windows.

### Internal

- **One formatting check before a push.** The Claude Code hook that ran before a push is gone, because hk's pre-push hook checks the formatting whoever pushes.

## 0.9.2

### Fixed

- **Completion no longer lists a name twice, as `&title` above `title`.** Both inserted `title`, because the edit that adds the `&` belongs to the generated Rust.

### Internal

- **Renovate alone updates dependencies.** Dependabot opened the same updates beside it.

## 0.9.1

### Fixed

- **A crate that depends on askamastar alone has its templates analysed.** Only crates that name askama were looked at, so in one whose templates are all `#[view]`s, as `sdo new` writes, `check` passed without reading any and the editor had nothing to say.

## 0.9.0

### Changed

- **The formatter breaks long lines of HTML between elements.** A line past `--max-line-width` or `format.maxLineWidth` (160) is broken beside block elements, between the children of flex and grid boxes and at existing spaces, where the line break does not render; before, only the tags on it were broken. Templates with longer lines need formatting again. `--no-indent-html` and `format.indentHtml: false` turn it off with the indentation.

### Fixed

- **Hover, completion and definitions work again after ten idle minutes.** The server stops its rust-analyzer when nothing has been asked of it for ten minutes, and only a change to a document started it again, so requests in a template came back empty until the file was edited or reopened. A request about a template now starts it, and the errors already shown stay while it loads.

### Internal

- **Git hooks shared from repo-tools.** `hk.pkl` replaces `lefthook.yml` and amends the hooks every Rust repository uses, so a fix to them reaches this one without a pull request. Commits now set unstaged changes aside while formatting, and check staged workflows and scripts with actionlint and shellcheck. Run `mise run setup:hooks` to install them.

## 0.8.0

### Added

- **askamastar's views are templates.** A struct under askamastar's `#[view("page.html")]` gets everything one that derives `Template` does: errors, completion, hover, definitions and renames in its template, and `check` on the command line. Before, its template was taken for one that no struct reads.

### Internal

- **Shared release tasks.** `changelog`, `release` and a new `unreleased` (what is waiting to be released; exit 1 when nothing is) come from radiosilence/repo-tools at a pinned commit, in place of copies that had drifted.
- **Shared tasks from repo-tools' main.** `changelog`, `unreleased`, `release`, `fmt`, `audit` and `setup:hooks` come from radiosilence/repo-tools as a whole directory, so new shared tasks arrive without a change here; a task of the same name here still wins.
- **Pull requests run the checks on Linux and build nothing.** Every platform is built on pushes to main that change the code, and the action is tested on macOS and Windows there.
- **Dependencies are updated.** Every crate moves to its newest compatible release that is at least three days old.
- **Pull requests skip the security audit.** Pull requests run formatting, lint and tests; the security audit runs on `main`.

## 0.7.4

### Internal

- **Cargo dependencies updated.** `cargo update` moves dependencies to their newest releases: `memchr`, `serde_json`, `signal-hook-registry`.

## 0.7.3

### Internal

- **Cargo dependencies updated.** `cargo update` moves the lockfile to the newest compatible releases, including rustls 0.23.48.

## 0.7.2

### Changed

- **mimalloc is the global allocator.** It is faster than musl's allocator under concurrent load and returns freed memory to the system.

## 0.7.1

### Added

- **A GitHub Action.** `uses: radiosilence/askama-analyzer@main` downloads a verified release and runs `fmt --check --annotate`, and optionally `check --annotate`, so a workflow checks templates in one step and shows what it finds on the diff.

### Fixed

- **Positions after non-ASCII text.** Diagnostics, hover, go-to-definition and rename landed too far right on template lines after characters such as `·` or curly quotes, by one byte per extra UTF-8 byte before them; the askama fork now hands proc-macro2 the character offsets it expects.

## 0.7.0

### Added

- **`--annotate`, `completions` and packed arrays.** `check --annotate` and `fmt --check --annotate` print their findings as GitHub Actions annotations, `fmt`'s holding the formatted text, so a workflow shows them on the pull request's diff; `completions SHELL` prints a shell completion script; an array of short simple items is packed onto lines as rustfmt packs it; and a path inside a `templates` directory, such as `templates` itself, is now formatted rather than skipped.

## 0.6.0

### Changed

- **Typed macro parameters, `filter` tags and let chains are laid out.** A `macro` tag's typed parameters go one per line when they do not fit, a `filter` tag's filters are laid out like an expression's, and an `if` condition chained with `&& let` breaks before each `&&`; before, these tags only had their spacing normalised.

## 0.5.0

### Changed

- **Every broken tag has its delimiters on lines of their own.** A tag that starts its line and does not fit on it no longer breaks in place around its delimiters: like a tag broken after other text, its expression goes one level in from the line's indentation and its closing delimiter returns to that indentation.

## 0.4.0

### Fixed

- **The formatter writes `Vec<u8> = v` and keeps a start tag whole before dense content.** A typed `let` written `Vec<u8>= v` came out as `Vec<u8 >= v`, which reads as a comparison, and a start tag that begins a long line was split onto attribute lines even when the content after its `>` stayed as long as before.

## 0.3.0

### Added

- **The formatter lays out long expressions and indents HTML.** Expressions inside tags are broken over lines as rustfmt breaks Rust, to `--max-width` or `format.maxWidth` (100); a line still too long breaks inside the tags that run past the width, and in HTML between a start tag's attributes; and HTML templates are re-indented by nesting depth, by the file's `.editorconfig`, unless `--no-indent-html` or `format.indentHtml: false` says not to. Only whitespace that HTML does not render changes, except in a macro or include another file renders inside `<pre>`.

### Fixed

- **Renames reach templates, and a rename that cannot work says why.** Renaming a field from a template now renames its uses in templates as well as in Rust, and a name rust-analyzer will not rename, such as one from a dependency, is refused with its reason instead of opening a rename that does nothing. Errors on a field now sit on its name rather than the whole access.

## 0.2.1

### Fixed

- **askama's vendored test suite is complete again.** Three of its `.gitignore` files were left out when the server moved from zed-askama, which failed the suite's check.
- **Hover, definition and rename work on every segment of a path.** On `Button` or `primary` in `kit::Button::primary(…)` they found nothing, because rust-analyzer was asked about the `::` before the segment rather than the segment itself.

## 0.2.0

### Added

- **Completion offers loop variables, tags, filters and template paths, and go to definition follows includes, macros and blocks.** Completion of a bare name offered only the template struct's fields; it now offers the loop variables and `let` bindings in scope too, tag keywords with the closing tag of the innermost open block first, askama's built-in filters after a pipe, and template files inside `extends`, `include` and `import`. Go to definition takes a path to its file, a `call` to its macro and an overriding block to the parent's. Zed shows rust-analyzer loading as progress, and a Claude Code plugin gives Claude Code's LSP tool the same analysis.

### Changed

- **askama-analyzer is released from its own repository.** Releases, the Claude Code plugin and `cargo install --git` now come from radiosilence/askama-analyzer, so the server ships on its own schedule and any LSP client can use it; the tree-sitter grammar and the Zed extension stay in radiosilence/zed-askama.

### Internal

- **askama's generator is built from the radiosilence/askama fork.** The tooling change is one commit on askama's release tag instead of a vendored copy and a patch file, so it reads as an ordinary diff and a new askama release is a merge.

## 0.1.0

### Added

- **Askama templates get completion, navigation and errors in Zed.** Askama turns a template into Rust inside a derive macro, so rust-analyzer could only report a broken template as an error on the struct. The new Zed extension highlights templates with a grammar of its own and runs `askama-analyzer`, which feeds askama's generated code to the user's own rust-analyzer, as Zed's `lsp.rust-analyzer` settings configure it, and maps completion, hover, definitions, references, renames and errors back to the template. The extension downloads askama-analyzer from this repository's releases and keeps it current, unless `lsp.askama-analyzer.binary` names one.
- **Templates can be formatted.** `askama-analyzer fmt` (and formatting in the editor) gives tags one space inside their delimiters and Rust-style spacing in expressions, filters, patterns and arguments, leaving text outside tags, raw blocks, comments' text and line breaks inside tags as written; it refuses any change that would alter what askama parses, and `--check` lists unformatted templates for CI.
