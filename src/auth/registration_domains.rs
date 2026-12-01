use sqlx::{Sqlite, Transaction};

/// An explicit DNS domain rule matches the domain and its subdomains.
pub fn normalize_domain(value: &str) -> Option<String> {
    let domain = value.trim().trim_end_matches('.').to_ascii_lowercase();
    if domain.len() > 253
        || domain.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
    {
        return None;
    }
    Some(domain)
}

pub(crate) async fn denied(
    tx: &mut Transaction<'_, Sqlite>,
    email_key: &str,
) -> Result<bool, sqlx::Error> {
    let Some((_, domain)) = email_key.rsplit_once('@') else {
        return Ok(true);
    };
    let rule = matching_rule(tx, domain).await?;
    Ok(rule.is_some_and(|(_, action)| action == "deny"))
}

/// The most specific explicit rule wins. Return its domain for diagnostics.
pub async fn matching_rule(
    tx: &mut Transaction<'_, Sqlite>,
    domain: &str,
) -> Result<Option<(String, String)>, sqlx::Error> {
    sqlx::query_as(
        "WITH RECURSIVE suffix(name) AS (
            VALUES(?) UNION ALL SELECT substr(name,instr(name,'.')+1)
            FROM suffix WHERE instr(name,'.')>0
        ) SELECT domain,action FROM suffix JOIN registration_domain_rules ON domain=name
          ORDER BY length(domain) DESC LIMIT 1",
    )
    .bind(domain.trim_end_matches('.').to_ascii_lowercase())
    .fetch_optional(&mut **tx)
    .await
}
