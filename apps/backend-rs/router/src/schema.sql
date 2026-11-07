-- The AI-Router's database: the one schema this build has (router.db).
-- Nothing carries a file across a change of it: `db::open` stops on a file
-- made with another schema, and the operator deletes it (ai-router-2026-11-01.md
-- section 5). The tokens, the endpoint table and the bundles live here and
-- not in the TOML file: the admin CLI writes them while the server runs.

-- An access token. The token itself is never kept, only the SHA-256 of it;
-- `id` is what the CLI names it by. A revoked token stays as a row, so the
-- list says what was revoked and when.
CREATE TABLE tokens (
    id         TEXT PRIMARY KEY,
    name       TEXT NOT NULL,
    hash       TEXT NOT NULL UNIQUE,
    -- The token's `Policy`, as JSON.
    policy     TEXT NOT NULL,
    -- Milliseconds since the epoch.
    created_at INTEGER NOT NULL,
    revoked_at INTEGER
) WITHOUT ROWID;

-- A name is the operator's handle on a token: one live token has it.
CREATE UNIQUE INDEX tokens_live_name ON tokens(name) WHERE revoked_at IS NULL;

-- The endpoint table (`ai_router_core::config::AiEndpoint` rows), in the order the
-- operator wrote them. `body` is the whole row as JSON, key included; the
-- other columns are copies the queries use.
CREATE TABLE endpoints (
    position INTEGER PRIMARY KEY,
    id       TEXT NOT NULL UNIQUE,
    service  TEXT NOT NULL,
    url      TEXT NOT NULL,
    body     TEXT NOT NULL
);

-- A bundle (`ai_router_core::llm_bundles::ModelBundle`): LLM rows the admin declares
-- to be the same model, shown under one name. `members` is a JSON array of
-- endpoint ids, in the order they are tried.
CREATE TABLE bundles (
    id      TEXT PRIMARY KEY,
    label   TEXT,
    members TEXT NOT NULL
) WITHOUT ROWID;

-- A file kept for a token (ai-router-2026-11-01.md section 8): what a caller
-- uploaded to have the router work on it, and what a job made. `owner` is the
-- token (and, for a short token, its end user): nobody else reads the row. The
-- bytes are in the store's directory under `blob`, a name made of the holder
-- and the content (`files::blob_of`): one copy for the same content of one
-- holder, never shared with another holder.
CREATE TABLE files (
    id         TEXT PRIMARY KEY,
    owner      TEXT NOT NULL,
    blob       TEXT NOT NULL,
    -- The SHA-256 of the content, in hex.
    sha256     TEXT NOT NULL,
    bytes      INTEGER NOT NULL,
    name       TEXT NOT NULL,
    mime       TEXT NOT NULL,
    -- audio, video, image or text
    kind       TEXT NOT NULL,
    -- upload or output
    origin     TEXT NOT NULL,
    job_id     TEXT,
    -- Milliseconds since the epoch.
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE INDEX files_owner ON files(owner, created_at);
CREATE INDEX files_blob ON files(blob);
CREATE INDEX files_expiry ON files(expires_at);
-- The same content uploaded twice by one holder is one file.
CREATE UNIQUE INDEX files_owner_upload ON files(owner, sha256) WHERE origin = 'upload';

-- A copy in the store's directory: whose (one holder's: the copies are never
-- shared between holders), how large, and how many files hold it. A file's row
-- and its copy's count are written in one transaction; the copy goes when the
-- count does (after the transaction is committed).
CREATE TABLE blobs (
    blob  TEXT PRIMARY KEY,
    owner TEXT NOT NULL,
    bytes INTEGER NOT NULL,
    refs  INTEGER NOT NULL
) WITHOUT ROWID;

-- What the copies hold in all, changed with them: what a write is held to
-- (`[files] total_mb`) without counting every copy. One row; counted again from
-- the files when the store opens.
CREATE TABLE files_held (
    one   INTEGER PRIMARY KEY CHECK (one = 1),
    bytes INTEGER NOT NULL
);

INSERT INTO files_held (one, bytes) VALUES (1, 0);

-- What was made from a file's content, remembered by the content's hash so
-- the same file is not worked on twice: a transcript. One holder's own.
CREATE TABLE memos (
    owner      TEXT NOT NULL,
    kind       TEXT NOT NULL,
    key        TEXT NOT NULL,
    value      TEXT NOT NULL,
    bytes      INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    PRIMARY KEY (owner, kind, key)
) WITHOUT ROWID;

CREATE INDEX memos_created ON memos(created_at);

-- A job a token asked for (separation, upscale, music, cover). The state is
-- the router's own: the engine's job is the router's to follow, and a job
-- that was running when the router stopped is failed when it starts again.
CREATE TABLE jobs (
    id         TEXT PRIMARY KEY,
    owner      TEXT NOT NULL,
    kind       TEXT NOT NULL,
    -- queued, running, done or failed
    state      TEXT NOT NULL,
    progress   REAL,
    stage      TEXT,
    -- The code of why it failed.
    error      TEXT,
    -- A JSON array of the files it made: {file_id, name, mime_type, bytes}.
    outputs    TEXT NOT NULL,
    -- A JSON array of what it says of how it went (an output cut at its limit).
    warnings   TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE INDEX jobs_owner ON jobs(owner, created_at);

-- A card waiting for a click (ai-router-2026-11-01.md section 7): what a turn
-- asked the user to approve, which outlives the turn and a restart. `id` is the
-- card's operation id; `owner` is the token (and the end user the caller
-- named), and nobody else takes the card. The router runs what is stored
-- here, never what a click carries.
CREATE TABLE cards (
    id         TEXT PRIMARY KEY,
    owner      TEXT NOT NULL,
    -- The turn that made it.
    turn_id    TEXT,
    -- The card as JSON.
    body       TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE INDEX cards_owner ON cards(owner, created_at);
CREATE INDEX cards_expiry ON cards(expires_at);

-- What only the router knows: the key that signs short tokens (section 5,
-- `session_key`), and the one that seals what a caller holds for the router to
-- read back (`content_key`: the compatible API's web search results). Each is
-- made when it is first asked for, and never leaves this file.
CREATE TABLE secrets (
    name  TEXT PRIMARY KEY,
    value BLOB NOT NULL
) WITHOUT ROWID;
