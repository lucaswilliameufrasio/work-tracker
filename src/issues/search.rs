use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, NaiveDate, Utc};
use sqlx::{QueryBuilder, Sqlite, Transaction};

use super::{
    IssuePriority, IssueReadError, IssueStore, IssueSummary,
    queries::{authorize_project_read, issue_summary_from_row, organization_local_today},
};

const MAX_PAGE_SIZE: u16 = 100;
const MAX_QUERY_BYTES: usize = 512;
const MAX_QUERY_SCALARS: usize = 256;
const MAX_QUERY_TERMS: usize = 16;

/// Opaque keyset boundary for the stable `(issue_number, issue_id)` order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueSearchCursor {
    issue_number: i64,
    issue_id: String,
}

impl IssueSearchCursor {
    pub fn decode(value: &str) -> Result<Self, IssueReadError> {
        if !(51..=75).contains(&value.len())
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        {
            return Err(IssueReadError::InvalidSearchCursor);
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(value)
            .map_err(|_| IssueReadError::InvalidSearchCursor)?;
        if URL_SAFE_NO_PAD.encode(&bytes) != value {
            return Err(IssueReadError::InvalidSearchCursor);
        }
        let raw = std::str::from_utf8(&bytes).map_err(|_| IssueReadError::InvalidSearchCursor)?;
        let (number, id) = raw
            .split_once('/')
            .ok_or(IssueReadError::InvalidSearchCursor)?;
        let issue_number =
            canonical_positive_i64(number).ok_or(IssueReadError::InvalidSearchCursor)?;
        let issue_id = uuid::Uuid::parse_str(id)
            .map(|value| value.to_string())
            .ok()
            .filter(|value| value == id)
            .ok_or(IssueReadError::InvalidSearchCursor)?;
        Ok(Self {
            issue_number,
            issue_id,
        })
    }

    pub fn encode(&self) -> String {
        URL_SAFE_NO_PAD.encode(format!("{}/{}", self.issue_number, self.issue_id))
    }
}

#[derive(Clone, Copy)]
pub enum DueDateFilter {
    Exact(NaiveDate),
    Between(NaiveDate, NaiveDate),
    Overdue,
    Missing,
}

#[derive(Clone, Copy)]
pub struct IssueSearchOptions<'a> {
    pub include_facets: bool,
    pub custom_field: Option<&'a str>,
    pub query: Option<&'a str>,
    pub priority: Option<IssuePriority>,
    pub due_date: Option<DueDateFilter>,
    pub issue_type_id: Option<&'a str>,
    pub status_id: Option<&'a str>,
    pub assignee_user_id: Option<&'a str>,
    pub after: Option<&'a IssueSearchCursor>,
    pub page_size: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueSearchPage {
    pub facets: Option<SearchFacets>,
    pub items: Vec<IssueSummary>,
    pub next_cursor: Option<IssueSearchCursor>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct SearchFacets {
    pub total: i64,
    pub priority: std::collections::BTreeMap<String, i64>,
    pub status_category: std::collections::BTreeMap<String, i64>,
}

impl IssueStore {
    pub async fn search_project_issues(
        &self,
        actor_user_id: &str,
        project_id: &str,
        query: &str,
        after: Option<&IssueSearchCursor>,
        page_size: u16,
    ) -> Result<IssueSearchPage, IssueReadError> {
        self.search_project_issues_with_options(
            actor_user_id,
            project_id,
            IssueSearchOptions {
                include_facets: false,
                custom_field: None,
                query: Some(query),
                priority: None,
                due_date: None,
                issue_type_id: None,
                status_id: None,
                assignee_user_id: None,
                after,
                page_size,
            },
        )
        .await
    }

    pub async fn search_project_issues_with_options(
        &self,
        actor_user_id: &str,
        project_id: &str,
        options: IssueSearchOptions<'_>,
    ) -> Result<IssueSearchPage, IssueReadError> {
        let mut transaction = self.pool.begin().await?;
        let page = Self::search_in_transaction(
            &mut transaction,
            actor_user_id,
            project_id,
            options,
            Utc::now(),
        )
        .await?;
        transaction.commit().await?;
        Ok(page)
    }

    pub(crate) async fn search_in_transaction(
        transaction: &mut Transaction<'_, Sqlite>,
        actor_user_id: &str,
        project_id: &str,
        options: IssueSearchOptions<'_>,
        now: DateTime<Utc>,
    ) -> Result<IssueSearchPage, IssueReadError> {
        Self::search_accessible(transaction, actor_user_id, Some(project_id), options, now).await
    }

    pub(crate) async fn search_accessible(
        transaction: &mut Transaction<'_, Sqlite>,
        actor_user_id: &str,
        project: Option<&str>,
        options: IssueSearchOptions<'_>,
        now: DateTime<Utc>,
    ) -> Result<IssueSearchPage, IssueReadError> {
        if !(1..=MAX_PAGE_SIZE).contains(&options.page_size) {
            return Err(IssueReadError::InvalidPageSize);
        }
        let terms = search_terms(
            options.query,
            options.custom_field.is_some()
                || options.priority.is_some()
                || options.due_date.is_some()
                || options.issue_type_id.is_some()
                || options.status_id.is_some()
                || options.assignee_user_id.is_some(),
        )?;
        if let Some(issue_type_id) = options.issue_type_id
            && !canonical_id(issue_type_id)
        {
            return Err(IssueReadError::InvalidIssueType);
        }
        if let Some(status_id) = options.status_id
            && !canonical_id(status_id)
        {
            return Err(IssueReadError::InvalidIssueStatus);
        }
        if let Some(assignee_user_id) = options.assignee_user_id
            && assignee_user_id != "unassigned"
            && !canonical_id(assignee_user_id)
        {
            return Err(IssueReadError::InvalidIssueAssignee);
        }
        if let Some(project_id) = project {
            authorize_project_read(transaction, actor_user_id, project_id).await?;
        }
        let project_scope = || project.ok_or(IssueReadError::InvalidSearchQuery);
        let field = match options.custom_field {
            Some(raw) => Some(field_filter(transaction, project_scope()?, raw).await?),
            None => None,
        };
        if let Some(issue_type_id) = options.issue_type_id {
            require_project_issue_type(transaction, project_scope()?, issue_type_id).await?;
        }
        if let Some(status_id) = options.status_id {
            require_project_status(transaction, project_scope()?, status_id).await?;
        }
        if let Some(assignee_user_id) = options.assignee_user_id.filter(|id| *id != "unassigned") {
            require_project_assignee(transaction, project_scope()?, assignee_user_id).await?;
        }
        let local_today = organization_local_today(transaction, now).await?;

        let key_shaped = options.query.is_some_and(is_issue_key_shaped);
        let exact_key = if key_shaped {
            let Some(exact_key) = options.query.and_then(exact_issue_key) else {
                return Ok(IssueSearchPage {
                    facets: options.include_facets.then(SearchFacets::default),
                    items: Vec::new(),
                    next_cursor: None,
                });
            };
            Some(exact_key)
        } else {
            None
        };
        let fts_expression = if options.query.is_some() && !key_shaped {
            terms.as_deref().map(fts_expression)
        } else {
            None
        };

        let matching =
            |mut statement: QueryBuilder<Sqlite>| -> Result<QueryBuilder<Sqlite>, IssueReadError> {
                statement.push(" FROM ");
                if fts_expression.is_some() {
                    statement.push(
                        "issues_fts \
                 CROSS JOIN issue_search_documents ON issue_search_documents.id = issues_fts.rowid \
                 CROSS JOIN issues ON issues.id = issue_search_documents.issue_id ",
                    );
                } else {
                    statement.push("issues ");
                }
                statement.push(
                    "JOIN projects ON projects.id = issues.project_id \
             JOIN statuses ON statuses.project_id = issues.project_id \
                          AND statuses.id = issues.status_id ",
                );
                if let Some(project_id) = project {
                    statement
                        .push(" WHERE issues.project_id = ")
                        .push_bind(project_id);
                } else {
                    statement.push(" JOIN project_members pm ON pm.project_id=projects.id AND pm.organization_id=projects.organization_id JOIN organization_members om ON om.organization_id=pm.organization_id AND om.user_id=pm.user_id WHERE projects.organization_id=1 AND pm.user_id=").push_bind(actor_user_id);
                }
                if let Some(expression) = &fts_expression {
                    statement
                        .push(" AND issues_fts MATCH ")
                        .push_bind(expression);
                }
                if let Some((project_key, issue_number)) = &exact_key {
                    statement
                        .push(" AND projects.project_key = ")
                        .push_bind(project_key)
                        .push(" AND issues.issue_number = ")
                        .push_bind(issue_number);
                }
                statement.push(" AND issues.trashed_at IS NULL");
                if let Some((id, value, multiple)) = &field {
                    statement.push(" AND EXISTS(SELECT 1 FROM custom_field_values v WHERE v.project_id=issues.project_id AND v.issue_id=issues.id AND v.field_id=").push_bind(id);
                    if *multiple {
                        statement
                    .push(" AND EXISTS(SELECT 1 FROM json_each(v.value_json) j WHERE j.value=")
                    .push_bind(value)
                    .push(")");
                    } else {
                        statement.push(" AND v.value_json=").push_bind(value);
                    }
                    statement.push(")");
                }
                if let Some(priority) = options.priority {
                    statement
                        .push(" AND issues.priority = ")
                        .push_bind(priority_name(priority));
                }
                if let Some(due_date) = options.due_date {
                    match due_date {
                        DueDateFilter::Exact(date) => {
                            statement
                                .push(" AND issues.due_date = ")
                                .push_bind(date.to_string());
                        }
                        DueDateFilter::Between(start, end) => {
                            if start > end {
                                return Err(IssueReadError::InvalidSearchQuery);
                            }
                            statement
                                .push(" AND issues.due_date BETWEEN ")
                                .push_bind(start.to_string())
                                .push(" AND ")
                                .push_bind(end.to_string());
                        }
                        DueDateFilter::Overdue => {
                            statement
                        .push(
                            " AND statuses.category IN ('backlog','active') AND issues.due_date < ",
                        )
                        .push_bind(local_today.to_string());
                        }
                        DueDateFilter::Missing => {
                            statement.push(" AND issues.due_date IS NULL");
                        }
                    }
                }
                if let Some(issue_type_id) = options.issue_type_id {
                    statement
                        .push(" AND issues.issue_type_id = ")
                        .push_bind(issue_type_id);
                }
                if let Some(status_id) = options.status_id {
                    statement
                        .push(" AND issues.status_id = ")
                        .push_bind(status_id);
                }
                if options.assignee_user_id == Some("unassigned") {
                    statement.push(" AND issues.assignee_user_id IS NULL");
                } else if let Some(assignee_user_id) = options.assignee_user_id {
                    statement
                        .push(" AND issues.assignee_user_id = ")
                        .push_bind(assignee_user_id);
                }
                Ok(statement)
            };
        let facets = if options.include_facets {
            let mut counts = matching(QueryBuilder::new(
                "SELECT issues.priority,statuses.category,COUNT(*)",
            ))?;
            counts.push(" GROUP BY issues.priority,statuses.category");
            let groups: Vec<(String, String, i64)> = counts
                .build_query_as()
                .fetch_all(&mut **transaction)
                .await?;
            let mut facets = SearchFacets::default();
            for (priority, category, count) in groups {
                facets.total += count;
                *facets.priority.entry(priority).or_default() += count;
                *facets.status_category.entry(category).or_default() += count;
            }
            Some(facets)
        } else {
            None
        };
        let mut statement = matching(QueryBuilder::new(
            "SELECT issues.id, issues.project_id, issues.issue_number, projects.project_key, issues.issue_type_id, issues.status_id, issues.title, issues.assignee_user_id, issues.creator_user_id, issues.priority, issues.due_date, statuses.category AS status_category, issues.rank, issues.version, issues.created_at, issues.updated_at",
        ))?;
        statement
            .push(" AND (issues.issue_number, issues.id) > (")
            .push_bind(options.after.map(|cursor| cursor.issue_number).unwrap_or(0))
            .push(", ")
            .push_bind(
                options
                    .after
                    .map(|cursor| cursor.issue_id.as_str())
                    .unwrap_or(""),
            )
            .push(") ORDER BY issues.issue_number ASC, issues.id ASC LIMIT ")
            .push_bind(i64::from(options.page_size) + 1);
        let rows = statement.build().fetch_all(&mut **transaction).await?;

        let has_more = rows.len() > usize::from(options.page_size);
        let mut items = Vec::with_capacity(rows.len().min(usize::from(options.page_size)));
        for row in rows.into_iter().take(usize::from(options.page_size)) {
            items.push(issue_summary_from_row(&row, local_today)?);
        }
        let next_cursor = if has_more {
            items.last().map(|issue| IssueSearchCursor {
                issue_number: issue.issue_number,
                issue_id: issue.id.clone(),
            })
        } else {
            None
        };
        Ok(IssueSearchPage {
            items,
            next_cursor,
            facets,
        })
    }
}

async fn field_filter<'a>(
    tx: &mut Transaction<'_, Sqlite>,
    project: &str,
    raw: &'a str,
) -> Result<(&'a str, String, bool), IssueReadError> {
    use super::custom_fields::{FieldKind, normalize_value};
    let invalid = || IssueReadError::InvalidSearchQuery;
    let (id, text) = raw.split_once(':').ok_or_else(invalid)?;
    if !canonical_id(id) {
        return Err(invalid());
    }
    let kind: String =
        sqlx::query_scalar("SELECT kind FROM custom_fields WHERE project_id=? AND id=?")
            .bind(project)
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(invalid)?;
    let kind = FieldKind::from_name(&kind).ok_or_else(invalid)?;
    let mut choices = std::collections::BTreeSet::new();
    if matches!(kind, FieldKind::SingleChoice | FieldKind::MultipleChoice) {
        let option: String = sqlx::query_scalar(
            "SELECT id FROM custom_field_options WHERE project_id=? AND field_id=? AND id=?",
        )
        .bind(project)
        .bind(id)
        .bind(text)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(invalid)?;
        choices.insert(option);
    }
    let submitted = match kind {
        FieldKind::Boolean => serde_json::json!(text.parse::<bool>().map_err(|_| invalid())?),
        FieldKind::MultipleChoice => serde_json::json!([text]),
        _ => serde_json::json!(text),
    };
    let value = normalize_value(kind, &submitted, false, &choices, None)
        .map_err(|_| invalid())?
        .ok_or_else(invalid)?;
    let multiple = kind == FieldKind::MultipleChoice;
    Ok((
        id,
        if multiple {
            text.to_owned()
        } else {
            value.to_string()
        },
        multiple,
    ))
}

fn search_terms(
    query: Option<&str>,
    has_filter: bool,
) -> Result<Option<Vec<&str>>, IssueReadError> {
    let Some(query) = query else {
        if !has_filter {
            return Err(IssueReadError::InvalidSearchQuery);
        }
        return Ok(None);
    };
    if query.len() > MAX_QUERY_BYTES
        || query.chars().count() > MAX_QUERY_SCALARS
        || query.chars().any(char::is_control)
    {
        return Err(IssueReadError::InvalidSearchQuery);
    }
    let terms = query.split_whitespace().collect::<Vec<_>>();
    if terms.is_empty() || terms.len() > MAX_QUERY_TERMS {
        return Err(IssueReadError::InvalidSearchQuery);
    }
    Ok(Some(terms))
}

fn fts_expression(terms: &[&str]) -> String {
    let mut expression = String::new();
    for (index, term) in terms.iter().enumerate() {
        if index > 0 {
            expression.push_str(" AND ");
        }
        expression.push('"');
        for character in term.chars() {
            if character == '"' {
                expression.push('"');
            }
            expression.push(character);
        }
        expression.push('"');
    }
    expression
}

fn exact_issue_key(query: &str) -> Option<(String, i64)> {
    let (project_key, issue_number) = query.split_once('-')?;
    if !(2..=6).contains(&project_key.len())
        || !project_key.bytes().all(|byte| byte.is_ascii_alphabetic())
    {
        return None;
    }
    Some((
        project_key.to_ascii_uppercase(),
        canonical_positive_i64(issue_number)?,
    ))
}

fn is_issue_key_shaped(query: &str) -> bool {
    let Some((project_key, issue_number)) = query.split_once('-') else {
        return false;
    };
    (2..=6).contains(&project_key.len())
        && project_key.bytes().all(|byte| byte.is_ascii_alphabetic())
        && !issue_number.is_empty()
        && issue_number.bytes().all(|byte| byte.is_ascii_digit())
}

fn canonical_positive_i64(value: &str) -> Option<i64> {
    if value.is_empty()
        || value.len() > 19
        || value.starts_with('0')
        || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    value.parse::<i64>().ok().filter(|number| *number > 0)
}

fn canonical_id(value: &str) -> bool {
    uuid::Uuid::parse_str(value)
        .map(|id| id.to_string() == value)
        .unwrap_or(false)
}

async fn require_project_issue_type(
    transaction: &mut Transaction<'_, Sqlite>,
    project_id: &str,
    issue_type_id: &str,
) -> Result<(), IssueReadError> {
    let exists: i64 = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM issue_types WHERE project_id = ? AND id = ?)",
    )
    .bind(project_id)
    .bind(issue_type_id)
    .fetch_one(&mut **transaction)
    .await?;
    if exists != 1 {
        return Err(IssueReadError::InvalidIssueType);
    }
    Ok(())
}

