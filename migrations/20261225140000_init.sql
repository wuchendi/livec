CREATE TABLE users (
    id uuid PRIMARY KEY,
    -- Stored in lower case, except of guests
    username text NOT NULL,
    password_hash text,
    -- A guest has no account and belongs to one meeting
    role text NOT NULL CHECK (role IN ('guest', 'viewer', 'streamer', 'admin')),
    created_at timestamptz NOT NULL DEFAULT now(),
    banned_at timestamptz,
    CHECK ((role = 'guest') = (password_hash IS NULL))
);
CREATE UNIQUE INDEX users_name ON users (username) WHERE role <> 'guest';

CREATE TABLE sessions (
    token_hash bytea PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    expires_at timestamptz NOT NULL
);
CREATE INDEX sessions_user ON sessions (user_id);

-- Every room and every session of a meeting has one, with its own id
CREATE TABLE chats (
    id uuid PRIMARY KEY
);

CREATE TABLE rooms (
    id uuid PRIMARY KEY REFERENCES chats (id),
    -- Rooms of a deleted user stay, and only admins can manage them
    owner_id uuid REFERENCES users (id) ON DELETE SET NULL,
    name text NOT NULL,
    mode text NOT NULL CHECK (mode IN ('standard', 'cohost')),
    description text NOT NULL,
    -- How long people wait between two messages; 0 for no pause
    chat_pause_seconds integer NOT NULL DEFAULT 0 CHECK (chat_pause_seconds BETWEEN 0 AND 300),
    access text NOT NULL DEFAULT 'open' CHECK (access IN ('open', 'password', 'private')),
    password_hash text,
    -- Missing until the streamer asks for a key
    stream_key_hash bytea,
    -- When the next broadcast is announced for; the announcement stays here until something replaces or ends it
    announced_for timestamptz,
    announcement text NOT NULL DEFAULT '',
    -- Nobody needs the reminder any more
    is_reminded boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    -- Deleted rooms keep their row because broadcasts refer to them
    deleted_at timestamptz,
    CHECK ((access = 'password') = (password_hash IS NOT NULL))
);
CREATE INDEX rooms_owner ON rooms (owner_id);

-- Who may enter a private room; kept while the room has another access
CREATE TABLE room_invitations (
    room_id uuid NOT NULL REFERENCES rooms (id),
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (room_id, user_id)
);
CREATE INDEX room_invitations_user ON room_invitations (user_id);

-- Covers that hosts chose, as JPEG; deleted with their room
CREATE TABLE room_covers (
    room_id uuid PRIMARY KEY REFERENCES rooms (id),
    -- Another one for each picture
    version uuid NOT NULL,
    picture bytea NOT NULL
);

CREATE TABLE broadcasts (
    id uuid PRIMARY KEY,
    room_id uuid NOT NULL REFERENCES rooms (id),
    -- A copy of the room's owner, for the limit of one active broadcast
    owner_id uuid REFERENCES users (id) ON DELETE SET NULL,
    status text NOT NULL DEFAULT 'ready' CHECK (status IN ('ready', 'live', 'interrupted', 'ended')),
    publisher_id text,
    publisher_at timestamptz,
    composite_key_hash bytea,
    composite_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    live_at timestamptz,
    interrupted_at timestamptz,
    ended_at timestamptz,
    end_reason text CHECK (end_reason IN ('stopped', 'forced', 'never_started', 'publisher_lost'))
);
CREATE UNIQUE INDEX broadcasts_one_active ON broadcasts (room_id) WHERE status <> 'ended';
CREATE UNIQUE INDEX broadcasts_one_active_per_owner ON broadcasts (owner_id) WHERE status <> 'ended';
CREATE INDEX broadcasts_owner ON broadcasts (owner_id);
CREATE INDEX broadcasts_latest ON broadcasts (room_id, created_at DESC);

-- The audience in each minute of a broadcast, counted from live_at; minutes in which the service was down are missing
CREATE TABLE broadcast_minutes (
    broadcast_id uuid NOT NULL REFERENCES broadcasts (id),
    minute integer NOT NULL,
    -- Most people online at once
    peak integer NOT NULL,
    -- Time that all people together watched
    watched_ms bigint NOT NULL,
    PRIMARY KEY (broadcast_id, minute)
);

-- Single-use credentials for publishing from a browser
CREATE TABLE whip_credentials (
    hash bytea PRIMARY KEY,
    broadcast_id uuid NOT NULL REFERENCES broadcasts (id),
    expires_at timestamptz NOT NULL
);

