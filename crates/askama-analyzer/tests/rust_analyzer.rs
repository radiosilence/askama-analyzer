//! The analyser against the `shop` fixture crate with a real rust-analyzer, as the editor runs
//! it: errors, hover, definitions, references and completion, each in template positions.
//!
//! rust-analyzer's path comes from `ASKAMA_ANALYZER_RUST_ANALYZER`; without it every test says
//! it skipped. Run them with
//! `ASKAMA_ANALYZER_RUST_ANALYZER="$(rustup which rust-analyzer)" cargo test -p askama-analyzer --test rust_analyzer`.

use std::iter;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use askama_analyzer::check;
use askama_analyzer::features::{self, Query};
use askama_analyzer::ra::{Config, IDLE};
use askama_analyzer::text::{Encoding, Lines};
use askama_analyzer::workspace::Workspace;
use lsp_types::{
    CompletionParams, CompletionResponse, GotoDefinitionParams, GotoDefinitionResponse,
    HoverContents, HoverParams, Position, RenameParams, TextDocumentIdentifier,
    TextDocumentPositionParams, Url, WorkspaceEdit,
};
use tokio::sync::oneshot;

fn rust_analyzer() -> Option<PathBuf> {
    let path = std::env::var_os("ASKAMA_ANALYZER_RUST_ANALYZER").map(PathBuf::from);
    if path.is_none() {
        eprintln!("skipped: set ASKAMA_ANALYZER_RUST_ANALYZER to a rust-analyzer binary");
    }
    path
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/shop")
}

async fn shop(rust_analyzer: PathBuf) -> Workspace {
    check::analyse(&fixture(), Some(rust_analyzer), Encoding::Utf8)
        .await
        .expect("the fixture loads and rust-analyzer checks it")
}

/// The position just after `needle`'s first occurrence in a template, plus `into` bytes.
fn after(template: &Path, needle: &str, into: usize) -> (Url, Position) {
    let text = std::fs::read_to_string(template).expect("the fixture template exists");
    let at = text.find(needle).expect("the fixture holds the needle") + needle.len() + into;
    let uri = Url::from_file_path(template).expect("the fixture path is absolute");
    (uri, Lines::new(&text, Encoding::Utf8).position(at))
}

#[tokio::test]
async fn a_field_the_struct_does_not_have_is_an_error_on_its_name_in_the_template() {
    let Some(rust_analyzer) = rust_analyzer() else {
        return;
    };
    let workspace = shop(rust_analyzer).await;
    let problems = workspace.problems();
    let broken = fixture().join("templates/broken.html");
    let text = std::fs::read_to_string(&broken).expect("broken.html exists");
    let list = problems
        .get(&broken)
        .unwrap_or_else(|| panic!("broken.html has no problem; all problems: {problems:?}"));
    assert!(
        list.iter()
            .any(|problem| text[problem.range.clone()] == *"nme"),
        "no error is on `nme` itself: {list:?}"
    );
    assert!(
        !problems.contains_key(&fixture().join("templates/shop.html")),
        "shop.html renders cleanly but has problems: {problems:?}"
    );
}

#[tokio::test]
async fn hover_on_a_field_shows_its_documentation() {
    let Some(rust_analyzer) = rust_analyzer() else {
        return;
    };
    let mut workspaces = vec![shop(rust_analyzer).await];
    let (uri, position) = after(&fixture().join("templates/shop.html"), "product.", 1);
    let (reply, answer) = oneshot::channel();
    features::answer(
        &mut workspaces,
        Query::Hover(
            HoverParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri },
                    position,
                },
                work_done_progress_params: Default::default(),
            },
            reply,
        ),
    )
    .await;
    let hover = answer
        .await
        .expect("the lane answers")
        .expect("the lane does not refuse")
        .expect("hover has an answer");
    let shown = match hover.contents {
        HoverContents::Markup(markup) => markup.value,
        other => format!("{other:?}"),
    };
    assert!(
        shown.contains("What the product is called"),
        "the hover does not show the field's docs: {shown}"
    );
}

