use sqlx::{Sqlite, Transaction};

/// An explicit DNS domain rule matches the domain and its subdomains.
pub fn normalize_domain(value: &str) -> Option<String> {
    let value = value.trim();
    let domain = value
        .strip_suffix('.')
        .unwrap_or(value)
        .to_ascii_lowercase();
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
    Ok(rule.is_some_and(|rule| rule.action == "deny"))
}

#[derive(sqlx::FromRow)]
pub struct DomainRule {
    pub domain: String,
    pub action: String,
    pub imported: bool,
}

/// The most specific explicit rule wins. Return its domain for diagnostics.
pub async fn matching_rule(
    tx: &mut Transaction<'_, Sqlite>,
    domain: &str,
) -> Result<Option<DomainRule>, sqlx::Error> {
    sqlx::query_as(
        "WITH RECURSIVE suffix(name) AS (
            VALUES(?) UNION ALL SELECT substr(name,instr(name,'.')+1)
            FROM suffix WHERE instr(name,'.')>0
        ), matches(domain,action,priority) AS (
            SELECT domain,action,1 FROM suffix JOIN registration_domain_rules ON domain=name
            UNION ALL SELECT domain,'deny',0 FROM suffix JOIN disposable_domains ON domain=name
        ) SELECT domain,action,priority=0 AS imported FROM matches
          ORDER BY priority DESC,length(domain) DESC LIMIT 1",
    )
    .bind(domain.trim_end_matches('.').to_ascii_lowercase())
    .fetch_optional(&mut **tx)
    .await
}

pub async fn import_list(
    pool: &sqlx::SqlitePool,
    file: &std::path::Path,
    version: &str,
) -> Result<usize, Box<dyn std::error::Error>> {
    use std::{collections::BTreeSet, io::Read};
    if version.is_empty()
        || version.len() > 80
        || !version
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return Err(
            "expected a version label with 1–80 letters, digits, dots, underscores or hyphens"
                .into(),
        );
    }
    let mut contents = String::new();
    const MAX_BYTES: u64 = 8 * 1024 * 1024;
    std::fs::File::open(file)?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut contents)?;
    if contents.len() as u64 > MAX_BYTES {
        return Err("domain list exceeds 8 MiB".into());
    }
    let mut domains = BTreeSet::new();
    for (index, line) in contents.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let domain = normalize_domain(line)
            .ok_or_else(|| format!("invalid domain at line {}", index + 1))?;
        domains.insert(domain);
    }
    let mut tx = crate::db::admitted_write(pool).await?;
    sqlx::query("DELETE FROM disposable_domains")
        .execute(&mut **tx)
        .await?;
    for domain in &domains {
        sqlx::query("INSERT INTO disposable_domains(domain) VALUES(?)")
            .bind(domain)
            .execute(&mut **tx)
            .await?;
    }
    sqlx::query("INSERT INTO disposable_list_state(id,version) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET version=excluded.version").bind(version).execute(&mut **tx).await?;
    tx.commit().await?;
    Ok(domains.len())
}

#[cfg(test)]
mod tests {
    use super::normalize_domain;

    #[test]
    fn accepts_one_dns_root_dot_but_rejects_empty_labels() {
        assert_eq!(
            normalize_domain(" EXAMPLE.test. ").as_deref(),
            Some("example.test")
        );
        for invalid in ["a..example.test", "example.test..", ".example.test", "."] {
            assert_eq!(normalize_domain(invalid), None);
        }
    }
}