CREATE TABLE stage_members (
    id uuid PRIMARY KEY,
    broadcast_id uuid NOT NULL REFERENCES broadcasts (id),
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    status text NOT NULL DEFAULT 'requested' CHECK (status IN ('requested', 'accepted', 'rejected', 'removed', 'left')),
    created_at timestamptz NOT NULL DEFAULT now(),
    -- Last time the guest was seen on stage; starts when the request is accepted
    seen_at timestamptz
);
CREATE INDEX stage_members_broadcast ON stage_members (broadcast_id);
CREATE INDEX stage_members_user ON stage_members (user_id);
CREATE UNIQUE INDEX stage_members_one_active ON stage_members (broadcast_id, user_id) WHERE status IN ('requested', 'accepted');

-- A name and a link. A meeting outlives its sessions
CREATE TABLE meetings (
    id uuid PRIMARY KEY,
    -- Meetings of a deleted user stay, and only admins can manage them
    creator_id uuid REFERENCES users (id) ON DELETE SET NULL,
    name text NOT NULL,
    password_hash text,
    created_at timestamptz NOT NULL DEFAULT now(),
    -- Deleted meetings keep their row because sessions refer to them
    deleted_at timestamptz
);
CREATE INDEX meetings_creator ON meetings (creator_id);

-- What a browser proves with that it is a guest of the meeting
CREATE TABLE guests (
    token_hash bytea PRIMARY KEY,
    user_id uuid NOT NULL UNIQUE REFERENCES users (id) ON DELETE CASCADE,
    meeting_id uuid NOT NULL REFERENCES meetings (id)
);
CREATE INDEX guests_meeting ON guests (meeting_id);

-- From the first person who joins until the end for all. Who changes one, or its stays, locks the row of the meeting
CREATE TABLE meeting_sessions (
    id uuid PRIMARY KEY REFERENCES chats (id),
    meeting_id uuid NOT NULL REFERENCES meetings (id),
    -- Missing while nobody is there
    host_id uuid REFERENCES users (id) ON DELETE SET NULL,
    is_locked boolean NOT NULL DEFAULT false,
    -- Who may share the screen, and when that was claimed or the screen last seen
    screen_id uuid REFERENCES users (id) ON DELETE SET NULL,
    screen_at timestamptz,
    -- Since when nobody is there
    empty_at timestamptz,
    started_at timestamptz NOT NULL DEFAULT now(),
    ended_at timestamptz
);
CREATE INDEX meeting_sessions_meeting ON meeting_sessions (meeting_id);
CREATE INDEX meeting_sessions_host ON meeting_sessions (host_id);
CREATE INDEX meeting_sessions_screen ON meeting_sessions (screen_id);
CREATE UNIQUE INDEX meeting_sessions_one_open ON meeting_sessions (meeting_id) WHERE ended_at IS NULL;

-- A person in a session, from joining until leaving
CREATE TABLE meeting_stays (
    id uuid PRIMARY KEY,
    session_id uuid NOT NULL REFERENCES meeting_sessions (id),
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    status text NOT NULL DEFAULT 'present' CHECK (status IN ('present', 'left', 'removed')),
    joined_at timestamptz NOT NULL,
    -- Last time that the person was connected; starts with joining
    seen_at timestamptz NOT NULL
);
CREATE INDEX meeting_stays_session ON meeting_stays (session_id);
CREATE INDEX meeting_stays_user ON meeting_stays (user_id);
CREATE UNIQUE INDEX meeting_stays_one_present ON meeting_stays (session_id, user_id) WHERE status = 'present';

-- The result of recording a broadcast; a row appears when its files were processed
CREATE TABLE recordings (
    broadcast_id uuid PRIMARY KEY REFERENCES broadcasts (id),
    -- Missing when no usable file was found
    duration_ms bigint,
    created_at timestamptz NOT NULL DEFAULT now(),
    deleted_at timestamptz
);

