CREATE TABLE users (
    id uuid PRIMARY KEY,
    -- Stored in lower case
    username text NOT NULL UNIQUE,
    password_hash text NOT NULL,
    role text NOT NULL CHECK (role IN ('viewer', 'streamer', 'admin')),
    created_at timestamptz NOT NULL DEFAULT now()
);
ALTER TABLE users ENABLE ROW LEVEL SECURITY;

-- Sessions of the former fixed account belong to no user
DELETE FROM sessions;
ALTER TABLE sessions
    DROP COLUMN username,
    ADD COLUMN user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE;
CREATE INDEX sessions_user ON sessions (user_id);

-- Rooms of a deleted user stay, and only admins can manage them
ALTER TABLE rooms ADD COLUMN owner_id uuid REFERENCES users (id) ON DELETE SET NULL;
CREATE INDEX rooms_owner ON rooms (owner_id);