async fn require_project_assignee(
    transaction: &mut Transaction<'_, Sqlite>,
    project_id: &str,
    assignee_user_id: &str,
) -> Result<(), IssueReadError> {
    let exists: i64 = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM project_members WHERE project_id = ? AND user_id = ?)",
    )
    .bind(project_id)
    .bind(assignee_user_id)
    .fetch_one(&mut **transaction)
    .await?;
    if exists != 1 {
        return Err(IssueReadError::InvalidIssueAssignee);
    }
    Ok(())
}

async fn require_project_status(
    transaction: &mut Transaction<'_, Sqlite>,
    project_id: &str,
    status_id: &str,
) -> Result<(), IssueReadError> {
    let exists: i64 =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM statuses WHERE project_id = ? AND id = ?)")
            .bind(project_id)
            .bind(status_id)
            .fetch_one(&mut **transaction)
            .await?;
    if exists != 1 {
        return Err(IssueReadError::InvalidIssueStatus);
    }
    Ok(())
}

fn priority_name(priority: IssuePriority) -> &'static str {
    match priority {
        IssuePriority::None => "none",
        IssuePriority::Low => "low",
        IssuePriority::Medium => "medium",
        IssuePriority::High => "high",
        IssuePriority::Urgent => "urgent",
    }
}
