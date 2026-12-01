ALTER TABLE signup_captcha ADD COLUMN protect_login INTEGER NOT NULL DEFAULT 0 CHECK(protect_login IN (0,1));
ALTER TABLE signup_captcha_changes ADD COLUMN protect_login INTEGER NOT NULL DEFAULT 0 CHECK(protect_login IN (0,1));
