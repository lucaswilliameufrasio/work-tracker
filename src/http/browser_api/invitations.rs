use std::sync::Arc;

use axum::{
    Json,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::{
    access::{AccessCapability, AccessStore, ProjectRole, authorize},
    auth::time::format_timestamp,
    invitations::{
        InvitationProjectAssignment, OrganizationInvitationError, OrganizationInviteRole,
    },
    mail::{MailError, MailProvider, MailSenderConfiguration, MailSenderStatus},
};

use super::{
    BrowserState, authenticated_token, malformed_query, storage_unavailable, unauthenticated,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectInput {
    project_id: String,
    role: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    before: Option<uuid::Uuid>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancellation {
    id: uuid::Uuid,
}
pub(super) async fn cancel(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiErrorAlias> {
    let (parts, body) = request.into_parts();
    let token = authenticated_token(&state, &parts).await?;
    if parts.uri.query().is_some() {
        return Err(malformed_query());
    }
    let input: Cancellation = read_json(body).await?;
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    let actor = super::inbox::recipient(&state, &mut tx, &token).await?;
    crate::invitations::OrganizationInvitationStore::cancel_in_transaction(
        &mut tx,
        &actor,
        &input.id.to_string(),
        Utc::now(),
    )
    .await
    .map_err(invitation_error)?;
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(super::no_store(serde_json::json!({"canceled":true})))
}
pub(super) async fn list(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiErrorAlias> {
    let (parts, _) = request.into_parts();
    let token = authenticated_token(&state, &parts).await?;
    let before = axum::extract::Query::<Page>::try_from_uri(&parts.uri)
        .map_err(|_| malformed_query())?
        .before
        .map(|id| id.to_string());
    let mut tx = state
        .database
        .pool()
        .begin()
        .await
        .map_err(|_| storage_unavailable())?;
    let actor = super::inbox::recipient(&state, &mut tx, &token).await?;
    let mut items = crate::invitations::list_page(&mut tx, &actor, before, Utc::now())
        .await
        .map_err(invitation_error)?;
    let next = if items.len() > 25 {
        items.truncate(25);
        items.last().map(|row| row.id.clone())
    } else {
        None
    };
    Ok(super::no_store(
        serde_json::json!({"items":items,"next":next}),
    ))
}

pub(super) async fn waiting(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiErrorAlias> {
    let (parts, _) = request.into_parts();
    let token = authenticated_token(&state, &parts).await?;
    let before = axum::extract::Query::<Page>::try_from_uri(&parts.uri)
        .map_err(|_| malformed_query())?
        .before
        .map(|id| id.to_string());
    let mut tx = state
        .database
        .pool()
        .begin()
        .await
        .map_err(|_| storage_unavailable())?;
    let actor = super::inbox::recipient(&state, &mut tx, &token).await?;
    let mut items = crate::invitations::waiting_page(&mut tx, &actor, before)
        .await
        .map_err(invitation_error)?;
    let next = if items.len() > 25 {
        items.truncate(25);
        items.last().map(|row| row.id.clone())
    } else {
        None
    };
    Ok(super::no_store(
        serde_json::json!({"items":items,"next":next}),
    ))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IssueInput {
    email: String,
    role: String,
    #[serde(default)]
    projects: Vec<ProjectInput>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MailInput {
    provider: String,
    api_key: String,
    expected_revision: Option<i64>,
    from_address: Option<String>,
    from_name: Option<String>,
    template: Option<String>,
    origin: Option<String>,
    cloudflare_account_id: Option<String>,
}

#[derive(Serialize)]
struct IssuedBody {
    id: String,
    expires_at: String,
    delivery: String,
    invite_url: String,
    token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider_message_id: Option<String>,
}

#[derive(Serialize)]
struct MailBody {
    configured: bool,
    revision: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    from_address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    from_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    template: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cloudflare_account_id: Option<String>,
}

pub(super) async fn issue(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiErrorAlias> {
    let (parts, body) = request.into_parts();
    let token = authenticated_token(&state, &parts).await?;
    if parts.uri.query().is_some() {
        return Err(malformed_query());
    }
    let input: IssueInput = read_json(body).await?;
    let role = match input.role.as_str() {
        "member" => OrganizationInviteRole::Member,
        "guest" => OrganizationInviteRole::Guest,
        _ => {
            return Err(crate::http::error::ApiError::invalid_field(
                "role",
                "Use member or guest",
            ));
        }
    };
    let mut projects = Vec::new();
    for project in input.projects {
        let project_role = match project.role.as_str() {
            "manager" => ProjectRole::Manager,
            "member" => ProjectRole::Member,
            "viewer" => ProjectRole::Viewer,
            _ => {
                return Err(crate::http::error::ApiError::invalid_field(
                    "projects",
                    "Use manager, member, or viewer",
                ));
            }
        };
        projects.push(InvitationProjectAssignment {
            project_id: project.project_id,
            role: project_role,
        });
    }
    let mut transaction = state
        .database
        .pool()
        .begin()
        .await
        .map_err(|_| storage_unavailable())?;
    let actor = state
        .sessions
        .authenticate_in_transaction(&mut transaction, &token, Utc::now())
        .await
        .map_err(|_| storage_unavailable())?
        .ok_or_else(unauthenticated)?;
    transaction
        .commit()
        .await
        .map_err(|_| storage_unavailable())?;
    let invite_url = format!(
        "{}/",
        state.security.canonical_origin().trim_end_matches('/')
    );
    let issued = state
        .invitations
        .issue_with_delivery(
            actor.user_id(),
            &input.email,
            role,
            &projects,
            Utc::now(),
            Some(&invite_url),
        )
        .await
        .map_err(invitation_error)?;
    let (delivery_name, provider_message_id) = state
        .mail
        .dispatch_invitation(&issued.id)
        .await
        .unwrap_or_else(|_| ("unknown".into(), None));
    Ok((
        StatusCode::CREATED,
        [(header::CACHE_CONTROL, "no-store")],
        Json(IssuedBody {
            id: issued.id,
            expires_at: format_timestamp(issued.expires_at),
            delivery: delivery_name,
            invite_url,
            token: issued.token.expose().to_owned(),
            provider_message_id,
        }),
    )
        .into_response())
}

pub(super) async fn mail_status(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiErrorAlias> {
    let (parts, _) = request.into_parts();
    let token = authenticated_token(&state, &parts).await?;
    if parts.uri.query().is_some() {
        return Err(malformed_query());
    }
    require_installation_admin(&state, &token).await?;
    let status = state.mail.status().await.map_err(mail_error)?;
    Ok(no_store_mail(status))
}

pub(super) async fn configure_mail(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiErrorAlias> {
    let (parts, body) = request.into_parts();
    let token = authenticated_token(&state, &parts).await?;
    if parts.uri.query().is_some() {
        return Err(malformed_query());
    }
    require_installation_admin(&state, &token).await?;
    let input: MailInput = read_json(body).await?;
    if input.expected_revision.is_some_and(|revision| revision < 0) {
        return Err(ApiErrorAlias::invalid_field(
            "expected_revision",
            "Use a nonnegative revision",
        ));
    }
    let Some(provider) = MailProvider::parse(&input.provider) else {
        return Err(crate::http::error::ApiError::invalid_field(
            "provider",
            "Use sabia, resend, millionsend, sendgrid, or cloudflare",
        ));
    };
    let status = state
        .mail
        .replace_if_current(
            MailSenderConfiguration {
                provider,
                api_key: zeroize::Zeroizing::new(input.api_key),
                from_address: input.from_address,
                from_name: input.from_name,
                template_key: input.template,
                sabia_origin: input.origin,
                cloudflare_account_id: input.cloudflare_account_id,
            },
            Utc::now(),
            input.expected_revision,
        )
        .await
        .map_err(mail_error)?;
    Ok(no_store_mail(Some(status)))
}

type ApiErrorAlias = crate::http::error::ApiError;

fn no_store_mail(status: Option<MailSenderStatus>) -> Response {
    let body = match status {
        None => MailBody {
            configured: false,
            revision: 0,
            provider: None,
            from_address: None,
            from_name: None,
            template: None,
            origin: None,
            cloudflare_account_id: None,
        },
        Some(status) => MailBody {
            configured: true,
            revision: status.revision,
            provider: Some(status.provider.as_str()),
            from_address: status.from_address,
            from_name: status.from_name,
            template: status.template_key,
            origin: status.sabia_origin,
            cloudflare_account_id: status.cloudflare_account_id,
        },
    };
    ([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

async fn require_installation_admin(
    state: &BrowserState,
    token: &crate::auth::SessionToken,
) -> Result<(), ApiErrorAlias> {
    let mut transaction = state
        .database
        .pool()
        .begin()
        .await
        .map_err(|_| storage_unavailable())?;
    let actor = state
        .sessions
        .authenticate_in_transaction(&mut transaction, token, Utc::now())
        .await
        .map_err(|_| storage_unavailable())?
        .ok_or_else(unauthenticated)?;
    let context = AccessStore::load_organization_context_in_transaction(
        &mut transaction,
        actor.user_id(),
        false,
    )
    .await
    .map_err(|_| storage_unavailable())?
    .ok_or_else(|| {
        crate::http::error::ApiError::new(
            StatusCode::FORBIDDEN,
            "permission_denied",
            "Installation administration is required",
            false,
        )
    })?;
    transaction
        .commit()
        .await
        .map_err(|_| storage_unavailable())?;
    authorize(&context, AccessCapability::ConfigureInstallationSettings).map_err(|_| {
        crate::http::error::ApiError::new(
            StatusCode::FORBIDDEN,
            "permission_denied",
            "Installation administration is required",
            false,
        )
    })
}

async fn read_json<T: for<'de> Deserialize<'de>>(body: Body) -> Result<T, ApiErrorAlias> {
    let bytes = to_bytes(body, 512 * 1024).await.map_err(|_| {
        crate::http::error::ApiError::new(
            StatusCode::BAD_REQUEST,
            "malformed_request",
            "Request body could not be read",
            false,
        )
    })?;
    serde_json::from_slice(&bytes).map_err(|_| {
        crate::http::error::ApiError::new(
            StatusCode::BAD_REQUEST,
            "malformed_request",
            "Request JSON is malformed or unsupported",
            false,
        )
    })
}

fn invitation_error(error: OrganizationInvitationError) -> ApiErrorAlias {
    use OrganizationInvitationError::*;
    match error {
        InvitationNotFound => super::labels::missing(),
        InvitationAlreadyAccepted | InvitationNotPending => crate::http::error::ApiError::new(
            StatusCode::CONFLICT,
            "invitation_conflict",
            "Invitation is no longer pending",
            false,
        ),
        Forbidden => crate::http::error::ApiError::new(
            StatusCode::FORBIDDEN,
            "permission_denied",
            "This invitation is not allowed",
            false,
        ),
        InvalidEmail(_) => {
            crate::http::error::ApiError::invalid_field("email", "Use one email address")
        }
        GuestRequiresProject
        | GuestCannotBeProjectManager
        | DuplicateProject
        | ProjectUnavailable => {
            crate::http::error::ApiError::invalid_field("projects", "The project list is not valid")
        }
        TargetAlreadyMember | InvitationAlreadyOutstanding => crate::http::error::ApiError::new(
            StatusCode::CONFLICT,
            "invitation_conflict",
            "This email cannot receive that invitation",
            false,
        ),
        Disabled => crate::http::error::ApiError::new(
            StatusCode::CONFLICT,
            "invitation_disabled",
            "Invitations are disabled",
            false,
        ),
        Database(_) | Audit(_) | Access(_) | CorruptState | Token(_) | DeadlineOutOfRange => {
            storage_unavailable()
        }
        _ => crate::http::error::ApiError::new(
            StatusCode::BAD_REQUEST,
            "malformed_request",
            "The invitation was rejected",
            false,
        ),
    }
}

fn mail_error(error: MailError) -> ApiErrorAlias {
    match error {
        MailError::SenderChanged => ApiErrorAlias::new(
            StatusCode::CONFLICT,
            "mail_sender_changed",
            "The sender changed; reload the current configuration before editing",
            false,
        ),
        MailError::InvalidConfiguration => crate::http::error::ApiError::invalid_field(
            "provider",
            "The sender configuration is incomplete",
        ),
        MailError::Secret | MailError::Database(_) => storage_unavailable(),
        MailError::NotConfigured => crate::http::error::ApiError::new(
            StatusCode::CONFLICT,
            "mail_unconfigured",
            "No email sender is configured",
            false,
        ),
        MailError::Rejected | MailError::Unknown | MailError::Temporary { .. } => {
            storage_unavailable()
        }
    }
}
