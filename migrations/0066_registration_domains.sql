CREATE TABLE denied_registration_domains (
    domain TEXT PRIMARY KEY NOT NULL CHECK(length(domain) BETWEEN 1 AND 253)
);
