CREATE TABLE rooms (
    id uuid PRIMARY KEY,
    name text NOT NULL,
    stream_key_hash bytea NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE broadcasts (
    id uuid PRIMARY KEY,
    room_id uuid NOT NULL REFERENCES rooms (id),
    status text NOT NULL DEFAULT 'ready' CHECK (status IN ('ready', 'live', 'interrupted', 'ended')),
    publisher_id text,
    publisher_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    live_at timestamptz,
    interrupted_at timestamptz,
    ended_at timestamptz,
    end_reason text
);

CREATE UNIQUE INDEX broadcasts_one_active ON broadcasts (room_id) WHERE status <> 'ended';
CREATE INDEX broadcasts_latest ON broadcasts (room_id, created_at DESC);

CREATE TABLE whip_credentials (
    hash bytea PRIMARY KEY,
    broadcast_id uuid NOT NULL REFERENCES broadcasts (id),
    expires_at timestamptz NOT NULL,
    used_at timestamptz
);
