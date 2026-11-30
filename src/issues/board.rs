use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use sqlx::{Row, Sqlite, Transaction};

use super::{
    IssueReadError, IssueStore, IssueSummary,
    queries::{authorize_project_read, issue_summary_from_row},
};

#[derive(Clone)]
pub struct BoardCursor {
    rank: i64,
    issue_id: String,
}

impl BoardCursor {
    pub fn decode(value: &str) -> Result<Self, IssueReadError> {
        if !(51..=76).contains(&value.len()) {
            return Err(IssueReadError::InvalidBoardCursor);
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(value)
            .map_err(|_| IssueReadError::InvalidBoardCursor)?;
        if URL_SAFE_NO_PAD.encode(&bytes) != value {
            return Err(IssueReadError::InvalidBoardCursor);
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| IssueReadError::InvalidBoardCursor)?;
        let (rank, id) = text
            .split_once('/')
            .ok_or(IssueReadError::InvalidBoardCursor)?;
        let parsed: i64 = rank
            .parse()
            .map_err(|_| IssueReadError::InvalidBoardCursor)?;
        if parsed.to_string() != rank
            || uuid::Uuid::parse_str(id)
                .map(|id| id.to_string())
                .ok()
                .as_deref()
                != Some(id)
        {
            return Err(IssueReadError::InvalidBoardCursor);
        }
        Ok(Self {
            rank: parsed,
            issue_id: id.to_owned(),
        })
    }

    pub fn encode(&self) -> String {
        URL_SAFE_NO_PAD.encode(format!("{}/{}", self.rank, self.issue_id))
    }
}

#[derive(Clone, Copy)]
pub struct BoardOptions<'a> {
    pub label_id: Option<&'a str>,
    pub after: Option<&'a BoardCursor>,
    pub page_size: u16,
}

pub struct BoardColumnPage {
    pub fields: std::collections::HashMap<String, Vec<(String, String)>>,
    pub items: Vec<IssueSummary>,
    pub labels: std::collections::HashMap<String, Vec<(String, String)>>,
    pub total_count: i64,
    pub next_cursor: Option<BoardCursor>,
}

