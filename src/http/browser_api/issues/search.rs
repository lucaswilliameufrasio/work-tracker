use std::sync::Arc;

use axum::{
    Router,
    extract::{Path, Query, Request, State, rejection::PathRejection},
    response::Response,
    routing::get,
};
use chrono::Utc;
use serde::Deserialize;

use super::{
    BrowserState, ListedIssue, Page, authenticated_token, canonical_uuid, malformed_query,
    no_store, read_error,
};
use crate::{
    http::error::ApiError,
    issues::{DueDateFilter, IssuePriority, IssueSearchCursor, IssueSearchOptions},
};

pub(super) fn routes() -> Router<Arc<BrowserState>> {
    Router::new()
        .route("/api/v1/projects/{project_id}/issues/search", get(search))
        .route("/api/v1/issues/search", get(global))
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchQuery {
    #[serde(default)]
    facets: bool,
    custom_field: Option<String>,
    q: Option<String>,
    priority: Option<String>,
    due_date: Option<String>,
    issue_type_id: Option<String>,
    status_id: Option<String>,
    assignee_user_id: Option<String>,
    cursor: Option<String>,
    page_size: Option<u16>,
}

async fn search(
    State(state): State<Arc<BrowserState>>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Response, ApiError> {
    search_scope(state, Some(path), request).await
}
async fn global(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    search_scope(state, None, request).await
}
async fn search_scope(
    state: Arc<BrowserState>,
    path: Option<Result<Path<String>, PathRejection>>,
    request: Request,
) -> Result<Response, ApiError> {
    let (request, _) = request.into_parts();
    let token = authenticated_token(&state, &request).await?;
    let project = path
        .map(|path| {
            path.ok()
                .map(|Path(id)| id)
                .filter(|id| canonical_uuid(id))
                .ok_or_else(|| ApiError::invalid_field("project_id", "Use a canonical UUID"))
        })
        .transpose()?;
    let query = Query::<SearchQuery>::try_from_uri(&request.uri)
        .map_err(|_| malformed_query())?
        .0;
    if project.is_none()
        && (query.custom_field.is_some()
            || query.status_id.is_some()
            || query.issue_type_id.is_some()
            || query.assignee_user_id.is_some())
    {
        return Err(ApiError::invalid_field(
            "filters",
            "Choose a project for project-specific filters",
        ));
    }
    let priority = query.priority.as_deref().map(parse_priority).transpose()?;
    let due_date = query.due_date.as_deref().map(parse_due_date).transpose()?;
    let issue_type_id = query
        .issue_type_id
        .as_deref()
        .map(parse_issue_type_id)
        .transpose()?;
    let status_id = query
        .status_id
        .as_deref()
        .map(parse_status_id)
        .transpose()?;
    let assignee_user_id = query
        .assignee_user_id
        .as_deref()
        .map(parse_assignee_user_id)
        .transpose()?;
    if query.q.is_none()
        && query.custom_field.is_none()
        && priority.is_none()
        && due_date.is_none()
        && issue_type_id.is_none()
        && status_id.is_none()
        && assignee_user_id.is_none()
    {
        return Err(ApiError::invalid_field(
            "q",
            "Provide a search query or at least one structured filter",
        ));
    }
    let cursor = query
        .cursor
        .as_deref()
        .map(IssueSearchCursor::decode)
        .transpose()
        .map_err(|error| read_error(error.into()))?;
    let page = state
        .issues
        .search_accessible_issues(
            &token,
            project.as_deref(),
            IssueSearchOptions {
                include_facets: query.facets,
                custom_field: query.custom_field.as_deref(),
                query: query.q.as_deref(),
                priority,
                due_date,
                issue_type_id,
                status_id,
                assignee_user_id,
                after: cursor.as_ref(),
                page_size: query.page_size.unwrap_or(50),
            },
            Utc::now(),
        )
        .await
        .map_err(read_error)?;
    let mut data = Vec::with_capacity(page.items.len());
    for issue in page.items {
        data.push(ListedIssue::try_from(issue).map_err(|error| read_error(error.into()))?);
    }
    let result = Page {
        data,
        has_more: page.next_cursor.is_some(),
        next_cursor: page.next_cursor.map(|cursor| cursor.encode()),
    };
    #[derive(serde::Serialize)]
    struct SearchResponse<T, F> {
        #[serde(flatten)]
        page: T,
        #[serde(skip_serializing_if = "Option::is_none")]
        facets: Option<F>,
    }
    Ok(no_store(SearchResponse {
        page: result,
        facets: page.facets,
    }))
}

pub(super) fn parse_priority(value: &str) -> Result<IssuePriority, ApiError> {
    match value {
        "none" => Ok(IssuePriority::None),
        "low" => Ok(IssuePriority::Low),
        "medium" => Ok(IssuePriority::Medium),
        "high" => Ok(IssuePriority::High),
        "urgent" => Ok(IssuePriority::Urgent),
        _ => Err(ApiError::invalid_field(
            "priority",
            "Use none, low, medium, high, or urgent",
        )),
    }
}

fn parse_issue_type_id(value: &str) -> Result<&str, ApiError> {
    if !canonical_uuid(value) {
        return Err(ApiError::invalid_field(
            "issue_type_id",
            "Use a canonical UUID of an issue type in this project",
        ));
    }
    Ok(value)
}

fn parse_assignee_user_id(value: &str) -> Result<&str, ApiError> {
    if value != "unassigned" && !canonical_uuid(value) {
        return Err(ApiError::invalid_field(
            "assignee_user_id",
            "Use unassigned or a canonical UUID of a project member",
        ));
    }
    Ok(value)
}

fn parse_status_id(value: &str) -> Result<&str, ApiError> {
    if !canonical_uuid(value) {
        return Err(ApiError::invalid_field(
            "status_id",
            "Use a canonical UUID of a status in this project",
        ));
    }
    Ok(value)
}

pub(super) fn parse_due_date(value: &str) -> Result<DueDateFilter, ApiError> {
    let invalid = || {
        ApiError::invalid_field(
            "due_date",
            "Use missing, overdue, YYYY-MM-DD, or an inclusive start/end date range",
        )
    };
    let date = |s: &str| {
        crate::issues::deadlines::parse_date(s)
            .filter(|_| s.len() == 10)
            .ok_or_else(invalid)
    };
    match value {
        "missing" => Ok(DueDateFilter::Missing),
        "overdue" => Ok(DueDateFilter::Overdue),
        range if range.contains('/') => {
            let (start, end) = range.split_once('/').ok_or_else(invalid)?;
            let (start, end) = (date(start)?, date(end)?);
            if start > end {
                return Err(invalid());
            }
            Ok(DueDateFilter::Between(start, end))
        }
        exact => Ok(DueDateFilter::Exact(date(exact)?)),
    }
}
