ALTER TABLE rooms ADD COLUMN mode text NOT NULL DEFAULT 'standard' CHECK (mode IN ('standard', 'cohost'));
ALTER TABLE broadcasts ADD COLUMN composite_key_hash bytea, ADD COLUMN composite_at timestamptz;

CREATE TABLE stage_members (
    id uuid PRIMARY KEY,
    broadcast_id uuid NOT NULL REFERENCES broadcasts (id),
    name text NOT NULL,
    secret_hash bytea NOT NULL,
    status text NOT NULL DEFAULT 'requested' CHECK (status IN ('requested', 'accepted', 'rejected', 'removed', 'left')),
    created_at timestamptz NOT NULL DEFAULT now(),
    -- Last time the guest was seen on stage; starts when the request is accepted
    seen_at timestamptz
);

CREATE INDEX stage_members_broadcast ON stage_members (broadcast_id);
ALTER TABLE stage_members ENABLE ROW LEVEL SECURITY;