impl IssueStore {
    pub(crate) async fn board_in_transaction(
        transaction: &mut Transaction<'_, Sqlite>,
        actor_user_id: &str,
        project_id: &str,
        status_id: &str,
        options: BoardOptions<'_>,
        now: DateTime<Utc>,
    ) -> Result<BoardColumnPage, IssueReadError> {
        if !(1..=100).contains(&options.page_size) {
            return Err(IssueReadError::InvalidPageSize);
        }
        authorize_project_read(transaction, actor_user_id, project_id).await?;
        let status = sqlx::query(
            "SELECT board_visible, archived_at FROM statuses WHERE project_id = ? AND id = ?",
        )
        .bind(project_id)
        .bind(status_id)
        .fetch_optional(&mut **transaction)
        .await?
        .ok_or(IssueReadError::Unavailable)?;
        let visible: i64 = status.try_get("board_visible")?;
        let archived: Option<String> = status.try_get("archived_at")?;
        if !matches!(visible, 0 | 1) {
            return Err(IssueReadError::CorruptData);
        }
        if visible == 0 || archived.is_some() {
            return Err(IssueReadError::Unavailable);
        }
        let local_today = super::queries::organization_local_today(transaction, now).await?;
        if let Some(label) = options.label_id {
            sqlx::query("SELECT id FROM labels WHERE project_id=? AND id=?")
                .bind(project_id)
                .bind(label)
                .fetch_optional(&mut **transaction)
                .await?
                .ok_or(IssueReadError::Unavailable)?;
        }
        let total_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM issues WHERE project_id = ? AND status_id = ? AND trashed_at IS NULL AND (? IS NULL OR id IN (SELECT issue_id FROM issue_labels WHERE project_id=? AND label_id=?))")
            .bind(project_id).bind(status_id).bind(options.label_id).bind(project_id).bind(options.label_id).fetch_one(&mut **transaction).await?;
        let rows = sqlx::query("SELECT issues.id, issues.project_id, issues.issue_number, projects.project_key, issues.issue_type_id, issues.status_id, issues.title, issues.assignee_user_id, issues.creator_user_id, issues.priority, issues.due_date, statuses.category AS status_category, issues.rank, issues.version, issues.created_at, issues.updated_at FROM issues JOIN projects ON projects.id = issues.project_id JOIN statuses ON statuses.project_id = issues.project_id AND statuses.id = issues.status_id WHERE issues.project_id = ? AND issues.status_id = ? AND issues.trashed_at IS NULL AND (? IS NULL OR issues.id IN (SELECT issue_id FROM issue_labels WHERE project_id=? AND label_id=?)) AND (issues.rank, issues.id) > (?, ?) ORDER BY issues.rank ASC, issues.id ASC LIMIT ?")
            .bind(project_id).bind(status_id).bind(options.label_id).bind(project_id).bind(options.label_id).bind(options.after.map(|cursor| cursor.rank).unwrap_or(i64::MIN))
            .bind(options.after.map(|cursor| cursor.issue_id.as_str()).unwrap_or(""))
            .bind(i64::from(options.page_size) + 1).fetch_all(&mut **transaction).await?;
        let has_more = rows.len() > usize::from(options.page_size);
        let mut items = Vec::with_capacity(rows.len().min(usize::from(options.page_size)));
        for row in rows.into_iter().take(usize::from(options.page_size)) {
            items.push(issue_summary_from_row(&row, local_today)?);
        }
        let next_cursor = if has_more {
            items.last().map(|issue| BoardCursor {
                rank: issue.rank,
                issue_id: issue.id.clone(),
            })
        } else {
            None
        };
        let mut labels = std::collections::HashMap::<String, Vec<(String, String)>>::new();
        let mut fields = std::collections::HashMap::<String, Vec<(String, String)>>::new();
        if !items.is_empty() {
            let mut query = sqlx::QueryBuilder::<Sqlite>::new(
                "SELECT il.issue_id,l.name,l.color FROM issue_labels il JOIN labels l
                 ON l.project_id=il.project_id AND l.id=il.label_id WHERE il.project_id=",
            );
            query.push_bind(project_id).push(" AND il.issue_id IN (");
            let mut ids = query.separated(",");
            for item in &items {
                ids.push_bind(&item.id);
            }
            query.push(") ORDER BY il.issue_id,l.name COLLATE NOCASE,l.id");
            for (issue, name, color) in query
                .build_query_as::<(String, String, String)>()
                .fetch_all(&mut **transaction)
                .await?
            {
                labels.entry(issue).or_default().push((name, color));
            }
            let mut query=sqlx::QueryBuilder::<Sqlite>::new("SELECT v.issue_id,f.name,CASE f.kind
                WHEN 'single_choice' THEN (SELECT name FROM custom_field_options o WHERE o.field_id=f.id AND o.id=json_extract(v.value_json,'$'))
                WHEN 'multiple_choice' THEN (SELECT group_concat(o.name, ', ' ORDER BY o.position) FROM json_each(v.value_json) e JOIN custom_field_options o ON o.field_id=f.id AND o.id=e.value)
                WHEN 'boolean' THEN CASE v.value_json WHEN 'true' THEN 'Sim' ELSE 'Não' END
                ELSE CAST(json_extract(v.value_json,'$') AS TEXT) END
                FROM custom_field_values v JOIN custom_fields f ON f.project_id=v.project_id AND f.id=v.field_id WHERE f.visible_on_card=1 AND f.archived=0 AND v.project_id=");
            query.push_bind(project_id).push(" AND v.issue_id IN (");
            let mut ids = query.separated(",");
            for item in &items {
                ids.push_bind(&item.id);
            }
            query.push(") ORDER BY f.name COLLATE NOCASE,f.id");
            for (issue, name, value) in query
                .build_query_as::<(String, String, Option<String>)>()
                .fetch_all(&mut **transaction)
                .await?
            {
                if let Some(value) = value {
                    fields.entry(issue).or_default().push((name, value));
                }
            }
        }
        Ok(BoardColumnPage {
            items,
            fields,
            labels,
            total_count,
            next_cursor,
        })
    }
}