/// The hover text at the position just after `needle` in shop.html, plus `into` bytes.
async fn hover_at(workspaces: &mut [Workspace], needle: &str, into: usize) -> Option<String> {
    let (uri, position) = after(&fixture().join("templates/shop.html"), needle, into);
    let (reply, answer) = oneshot::channel();
    features::answer(
        workspaces,
        Query::Hover(
            HoverParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri },
                    position,
                },
                work_done_progress_params: Default::default(),
            },
            reply,
        ),
    )
    .await;
    answer
        .await
        .expect("the lane answers")
        .expect("the lane does not refuse")
        .map(|hover| match hover.contents {
            HoverContents::Markup(markup) => markup.value,
            other => format!("{other:?}"),
        })
}

#[tokio::test]
async fn hover_on_each_segment_of_a_called_path_shows_that_item() {
    let Some(rust_analyzer) = rust_analyzer() else {
        return;
    };
    let mut workspaces = vec![shop(rust_analyzer).await];
    let button = hover_at(&mut workspaces, "kit::", 1).await;
    assert!(
        button
            .as_deref()
            .is_some_and(|shown| shown.contains("A button in the shop's style")),
        "hover on `Button` does not show the struct: {button:?}"
    );
    let primary = hover_at(&mut workspaces, "Button::", 1).await;
    assert!(
        primary
            .as_deref()
            .is_some_and(|shown| shown.contains("The main call to action")),
        "hover on `primary` does not show the function: {primary:?}"
    );
}

#[tokio::test]
async fn going_to_a_fields_definition_lands_on_the_field_in_rust() {
    let Some(rust_analyzer) = rust_analyzer() else {
        return;
    };
    let mut workspaces = vec![shop(rust_analyzer).await];
    let (uri, position) = after(&fixture().join("templates/shop.html"), "product.", 1);
    let (reply, answer) = oneshot::channel();
    features::answer(
        &mut workspaces,
        Query::Definition(
            GotoDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri },
                    position,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            reply,
        ),
    )
    .await;
    let Some(GotoDefinitionResponse::Array(locations)) = answer
        .await
        .expect("the lane answers")
        .expect("the lane does not refuse")
    else {
        panic!("no definition");
    };
    let lib = fixture().join("src/lib.rs");
    let text = std::fs::read_to_string(&lib).expect("lib.rs exists");
    let lines = Lines::new(&text, Encoding::Utf8);
    assert!(
        locations.iter().any(|location| {
            location.uri.to_file_path().ok().as_deref() == Some(lib.as_path())
                && lines
                    .offset(location.range.start)
                    .is_some_and(|start| text[start..].starts_with("name"))
        }),
        "no definition lands on `name` in lib.rs: {locations:?}"
    );
}

#[tokio::test]
async fn completing_after_a_dot_offers_the_fields_and_methods_of_the_loop_variable() {
    let Some(rust_analyzer) = rust_analyzer() else {
        return;
    };
    let mut workspaces = vec![shop(rust_analyzer).await];
    let (uri, position) = after(&fixture().join("templates/shop.html"), "{{ product.", 0);
    let (reply, answer) = oneshot::channel();
    features::answer(
        &mut workspaces,
        Query::Completion(
            CompletionParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri },
                    position,
                },
                context: None,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            reply,
        ),
    )
    .await;
    let labels: Vec<String> = match answer
        .await
        .expect("the lane answers")
        .expect("the lane does not refuse")
    {
        Some(CompletionResponse::List(list)) => {
            list.items.into_iter().map(|item| item.label).collect()
        }
        Some(CompletionResponse::Array(items)) => {
            items.into_iter().map(|item| item.label).collect()
        }
        None => Vec::new(),
    };
    for wanted in ["name", "price_pence"] {
        assert!(
            labels.iter().any(|label| label == wanted),
            "`{wanted}` is not offered: {labels:?}"
        );
    }
    assert!(
        labels.iter().any(|label| label.starts_with("price(")),
        "the method `price` is not offered: {labels:?}"
    );
    assert!(
        !labels.iter().any(|label| label.starts_with(['&', '*'])),
        "a reference that would be inserted without its `&` is offered: {labels:?}"
    );
}

