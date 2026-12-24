# askama-analyzer

A language server for [askama](https://askama.rs) templates: completion, hover, go to definition, references, renames, errors and formatting inside templates, from the rust-analyzer you already run.

Powers [zed-askama](https://github.com/radiosilence/zed-askama) a Zed extension.

## Why

I've spent quite a while now playing with non-react stacks out of boredom and curiosity, the one that's stuck for me has been axum/askama/datastar, and I'm working on building up the ecosystem around these things. With a lot of templating alternatives to react, you miss out on the incredible type-safety TSX gives you, and those ergonomics are important to both manual and AI-assisted coding. The stack is pleasant to use, blindingly fast and low-resource-using, solid, and SSR by default.

However, being able to drop into templates and edit them kinda sucked as you're effectively blind.

No more! With this and the zed extension, you now have full LSP support for symbols, clicking through to stuff, renaming, formatting, and type/error checking using rust-analyzer.

Askama compiles a template into Rust inside `#[derive(Template)]`. rust-analyzer analyses that expansion but cannot map it back to the template, so a broken template shows up as one error on the struct, and the template itself gets no completion or navigation. Existing editor support either highlights only, or approximates askama's code generation by hand and misses whatever the approximation does not cover.

`askama-analyzer` runs askama's own code generator, keeps the template position of every token it generates, and asks rust-analyzer about the result. Answers come back in template positions, and they are the compiler's answers, because the code is the compiler's code.

### Ecosystem

Some projects I've made for the afformentioned stack:

- [askama-analyzer](https://github.com/radiosilence/askama-analyzer): Language server for askama templates.
- [askama-datastar](https://github.com/radiosilence/askama-datastar): Helpers for using Askama with datastar nicely.
- [askama-gettext](https://github.com/radiosilence/askama-gettext): Helpers for doing i18 nicely using standardised gettext (po, pot, etc) files.
- [zed-askama](https://github.com/radiosilence/zed-askama): Zed extension to support the LSP with all the bells and whistles.
- [koan-kit-web](https://github.com/radiosilence/koan/tree/main/koan-kit-web): An example component library based on Askama and datastar.

## Installing

Each [release](https://github.com/radiosilence/askama-analyzer/releases) has archives for macOS (signed and notarised), Linux (static) and Windows, on x86_64 and arm64.

Using mise:

```sh
mise use -g github:radiosilence/askama-analyzer@latest
```

Or build it:

```sh
cargo install --locked --git https://github.com/radiosilence/askama-analyzer askama-analyzer
```

It needs `rust-analyzer`, from the client's initialization options or the `PATH`.

## Editors

- **Zed:** the [Askama extension](https://github.com/radiosilence/zed-askama) downloads the server and passes it your rust-analyzer settings.
- **Claude Code:** `editors/claude-code` gives Claude Code's LSP tool the server. After each edit to a template, Claude sees askama's and rust-analyzer's errors in it, and it can ask for definitions, references and types there. With `askama-analyzer` and `rust-analyzer` on the `PATH` of the shell that starts `claude`:

  ```
  /plugin install askama --marketplace radiosilence/askama-analyzer
  ```

  The plugin attaches to `.html`, `.htm`, `.txt` and `.md` files as well as `.askama`, since that is how templates are named; in a file no template struct reads, the server does nothing. It leaves `.rs` files to rust-analyzer.

- **Anything else** that speaks LSP: run `askama-analyzer` on stdio for template files. rust-analyzer's path, arguments, environment and settings can be passed as `initializationOptions.rustAnalyzer` (`path`, `args`, `env`, `initializationOptions`, `settings`), and the formatter's settings as `initializationOptions.format`: `maxWidth` (100 by default), `maxLineWidth` (160 by default) and `indentHtml` (`true` by default; `false` leaves HTML templates' indentation and line breaks outside tags as written).

## On the command line

- `askama-analyzer check [--rust-analyzer PATH] [--annotate] [PATH]` prints every template error in a Cargo workspace and exits 1 if there are any. askama's own errors need nothing else; given a rust-analyzer, it also reports the type errors rust-analyzer finds in the generated code, as an editor shows them.
- `askama-analyzer fmt [--check [--annotate]] [--max-width N] [--max-line-width N] [--no-indent-html] [PATH...]` formats templates, the files given or every file in or under a `templates` directory. Expressions inside tags are laid out as rustfmt lays out Rust, broken over lines when they pass `--max-width` (100). A line still too long breaks inside the tags that run past the width: an askama tag too long for a line of its own puts its contents on lines of their own, and in HTML templates a start tag that begins its line puts one attribute per line. HTML templates also have lines longer than `--max-line-width` (160) broken between elements, as below. A dense line with nowhere to break stays long. Whitespace inside a tag is never rendered. Other templates' text is never touched, since askama renders it byte for byte. Arrays of short simple items are packed onto lines, as rustfmt packs them.
- `--annotate` prints `check`'s errors, and each run of lines `fmt --check` would change, as GitHub Actions annotations, so a workflow shows them on the pull request's diff; `fmt`'s hold the formatted text.
- `askama-analyzer completions SHELL` prints a completion script for bash, zsh, fish, elvish or PowerShell.

### HTML indentation

HTML templates (`.html`, `.htm`, also with askama's `.askama`, `.j2`, `.jinja`, `.jinja2` or `.rinja` suffix) are re-indented by the nesting of elements and block tags. One level is what the file's `.editorconfig` says (`indent_style`, `indent_size`, `tab_width`), or 2 spaces when it says nothing; `fmt` and the editor both read it, so a file the editor formatted passes `fmt --check`.

A line longer than `--max-line-width` or `format.maxLineWidth` (160) is broken between elements, only where the line break does not render: beside block elements, between the children of flex and grid boxes, and at spaces already there. Displays are read from element names and Tailwind's utilities in `class`; one that varies by breakpoint, or comes from an expression, counts as inline, and so does an element that may be hidden or out of the flow. Elements and expressions that touch in a line of text stay touching, and an empty element stays empty.

Otherwise only the amount of whitespace starting each line changes, which HTML renders the same whatever its amount. `<pre>`, `<textarea>`, `<script>`, `<style>`, `raw` blocks, and the bodies of `filter` and block `let` tags are left as written, as are the blocks a parent template renders inside one of those elements (or every block, when the parent cannot be read). What a file cannot see is the one way the output can change: a macro or an included template rendered inside another file's `<pre>`, or an element whose `white-space` or `display` a stylesheet changes under a class of its own, or an expression adds one that does. Where that matters, turn both off with `--no-indent-html` or `format.indentHtml: false`.

## In GitHub Actions

The repository is an action that downloads a release, checks it against the release's `SHA256SUMS`, caches it, and runs `fmt --check --annotate` (and, when asked, `check --annotate`), so unformatted runs of lines and template errors appear on the pull request's diff:

```yaml
- uses: radiosilence/askama-analyzer@main # !! for supply-chain security, pin this to a specific hash for a tag and update regularly
  with:
    paths: . # what `fmt` checks
    check: false # also run `check` over the Cargo workspace at `workspace`; needs a Rust toolchain
```

`@main` runs the action as it stands; a release tag (`@v0.7.0`) pins the action but not the binary, which `version` picks: `latest` by default, so CI runs what editors download, or a release such as `0.7.0` to pin it too. It needs `bash`, `curl` and `tar` (`unzip` on Windows), which GitHub's runners have; it needs no token, since releases are public. `rust-analyzer` gives `check` a rust-analyzer binary for type errors in the generated code. The step fails when either command finds something; the workflow's `continue-on-error` makes it advisory. It needs a release of 0.7.0 or later, the first with `--annotate`.

## askamastar

A struct under [askamastar](https://github.com/radiosilence/askamastar)'s `#[view("page.html")]` is a template item like one that derives `Template`, with nothing to configure and no need for the crate to depend on askama itself: the server reads the attribute as the `#[template]` it expands to.

## How it is put together

| Path                                                                                    | What                                                                                                                                     |
| --------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/askama-analyzer`                                                                | The language server, `check` and `fmt`                                                                                                   |
| `crates/askama-analyzer-codegen`                                                        | askama's generator run on one template item, with a map from every generated token to its template range                                 |
| `editors/claude-code`                                                                   | The Claude Code plugin                                                                                                                   |
| [radiosilence/askama](https://github.com/radiosilence/askama/compare/v0.16.1...tooling) | askama with a small `tooling` feature for long-running use, described in [ARCHITECTURE.md](ARCHITECTURE.md), which the crates build from |
| `vendor/askama-testing`                                                                 | askama's own test suite at the pinned release, which the generator and the formatter are tested against                                  |
| `docs/releasing.md`                                                                     | How a release goes and the secrets it needs                                                                                              |

## Licence

MIT, in [LICENSE](LICENSE). `vendor/askama-testing` is askama's code under its own MIT or Apache-2.0 licence, kept beside it.
