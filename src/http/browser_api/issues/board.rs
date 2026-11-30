use std::sync::Arc;

use axum::{
    Router,
    extract::{Path, Query, Request, State, rejection::PathRejection},
    response::Response,
    routing::get,
};
use chrono::Utc;
use serde::Serialize;

use super::{
    BrowserState, ListedIssue, authenticated_token, canonical_uuid, malformed_query, no_store,
    read_error,
};
use crate::{
    http::error::ApiError,
    issues::{BoardCursor, BoardOptions},
};

pub(super) fn routes() -> Router<Arc<BrowserState>> {
    Router::new().route("/api/v1/projects/{project_id}/board/{status_id}", get(read))
}

#[derive(Serialize)]
struct Card {
    #[serde(flatten)]
    summary: ListedIssue,
    rank: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    labels: Vec<(String, String)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    additional_labels: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    custom_fields: Vec<(String, String)>,
}

#[derive(Serialize)]
struct ColumnPage {
    data: Vec<Card>,
    total_count: String,
    has_more: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_cursor: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BoardQuery {
    page_size: Option<u16>,
    cursor: Option<String>,
    label_id: Option<uuid::Uuid>,
}

async fn read(
    State(state): State<Arc<BrowserState>>,
    path: Result<Path<(String, String)>, PathRejection>,
    request: Request,
) -> Result<Response, ApiError> {
    let (request, _) = request.into_parts();
    let token = authenticated_token(&state, &request).await?;
    let Path((project_id, status_id)) =
        path.map_err(|_| ApiError::invalid_field("path", "Use canonical UUID selectors"))?;
    for (field, id) in [("project_id", &project_id), ("status_id", &status_id)] {
        if !canonical_uuid(id) {
            return Err(ApiError::invalid_field(field, "Use a canonical UUID"));
        }
    }
    let query = Query::<BoardQuery>::try_from_uri(&request.uri)
        .map_err(|_| malformed_query())?
        .0;
    let cursor = query
        .cursor
        .as_deref()
        .map(BoardCursor::decode)
        .transpose()
        .map_err(|error| read_error(error.into()))?;
    let mut page = state
        .issues
        .read_board_column(
            &token,
            &project_id,
            &status_id,
            BoardOptions {
                label_id: query.label_id.map(|id| id.to_string()).as_deref(),
                after: cursor.as_ref(),
                page_size: query.page_size.unwrap_or(20),
            },
            Utc::now(),
        )
        .await
        .map_err(read_error)?;
    let mut data = Vec::with_capacity(page.items.len());
    for issue in page.items {
        let rank = issue.rank.to_string();
        let custom_fields = page.fields.remove(&issue.id).unwrap_or_default();
        let mut labels = page.labels.remove(&issue.id).unwrap_or_default();
        let additional_labels = labels.len().checked_sub(3).filter(|n| *n > 0);
        labels.truncate(3);
        data.push(Card {
            summary: ListedIssue::try_from(issue).map_err(|error| read_error(error.into()))?,
            rank,
            labels,
            additional_labels,
            custom_fields,
        });
    }
    Ok(no_store(ColumnPage {
        data,
        total_count: page.total_count.to_string(),
        has_more: page.next_cursor.is_some(),
        next_cursor: page.next_cursor.map(|cursor| cursor.encode()),
    }))
}
