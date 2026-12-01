//! Post and rejected-evaluation commands (`post_*`, `source_purge_content`,
//! `evaluation_list_rejected`).

use dealsonar_core::dto::{
    ManualPurgeResult, Post, PostBrowsePage, PostBrowseQuery, PostDetailView, RejectedEvaluation,
    SourcePostCursor, SourcePostPage,
};
use tauri::State;

use super::CommandError;
use crate::state::DesktopState;

#[tauri::command(rename_all = "snake_case")]
pub async fn post_get(state: State<'_, DesktopState>, id: String) -> Result<Post, CommandError> {
    Ok(state.core().post_get(&id)?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn post_list_by_source(
    state: State<'_, DesktopState>,
    source_id: String,
    before: Option<SourcePostCursor>,
) -> Result<SourcePostPage, CommandError> {
    Ok(state
        .core()
        .post_list_by_source(&source_id, before.as_ref())?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn post_search(
    state: State<'_, DesktopState>,
    query: String,
    source_id: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<Post>, CommandError> {
    Ok(state
        .core()
        .post_search(&query, source_id.as_deref(), limit.unwrap_or(30))?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn post_browse(
    state: State<'_, DesktopState>,
    query: PostBrowseQuery,
) -> Result<PostBrowsePage, CommandError> {
    Ok(state.core().post_browse(query)?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn post_detail(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<PostDetailView, CommandError> {
    Ok(state.core().post_detail(&id)?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn post_purge_content(
    state: State<'_, DesktopState>,
    post_ids: Vec<String>,
) -> Result<ManualPurgeResult, CommandError> {
    Ok(state.core().post_purge_content(post_ids)?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn source_purge_content(
    state: State<'_, DesktopState>,
    source_id: String,
) -> Result<ManualPurgeResult, CommandError> {
    Ok(state.core().source_purge_content(&source_id)?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn evaluation_list_rejected(
    state: State<'_, DesktopState>,
    radar_id: String,
    limit: Option<usize>,
) -> Result<Vec<RejectedEvaluation>, CommandError> {
    Ok(state
        .core()
        .evaluation_list_rejected(&radar_id, limit.unwrap_or(30))?)
}
