ALTER TABLE signup_captcha_changes ADD COLUMN change_origin TEXT NOT NULL DEFAULT 'unknown' CHECK(change_origin IN ('unknown','cli','panel'));
ALTER TABLE signup_captcha_changes ADD COLUMN actor_user_id TEXT REFERENCES users(id) ON DELETE SET NULL;
