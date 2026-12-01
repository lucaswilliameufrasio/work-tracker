ALTER TABLE signup_captcha ADD COLUMN protect_signup INTEGER NOT NULL DEFAULT 1 CHECK(protect_signup IN (0,1));
ALTER TABLE previous_captcha ADD COLUMN protect_signup INTEGER NOT NULL DEFAULT 1 CHECK(protect_signup IN (0,1));
ALTER TABLE signup_captcha_changes ADD COLUMN protect_signup INTEGER NOT NULL DEFAULT 1 CHECK(protect_signup IN (0,1));
UPDATE signup_captcha_changes SET protect_signup=0 WHERE action='disable';