#[tokio::test]
async fn completing_a_bare_name_offers_the_loop_variable_in_scope() {
    let Some(rust_analyzer) = rust_analyzer() else {
        return;
    };
    let mut workspaces = vec![shop(rust_analyzer).await];
    // Inside the loop, on the `p` of `product.name`: a bare name being typed.
    let (uri, position) = after(&fixture().join("templates/shop.html"), "<li>{{ p", 0);
    let (reply, answer) = oneshot::channel();
    features::answer(
        &mut workspaces,
        Query::Completion(
            CompletionParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri },
                    position,
                },
                context: None,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            reply,
        ),
    )
    .await;
    let labels: Vec<String> = match answer
        .await
        .expect("the lane answers")
        .expect("the lane does not refuse")
    {
        Some(CompletionResponse::List(list)) => {
            list.items.into_iter().map(|item| item.label).collect()
        }
        Some(CompletionResponse::Array(items)) => {
            items.into_iter().map(|item| item.label).collect()
        }
        None => Vec::new(),
    };
    assert!(
        labels.iter().any(|label| label == "product"),
        "the loop variable `product` is not offered: {labels:?}"
    );
}

/// The rename edit for the name just after `needle` in shop.html, plus `into` bytes.
async fn rename_at(
    workspaces: &mut [Workspace],
    needle: &str,
    into: usize,
    new_name: &str,
) -> Result<Option<WorkspaceEdit>, String> {
    let (uri, position) = after(&fixture().join("templates/shop.html"), needle, into);
    let (reply, answer) = oneshot::channel();
    features::answer(
        workspaces,
        Query::Rename(
            RenameParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri },
                    position,
                },
                new_name: new_name.to_owned(),
                work_done_progress_params: Default::default(),
            },
            reply,
        ),
    )
    .await;
    answer.await.expect("the lane answers")
}

#[tokio::test]
async fn renaming_a_method_from_a_dependency_is_refused_with_a_reason() {
    let Some(rust_analyzer) = rust_analyzer() else {
        return;
    };
    let mut workspaces = vec![shop(rust_analyzer).await];
    let (uri, position) = after(&fixture().join("templates/shop.html"), "title.", 1);
    let (reply, answer) = oneshot::channel();
    features::answer(
        &mut workspaces,
        Query::PrepareRename(
            TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri },
                position,
            },
            reply,
        ),
    )
    .await;
    let refusal = answer
        .await
        .expect("the lane answers")
        .expect_err("`String::len` is std's and cannot be renamed");
    assert!(!refusal.is_empty(), "the refusal says why: {refusal:?}");
}

/// The files an edit changes, and the text each of its edits replaces.
fn replaced(edit: &WorkspaceEdit) -> Vec<(PathBuf, String)> {
    let mut found = Vec::new();
    for (uri, edits) in edit.changes.iter().flatten() {
        let path = uri.to_file_path().expect("edits are in files");
        let text = std::fs::read_to_string(&path).expect("the edited file exists");
        let lines = Lines::new(&text, Encoding::Utf8);
        for edit in edits {
            let start = lines
                .offset(edit.range.start)
                .expect("the edit starts in the file");
            let end = lines
                .offset(edit.range.end)
                .expect("the edit ends in the file");
            found.push((path.clone(), text[start..end].to_owned()));
        }
    }
    found
}

