use super::{
    ApiError, BrowserState,
    labels::{credentials, project_principal},
    storage_unavailable,
};
use crate::{access::AccessCapability, auth::SessionToken};
use axum::{
    extract::{Path, Request, State},
    http::{HeaderValue, Method, header},
    middleware::Next,
    response::{
        IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
};
use std::{
    collections::HashMap,
    convert::Infallible,
    sync::{Arc, Mutex, Weak},
    time::Duration,
};
use tokio::sync::{Semaphore, watch};
use uuid::Uuid;

// Keep one coalesced invalidation per subscribed project, never issue content.
#[derive(Default)]
pub(super) struct BoardEvents(Mutex<HashMap<Uuid, Weak<watch::Sender<Uuid>>>>);
impl BoardEvents {
    fn channel(&self, project: Uuid) -> Arc<watch::Sender<Uuid>> {
        let mut channels = self.0.lock().expect("board event registry");
        channels.retain(|_, sender| sender.strong_count() > 0);
        if let Some(sender) = channels.get(&project).and_then(Weak::upgrade) {
            return sender;
        }
        let sender = Arc::new(watch::Sender::new(Uuid::now_v7()));
        channels.insert(project, Arc::downgrade(&sender));
        sender
    }
    fn notify(&self, project: Uuid) {
        if let Some(sender) = self
            .0
            .lock()
            .expect("board event registry")
            .get(&project)
            .and_then(Weak::upgrade)
        {
            sender.send_replace(Uuid::now_v7());
        }
    }
}
pub(super) async fn observe(
    State(state): State<Arc<BrowserState>>,
    request: Request,
    next: Next,
) -> Response {
    let project = if matches!(
        *request.method(),
        Method::POST | Method::PUT | Method::DELETE | Method::PATCH
    ) {
        request
            .uri()
            .path()
            .strip_prefix("/api/v1/projects/")
            .and_then(|s| s.split_once('/'))
            .and_then(|(id, rest)| {
                let resource = rest.split('/').next()?;
                matches!(
                    resource,
                    "issues" | "labels" | "fields" | "statuses" | "issue-types"
                )
                .then(|| Uuid::parse_str(id).ok())
                .flatten()
            })
    } else {
        None
    };
    let response = next.run(request).await;
    if response.status().is_success()
        && let Some(project) = project
    {
        state.board_events.notify(project);
    }
    response
}
async fn authorize(
    state: &BrowserState,
    token: &SessionToken,
    project: &str,
) -> Result<(), ApiError> {
    let mut tx = state
        .database
        .pool()
        .begin()
        .await
        .map_err(|_| storage_unavailable())?;
    project_principal(
        state,
        &mut tx,
        token,
        project,
        AccessCapability::ReadProjectContent,
    )
    .await?;
    tx.commit().await.map_err(|_| storage_unavailable())
}
pub(super) async fn stream(
    State(state): State<Arc<BrowserState>>,
    Path(project): Path<Uuid>,
    mut request: Request,
) -> Result<Response, ApiError> {
    let token = credentials(&state, &mut request).await?;
    let id = project.to_string();
    authorize(&state, &token, &id).await?;
    let permit = Arc::clone(&state.board_stream_slots)
        .try_acquire_owned()
        .map_err(|_| storage_unavailable())?;
    let sender = state.board_events.channel(project);
    let rx = sender.subscribe();
    let stream = futures_util::stream::unfold(
        (rx, sender, permit, state, token, id, true),
        |(mut rx, sender, permit, state, token, id, first)| async move {
            if !first && rx.changed().await.is_err() {
                return None;
            }
            if authorize(&state, &token, &id).await.is_err() {
                return None;
            }
            let revision = rx.borrow_and_update().to_string();
            let event = Event::default().event("board").id(&revision).data(
                serde_json::json!({"id":id,"version":revision,"kind":"board.changed"}).to_string(),
            );
            Some((
                Ok::<_, Infallible>(event),
                (rx, sender, permit, state, token, id, false),
            ))
        },
    );
    let mut response = Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}
pub(super) fn slots() -> Arc<Semaphore> {
    Arc::new(Semaphore::new(128))
}
