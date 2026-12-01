ALTER TABLE denied_registration_domains RENAME TO registration_domain_rules;
ALTER TABLE registration_domain_rules ADD COLUMN action TEXT NOT NULL DEFAULT 'deny'
    CHECK(action IN ('deny','allow'));