#[tokio::test]
async fn renaming_a_field_in_a_template_renames_it_in_rust_and_the_template() {
    let Some(rust_analyzer) = rust_analyzer() else {
        return;
    };
    let mut workspaces = vec![shop(rust_analyzer).await];
    let edit = rename_at(&mut workspaces, "product.", 1, "title")
        .await
        .expect("the rename is not refused")
        .expect("the rename has an edit");
    let replaced = replaced(&edit);
    let lib = fixture().join("src/lib.rs");
    let shop = fixture().join("templates/shop.html");
    assert!(
        replaced.contains(&(lib, "name".to_owned())),
        "the field is not renamed in lib.rs: {replaced:?}"
    );
    assert!(
        replaced.contains(&(shop, "name".to_owned())),
        "the use is not renamed in shop.html: {replaced:?}"
    );
}

#[tokio::test]
async fn renaming_a_segment_of_a_called_path_renames_that_item() {
    let Some(rust_analyzer) = rust_analyzer() else {
        return;
    };
    let mut workspaces = vec![shop(rust_analyzer).await];
    let edit = rename_at(&mut workspaces, "Button::", 1, "main")
        .await
        .expect("the rename is not refused")
        .expect("the rename has an edit");
    let replaced = replaced(&edit);
    let lib = fixture().join("src/lib.rs");
    let shop = fixture().join("templates/shop.html");
    assert!(
        replaced.contains(&(lib, "primary".to_owned())),
        "the function is not renamed in lib.rs: {replaced:?}"
    );
    assert!(
        replaced.contains(&(shop, "primary".to_owned())),
        "the call is not renamed in shop.html: {replaced:?}"
    );
}

#[tokio::test]
async fn a_rust_analyzer_stopped_while_idle_is_wanted_again_and_answers_once_restarted() {
    let Some(rust_analyzer) = rust_analyzer() else {
        return;
    };
    let config = Config {
        path: Some(rust_analyzer.clone()),
        ..Config::default()
    };
    let template = fixture().join("templates/shop.html");
    let mut workspaces = vec![shop(rust_analyzer).await];
    assert!(
        !workspaces[0].wants_start(&config, iter::once(template.as_path())),
        "a running rust-analyzer is started twice"
    );

    let problems = workspaces[0].problems();
    let broken = fixture().join("templates/broken.html");
    assert!(problems.contains_key(&broken), "broken.html has no problem");
    workspaces[0].stop_if_idle(tokio::time::Instant::now() + IDLE);
    assert_eq!(hover_at(&mut workspaces, "kit::", 1).await, None);
    assert!(
        workspaces[0].wants_start(&config, iter::once(template.as_path())),
        "a request about a template does not wake rust-analyzer"
    );

    let failure = workspaces[0].start(&config, &Arc::default()).await;
    assert_eq!(failure, None);
    workspaces[0].sync();
    assert_eq!(
        workspaces[0].problems(),
        problems,
        "the errors shown change while rust-analyzer loads again"
    );
    let renamed = rename_at(&mut workspaces, "product.", 1, "title").await;
    assert!(
        renamed.is_err()
            || workspaces[0]
                .session()
                .is_some_and(|session| session.is_ready()),
        "a name is renamed before rust-analyzer has loaded"
    );
    let mut shown = None;
    for _ in 0..20 {
        shown = hover_at(&mut workspaces, "kit::", 1).await;
        if shown.is_some() {
            break;
        }
    }
    assert!(
        shown.is_some_and(|shown| shown.contains("A button in the shop's style")),
        "hover does not answer after the restart"
    );

    let session = workspaces[0].session().expect("rust-analyzer runs");
    assert!(session.ready(Duration::from_secs(60)).await);
    workspaces[0].pull_stale().await;
    assert_eq!(workspaces[0].problems(), problems);

    workspaces[0].stop_if_idle(tokio::time::Instant::now() + IDLE);
    workspaces[0].forget_kept();
    assert!(
        !workspaces[0].problems().contains_key(&broken),
        "an error outlives the change that may have fixed it"
    );
}
