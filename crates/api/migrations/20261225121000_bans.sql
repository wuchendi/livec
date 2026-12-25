ALTER TABLE users ADD COLUMN banned_at timestamptz;

-- Finds the place of a banned or deleted user on a stage
ALTER TABLE stage_members ADD COLUMN user_id uuid REFERENCES users (id) ON DELETE SET NULL;
CREATE INDEX stage_members_user ON stage_members (user_id);
