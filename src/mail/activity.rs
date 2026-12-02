use super::{Content, MailError, MailSenderStore};
use crate::{
    auth::time::format_timestamp, http::browser_session::BrowserOrigin,
    organization_timezone::OrganizationTimezone,
};
use chrono::{DateTime, TimeDelta, Utc};
use serde_json::json;
use sqlx::FromRow;

const ACTIVITY_EMAIL_LIFETIME: TimeDelta = TimeDelta::hours(24);

#[derive(FromRow)]
struct Activity {
    english: bool,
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
    pub async fn pending_retries_on_previous_senders(&self) -> Result<i64, MailError> {
        Ok(sqlx::query_scalar("SELECT count(*) FROM activity_email_delivery
            WHERE state='pending' AND attempts>0 AND sender_revision < (SELECT max(revision) FROM mail_sender_revisions)")
            .fetch_one(&self.pool).await?)
    }
    pub async fn resume_activity(&self, origin: &BrowserOrigin) -> Result<(), MailError> {
        let pending:Vec<(String,String)>=sqlx::query_as("SELECT recipient_id,event_id FROM activity_email_delivery WHERE state='pending' AND next_attempt_at<=? ORDER BY next_attempt_at,event_id,recipient_id LIMIT 32").bind(format_timestamp(Utc::now())).fetch_all(&self.pool).await?;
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
        let claimed:Option<(i64,Option<i64>)>=sqlx::query_as("UPDATE activity_email_delivery SET state='unknown',sender_revision=COALESCE(sender_revision,(SELECT MAX(revision) FROM mail_sender_revisions)) WHERE recipient_id=? AND event_id=? AND state='pending' AND next_attempt_at<=? RETURNING attempts,sender_revision").bind(user).bind(event).bind(format_timestamp(now)).fetch_optional(&mut **tx).await?;
        let Some((attempts, revision)) = claimed else {
            return Ok(());
        };
        let notice:Option<Activity>=sqlx::query_as("SELECT org.locale='en' AS english,e.address,n.project_id,p.name AS project_name,p.project_key||'-'||n.issue_number AS issue_key,n.issue_number,n.title,n.kind,n.created_at
            FROM visible_activity_notifications n
            JOIN organizations org ON org.id=1
            JOIN projects p ON p.id=n.project_id
            JOIN issues i ON i.id=n.issue_id
            JOIN users u ON u.id=n.recipient_id AND u.state='active'
            JOIN user_emails e ON e.user_id=u.id AND e.is_primary=1 AND e.confirmed_at IS NOT NULL
            JOIN activity_email_policy policy ON policy.category=n.kind AND policy.enabled=1
            WHERE n.recipient_id=? AND n.event_id=? AND n.created_at>?
            AND (i.assignee_user_id=n.recipient_id OR (n.kind='comment' AND i.creator_user_id=n.recipient_id))
            AND NOT EXISTS(SELECT 1 FROM activity_email_opt_out o WHERE o.user_id=n.recipient_id AND o.category=n.kind)
            AND NOT EXISTS(SELECT 1 FROM blocked_mail_addresses b WHERE b.address_key=e.address_key)
            AND EXISTS(SELECT 1 FROM mail_sender WHERE id=1)")
            .bind(user).bind(event).bind(format_timestamp(now-ACTIVITY_EMAIL_LIFETIME)).fetch_optional(&mut **tx).await?;
        let created_at = notice
            .as_ref()
            .map(|activity| DateTime::parse_from_rfc3339(&activity.created_at))
            .transpose()
            .map_err(|_| MailError::InvalidConfiguration)?
            .map(|created| created.to_utc());
        let mut allowed = false;
        let mut budget_recheck = now;
        if let Some(created_at) = created_at {
            let zone: String = sqlx::query_scalar("SELECT timezone FROM organizations WHERE id=1")
                .fetch_one(&mut **tx)
                .await?;
            let zone =
                OrganizationTimezone::parse(&zone).map_err(|_| MailError::InvalidConfiguration)?;
            let day = zone.local_date(now).to_string();
            let source_day = if attempts == 0 {
                zone.local_date(created_at).to_string()
            } else {
                day.clone()
            };
            let count=sqlx::query("INSERT INTO activity_email_usage(local_day,attempts) SELECT ?,1 WHERE
                (SELECT COALESCE(MAX(attempts),0) FROM activity_email_usage WHERE local_day IN (?,?)) < (SELECT daily_limit FROM activity_email_budget WHERE id=1)
                ON CONFLICT(local_day) DO UPDATE SET attempts=attempts+1").bind(&day).bind(&source_day).bind(&day).execute(&mut **tx).await?;
            allowed = count.rows_affected() == 1;
            if !allowed && attempts > 0 {
                let expires = created_at + ACTIVITY_EMAIL_LIFETIME;
                budget_recheck = zone
                    .next_local_day_start(now)
                    .unwrap_or(expires)
                    .min(expires);
            }
        }
        if !allowed {
            let state = if notice.is_some() && attempts > 0 {
                "pending"
            } else if notice.is_some() {
                "over_budget"
            } else {
                "canceled"
            };
            sqlx::query(
                "UPDATE activity_email_delivery SET state=?, next_attempt_at=? WHERE recipient_id=? AND event_id=?",
            )
            .bind(state)
            .bind(format_timestamp(budget_recheck))
            .bind(user)
            .bind(event)
            .execute(&mut **tx)
            .await?;
        } else {
            sqlx::query("UPDATE activity_email_delivery SET attempts=attempts+1 WHERE recipient_id=? AND event_id=?").bind(user).bind(event).execute(&mut **tx).await?;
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
        let kind = match (activity.english, activity.kind.as_str()) {
            (true, "assignment") => "Assignment",
            (false, "assignment") => "Atribuição",
            (true, _) => "Comment",
            (false, _) => "Comentário",
        };
        let subject = format!("{kind} · {}", activity.issue_key);
        let content = Content {
            locale: if activity.english { "en" } else { "pt-BR" },
            subject: subject.clone(),
            text: format!(
                "{}\n{subject}: {}\n{link}",
                activity.project_name, activity.title
            ),
            template: Some("puxiri.activity"),
            variables: json!({"project_name":activity.project_name,"issue_key":activity.issue_key,"title":activity.title,"kind":kind,"issue_url":link}),
        };
        let key = format!("activity-{event}-{user}");
        let mut next = now;
        let mut message_id = None;
        let state = match self
            .send_message(revision, &activity.address, &key, content)
            .await
        {
            Ok(receipt) => {
                message_id = Some(receipt.provider_message_id);
                "accepted"
            }
            Err(MailError::Temporary { retry_after }) if attempts < 4 => {
                if let Some(retry_at) = created_at.and_then(|created| {
                    activity_retry_at(created, Utc::now(), retry_after, attempts)
                }) {
                    next = retry_at;
                    "pending"
                } else {
                    "rejected"
                }
            }
            Err(MailError::Temporary { .. }) => "rejected",
            Err(MailError::Rejected) => "rejected",
            Err(_) => "unknown",
        };
        let mut tx = crate::db::admitted_write(&self.pool).await?;
        if let (Some(revision), Some(message_id)) = (revision, message_id) {
            Self::record_receipt(&mut tx, revision, &message_id, &activity.address).await?;
        }
        sqlx::query("UPDATE activity_email_delivery SET state=?,next_attempt_at=? WHERE recipient_id=? AND event_id=? AND state='unknown'").bind(state).bind(format_timestamp(next)).bind(user).bind(event).execute(&mut **tx).await?;
        tx.commit().await?;
        Ok(())
    }
}

fn activity_retry_at(
    created_at: DateTime<Utc>,
    now: DateTime<Utc>,
    retry_after: u64,
    previous_attempts: i64,
) -> Option<DateTime<Utc>> {
    let delay = retry_after.max(60_u64 << previous_attempts);
    if delay >= ACTIVITY_EMAIL_LIFETIME.num_seconds() as u64 {
        return None;
    }
    let retry_at = now + TimeDelta::seconds(delay as i64);
    (retry_at < created_at + ACTIVITY_EMAIL_LIFETIME).then_some(retry_at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throttled_delivery_retries_only_before_the_notice_expires() {
        let created = Utc::now();
        let now = created + TimeDelta::hours(23);
        assert_eq!(
            activity_retry_at(created, now, 120, 2),
            Some(now + TimeDelta::seconds(240))
        );
        assert_eq!(activity_retry_at(created, now, 3600, 0), None);
        assert_eq!(activity_retry_at(created, now, u64::MAX, 0), None);
    }
}
