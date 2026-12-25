CREATE TABLE messages (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    broadcast_id uuid NOT NULL REFERENCES broadcasts (id),
    user_id uuid REFERENCES users (id) ON DELETE SET NULL,
    -- A copy, so messages of deleted users still read well
    username text NOT NULL,
    text text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX messages_broadcast ON messages (broadcast_id, id);
CREATE INDEX messages_user ON messages (user_id);
CREATE INDEX messages_created ON messages (created_at);

CREATE TABLE mutes (
    room_id uuid NOT NULL REFERENCES rooms (id),
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (room_id, user_id)
);
CREATE INDEX mutes_user ON mutes (user_id);

ALTER TABLE messages ENABLE ROW LEVEL SECURITY;
ALTER TABLE mutes ENABLE ROW LEVEL SECURITY;