-- Cut from a replay and deleted with it. Those without a result wait to be made
CREATE TABLE clips (
    id uuid PRIMARY KEY,
    broadcast_id uuid NOT NULL REFERENCES recordings (broadcast_id),
    name text NOT NULL,
    -- The wanted range of the replay; the clip begins and ends at keyframes around it
    start_ms bigint NOT NULL,
    end_ms bigint NOT NULL,
    -- Missing until it is made
    duration_ms bigint,
    is_failed boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX clips_broadcast ON clips (broadcast_id);

CREATE TABLE messages (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    chat_id uuid NOT NULL REFERENCES chats (id),
    -- The others mark where a broadcast went live or ended; they have no user and no text
    kind text NOT NULL DEFAULT 'message' CHECK (kind IN ('message', 'live', 'ended')),
    user_id uuid REFERENCES users (id) ON DELETE SET NULL,
    -- A copy, so messages of deleted users still read well
    username text NOT NULL DEFAULT '',
    text text NOT NULL DEFAULT '',
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX messages_chat ON messages (chat_id, id);
CREATE INDEX messages_user ON messages (user_id);
CREATE INDEX messages_created ON messages (created_at);

CREATE TABLE mutes (
    chat_id uuid NOT NULL REFERENCES chats (id),
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (chat_id, user_id)
);
CREATE INDEX mutes_user ON mutes (user_id);

-- Texts of users must not contain them
CREATE TABLE blocked_words (
    word text COLLATE "C" PRIMARY KEY
);

-- What users told the admins. Names and texts are copies, so reports still read well after everything else is gone.
CREATE TABLE reports (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    created_at timestamptz NOT NULL DEFAULT now(),
    kind text NOT NULL CHECK (kind IN ('room', 'meeting', 'message', 'user')),
    chat_id uuid NOT NULL REFERENCES chats (id),
    -- Name of the room or meeting
    room text NOT NULL,
    -- The reported person, or the author of the reported message
    user_id uuid REFERENCES users (id) ON DELETE SET NULL,
    username text,
    -- No reference, because messages are deleted
    message_id bigint,
    message text,
    reporter_id uuid REFERENCES users (id) ON DELETE SET NULL,
    reporter text NOT NULL,
    reason text NOT NULL,
    settled_at timestamptz,
    -- Username of the admin
    settled_by text,
    outcome text CHECK (outcome IN ('acted', 'dismissed')),
    CHECK ((settled_at IS NULL) = (settled_by IS NULL) AND (settled_at IS NULL) = (outcome IS NULL))
);
CREATE INDEX reports_created ON reports (created_at);
CREATE INDEX reports_user ON reports (user_id);
CREATE INDEX reports_reporter ON reports (reporter_id);

-- Texts are copies, so entries still read well after a user or room changes
CREATE TABLE audit_log (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    created_at timestamptz NOT NULL DEFAULT now(),
    -- Missing for what the service did by itself, and for refused sign-ins
    actor text,
    actor_role text,
    -- Kind and event, such as room.create
    action text NOT NULL,
    room_id uuid,
    -- Missing for rooms; a meeting has its name and creator in the next columns
    meeting_id uuid,
    room text,
    room_owner text,
    ip text,
    user_agent text,
    request_id uuid,
    detail jsonb
);
CREATE INDEX audit_log_created ON audit_log (created_at);

-- Where events are sent
CREATE TABLE notification_channels (
    id uuid PRIMARY KEY,
    kind text NOT NULL CHECK (kind IN ('webhook', 'telegram', 'browser')),
    -- Address of a webhook, or id of a Telegram chat; empty for browsers
    target text NOT NULL,
    -- Key of a webhook, or token of a Telegram bot; not encrypted
    secret text,
    -- List of names, such as broadcast.live
    events jsonb NOT NULL,
    is_active boolean NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

-- What was sent. The receiver is a copy, so that entries outlive the channel.
CREATE TABLE notification_deliveries (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    created_at timestamptz NOT NULL DEFAULT now(),
    kind text NOT NULL,
    target text NOT NULL,
    event text NOT NULL,
    text text NOT NULL,
    duration_ms integer NOT NULL,
    status_code integer,
    -- Code of the reason; missing when the event arrived
    error text
);
CREATE INDEX notification_deliveries_created ON notification_deliveries (created_at);

-- Hosted PostgreSQL may expose tables through a data API; without policies only the owner has access
ALTER TABLE users ENABLE ROW LEVEL SECURITY;
ALTER TABLE sessions ENABLE ROW LEVEL SECURITY;
ALTER TABLE chats ENABLE ROW LEVEL SECURITY;
ALTER TABLE rooms ENABLE ROW LEVEL SECURITY;
ALTER TABLE room_invitations ENABLE ROW LEVEL SECURITY;
ALTER TABLE room_covers ENABLE ROW LEVEL SECURITY;
ALTER TABLE broadcasts ENABLE ROW LEVEL SECURITY;
ALTER TABLE broadcast_minutes ENABLE ROW LEVEL SECURITY;
ALTER TABLE whip_credentials ENABLE ROW LEVEL SECURITY;
ALTER TABLE stage_members ENABLE ROW LEVEL SECURITY;
ALTER TABLE meetings ENABLE ROW LEVEL SECURITY;
ALTER TABLE meeting_sessions ENABLE ROW LEVEL SECURITY;
ALTER TABLE meeting_stays ENABLE ROW LEVEL SECURITY;
ALTER TABLE recordings ENABLE ROW LEVEL SECURITY;
ALTER TABLE clips ENABLE ROW LEVEL SECURITY;
ALTER TABLE messages ENABLE ROW LEVEL SECURITY;
ALTER TABLE mutes ENABLE ROW LEVEL SECURITY;
ALTER TABLE blocked_words ENABLE ROW LEVEL SECURITY;
ALTER TABLE reports ENABLE ROW LEVEL SECURITY;
ALTER TABLE audit_log ENABLE ROW LEVEL SECURITY;
ALTER TABLE notification_channels ENABLE ROW LEVEL SECURITY;
ALTER TABLE notification_deliveries ENABLE ROW LEVEL SECURITY;
