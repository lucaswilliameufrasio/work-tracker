use super::{Content, MailError, MailSenderStore};
use crate::{
    auth::time::format_timestamp, http::browser_session::BrowserOrigin,
    organization_timezone::OrganizationTimezone,
};
use chrono::{DateTime, TimeDelta, Utc};
use serde_json::json;
use sqlx::FromRow;

#[derive(FromRow)]
struct Activity {
    address: String,
    project_id: String,
    project_name: String,
    issue_key: String,
    issue_number: i64,
    title: String,
    kind: String,
    created_at: String,
}

impl MailSenderStore {
    pub async fn resume_activity(&self, origin: &BrowserOrigin) -> Result<(), MailError> {
        let pending:Vec<(String,String)>=sqlx::query_as("SELECT recipient_id,event_id FROM activity_email_delivery WHERE state='pending' ORDER BY event_id,recipient_id LIMIT 32").fetch_all(&self.pool).await?;
        for (user, event) in pending {
            self.dispatch_activity(&user, &event, origin, Utc::now())
                .await?;
        }
        Ok(())
    }
    async fn dispatch_activity(
        &self,
        user: &str,
        event: &str,
        origin: &BrowserOrigin,
        now: DateTime<Utc>,
    ) -> Result<(), MailError> {
        let mut tx = crate::db::admitted_write(&self.pool).await?;
        let claimed=sqlx::query("UPDATE activity_email_delivery SET state='unknown' WHERE recipient_id=? AND event_id=? AND state='pending'").bind(user).bind(event).execute(&mut **tx).await?;
        if claimed.rows_affected() == 0 {
            return Ok(());
        }
        let notice:Option<Activity>=sqlx::query_as("SELECT e.address,n.project_id,p.name AS project_name,p.project_key||'-'||n.issue_number AS issue_key,n.issue_number,n.title,n.kind,n.created_at
            FROM visible_activity_notifications n
            JOIN projects p ON p.id=n.project_id
            JOIN issues i ON i.id=n.issue_id
            JOIN users u ON u.id=n.recipient_id AND u.state='active'
            JOIN user_emails e ON e.user_id=u.id AND e.is_primary=1 AND e.confirmed_at IS NOT NULL
            JOIN activity_email_policy policy ON policy.category=n.kind AND policy.enabled=1
            WHERE n.recipient_id=? AND n.event_id=? AND n.created_at>? AND (n.kind!='assignment' OR i.assignee_user_id=n.recipient_id)
            AND NOT EXISTS(SELECT 1 FROM activity_email_opt_out o WHERE o.user_id=n.recipient_id AND o.category=n.kind)
            AND EXISTS(SELECT 1 FROM mail_sender WHERE id=1)")
            .bind(user).bind(event).bind(format_timestamp(now-TimeDelta::hours(24))).fetch_optional(&mut **tx).await?;
        let mut allowed = false;
        if let Some(activity) = &notice {
            let zone: String = sqlx::query_scalar("SELECT timezone FROM organizations WHERE id=1")
                .fetch_one(&mut **tx)
                .await?;
            let zone =
                OrganizationTimezone::parse(&zone).map_err(|_| MailError::InvalidConfiguration)?;
            let day = zone.local_date(now).to_string();
            let created = DateTime::parse_from_rfc3339(&activity.created_at)
                .map_err(|_| MailError::InvalidConfiguration)?;
            let source_day = zone.local_date(created.to_utc()).to_string();
            let count=sqlx::query("INSERT INTO activity_email_usage(local_day,attempts) SELECT ?,1 WHERE
                (SELECT COALESCE(MAX(attempts),0) FROM activity_email_usage WHERE local_day IN (?,?)) < (SELECT daily_limit FROM activity_email_budget WHERE id=1)
                ON CONFLICT(local_day) DO UPDATE SET attempts=attempts+1").bind(&day).bind(&source_day).bind(&day).execute(&mut **tx).await?;
            allowed = count.rows_affected() == 1;
        }
        if !allowed {
            let state = if notice.is_some() {
                "over_budget"
            } else {
                "canceled"
            };
            sqlx::query(
                "UPDATE activity_email_delivery SET state=? WHERE recipient_id=? AND event_id=?",
            )
            .bind(state)
            .bind(user)
            .bind(event)
            .execute(&mut **tx)
            .await?;
        }
        tx.commit().await?;
        let Some(activity) = notice.filter(|_| allowed) else {
            return Ok(());
        };
        let link = format!(
            "{}/projects/{}/issues/{}",
            origin.as_str(),
            activity.project_id,
            activity.issue_number
        );
        let kind = if activity.kind == "assignment" {
            "Atribuição"
        } else {
            "Comentário"
        };
        let subject = format!("{kind} · {}", activity.issue_key);
        let content = Content {
            subject: subject.clone(),
            text: format!(
                "{}\n{subject}: {}\n{link}",
                activity.project_name, activity.title
            ),
            template: Some("puxiri.activity"),
            variables: json!({"project_name":activity.project_name,"issue_key":activity.issue_key,"title":activity.title,"kind":kind,"issue_url":link}),
        };
        let key = format!("activity-{event}-{user}");
        let state = match self.send_message(&activity.address, &key, content).await {
            Ok(_) => "accepted",
            Err(MailError::Rejected) => "rejected",
            Err(_) => "unknown",
        };
        let mut tx = crate::db::admitted_write(&self.pool).await?;
        sqlx::query("UPDATE activity_email_delivery SET state=? WHERE recipient_id=? AND event_id=? AND state='unknown'").bind(state).bind(user).bind(event).execute(&mut **tx).await?;
        tx.commit().await?;
        Ok(())
    }
}
