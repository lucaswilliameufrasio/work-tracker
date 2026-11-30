use super::IssueCreationError;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Row, Sqlite, Transaction};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Integer,
    Date,
    Boolean,
    SingleChoice,
    MultipleChoice,
}

impl FieldKind {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "text" => Some(Self::Text),
            "integer" => Some(Self::Integer),
            "date" => Some(Self::Date),
            "boolean" => Some(Self::Boolean),
            "single_choice" => Some(Self::SingleChoice),
            "multiple_choice" => Some(Self::MultipleChoice),
            _ => None,
        }
    }
}

pub type FieldValues = BTreeMap<String, Value>;

pub(crate) async fn store_values(
    tx: &mut Transaction<'_, Sqlite>,
    project: &str,
    issue: &str,
    submitted: &FieldValues,
    enforce_required: bool,
    history: Option<(&str, &str)>,
) -> Result<bool, IssueCreationError> {
    let fields=sqlx::query("SELECT f.id,f.kind,f.required,v.value_json FROM custom_fields f LEFT JOIN custom_field_values v ON v.project_id=f.project_id AND v.field_id=f.id AND v.issue_id=? WHERE f.project_id=? AND f.archived=0 ORDER BY f.id")
        .bind(issue).bind(project).fetch_all(&mut **tx).await?;
    let mut seen = 0;
    let mut changed = false;
    for field in fields {
        let id: String = field.try_get("id")?;
        let required = enforce_required && field.try_get::<bool, _>("required")?;
        let previous = field
            .try_get::<Option<String>, _>("value_json")?
            .map(|s| serde_json::from_str::<Value>(&s))
            .transpose()
            .map_err(|_| IssueCreationError::InvalidFieldValue)?;
        let Some(value) = submitted.get(&id) else {
            if required && previous.as_ref().is_none_or(empty_value) {
                return Err(IssueCreationError::InvalidFieldValue);
            }
            continue;
        };
        seen += 1;
        let kind = FieldKind::from_name(field.try_get("kind")?)
            .ok_or(IssueCreationError::InvalidFieldValue)?;
        let mut active = BTreeSet::new();
        if matches!(kind, FieldKind::SingleChoice | FieldKind::MultipleChoice) {
            let ids:Vec<String>=sqlx::query_scalar("SELECT id FROM custom_field_options WHERE project_id=? AND field_id=? AND archived=0").bind(project).bind(&id).fetch_all(&mut **tx).await?;
            active.extend(ids);
        }
        let next = normalize_value(kind, value, required, &active, previous.as_ref())
            .map_err(|_| IssueCreationError::InvalidFieldValue)?;
        if next == previous {
            continue;
        }
        changed = true;
        if let Some((actor, time)) = history {
            let structured = kind != FieldKind::Text;
            sqlx::query("INSERT INTO custom_field_history (id,project_id,issue_id,field_id,actor_user_id,occurred_at,before_json,after_json) VALUES (?,?,?,?,?,?,?,?)")
                .bind(uuid::Uuid::now_v7().to_string()).bind(project).bind(issue).bind(&id)
                .bind(actor).bind(time).bind(previous.as_ref().filter(|_|structured).map(Value::to_string))
                .bind(next.as_ref().filter(|_|structured).map(Value::to_string)).execute(&mut **tx).await?;
        }
        if let Some(next) = next {
            sqlx::query("INSERT INTO custom_field_values (project_id,issue_id,field_id,value_json) VALUES (?,?,?,?) ON CONFLICT(project_id,issue_id,field_id) DO UPDATE SET value_json=excluded.value_json")
                .bind(project).bind(issue).bind(&id).bind(next.to_string()).execute(&mut **tx).await?;
        } else {
            sqlx::query(
                "DELETE FROM custom_field_values WHERE project_id=? AND issue_id=? AND field_id=?",
            )
            .bind(project)
            .bind(issue)
            .bind(&id)
            .execute(&mut **tx)
            .await?;
        }
    }
    if seen != submitted.len() {
        return Err(IssueCreationError::InvalidFieldValue);
    }
    Ok(changed)
}

pub fn empty_value(v: &Value) -> bool {
    v.is_null()
        || v.as_str().is_some_and(|s| s.trim().is_empty())
        || v.as_array().is_some_and(Vec::is_empty)
}

/// Null clears an optional value. Archived choices may be retained, but
/// removing one prevents it from being selected again in a later edit.
pub fn normalize_value(
    kind: FieldKind,
    submitted: &Value,
    required: bool,
    active_options: &BTreeSet<String>,
    previous: Option<&Value>,
) -> Result<Option<Value>, &'static str> {
    if submitted.is_null() {
        return if required {
            Err("Required field")
        } else {
            Ok(None)
        };
    }
    match kind {
        FieldKind::Text => {
            let text = submitted.as_str().ok_or("Expected text")?;
            if text.chars().count() > 2000 {
                return Err("Text exceeds 2000 characters");
            }
            if required && text.trim().is_empty() {
                return Err("Required field");
            }
        }
        FieldKind::Integer => {
            // Decimal strings preserve all signed 64-bit values in browser clients.
            let text = submitted
                .as_str()
                .ok_or("Expected signed decimal integer")?;
            let parsed = text.parse::<i64>().map_err(|_| "Invalid integer")?;
            if parsed.to_string() != text {
                return Err("Invalid integer");
            }
        }
        FieldKind::Date => {
            let text = submitted.as_str().ok_or("Expected civil date")?;
            if text.len() != 10
                || NaiveDate::parse_from_str(text, "%Y-%m-%d")
                    .ok()
                    .is_none_or(|v| v.to_string() != text)
            {
                return Err("Invalid civil date");
            }
        }
        FieldKind::Boolean => {
            if !submitted.is_boolean() {
                return Err("Expected boolean");
            }
        }
        FieldKind::SingleChoice => {
            let id = submitted.as_str().ok_or("Expected option")?;
            if !active_options.contains(id) && previous != Some(submitted) {
                return Err("Unavailable option");
            }
        }
        FieldKind::MultipleChoice => {
            let choices = submitted.as_array().ok_or("Expected option list")?;
            if required && choices.is_empty() {
                return Err("Required field");
            }
            let mut ids = BTreeSet::new();
            let previous = previous.and_then(Value::as_array);
            for item in choices {
                let id = item.as_str().ok_or("Expected option")?;
                if !ids.insert(id) {
                    return Err("Duplicate option");
                }
                if !active_options.contains(id)
                    && !previous.is_some_and(|values| values.contains(item))
                {
                    return Err("Unavailable option");
                }
            }
            return Ok(Some(serde_json::json!(ids)));
        }
    }
    Ok(Some(submitted.clone()))
}
