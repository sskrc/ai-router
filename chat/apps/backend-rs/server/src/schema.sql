-- The chat server's database: the one schema this build has (chat.db).
-- Nothing carries a file across a change of it: `db::open` stops on a file
-- made with another schema, and the operator deletes it
-- (chat-product-split-2026-11-07.md section 4). The tokens live here and not in
-- the TOML file: the admin CLI writes them while the server runs.

-- A token of the chat. The token itself is never kept, only the SHA-256 of it;
-- `id` is what the CLI names it by. A revoked token stays as a row, so the
-- list says what was revoked and when.
CREATE TABLE tokens (
    id           TEXT PRIMARY KEY,
    name         TEXT NOT NULL,
    hash         TEXT NOT NULL UNIQUE,
    -- The token's `Policy`, as JSON.
    policy       TEXT NOT NULL,
    -- The AI-Router token the token's turns call AI-Router with (section 2 of the
    -- plan). A secret the server sends, so it is kept as it is given: the file
    -- is the server's user's alone. None: not bound yet.
    router_token TEXT,
    -- Milliseconds since the epoch.
    created_at   INTEGER NOT NULL,
    revoked_at   INTEGER
) WITHOUT ROWID;

-- A name is the operator's handle on a token: one live token has it.
CREATE UNIQUE INDEX tokens_live_name ON tokens(name) WHERE revoked_at IS NULL;

-- A card waiting for a click: what a turn asked the user to approve, which
-- outlives the turn and a restart. `id` is the card's operation id; `owner` is
-- the token (and the end user the caller named), and nobody else takes the
-- card. The server runs what is stored here, never what a click carries.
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

-- A file of the chat's (chat-product-split-2026-11-07.md section 4): what a
-- caller uploaded and what a turn's tools made, kept for a while and read by
-- `chat:<id>`. `owner` is the holder (the token, or the token and the end user
-- named), and nobody else reads, lists or removes it; `token` is the token's
-- id, whose room counts every holder of the token together. The bytes are in
-- the store's directory under `blob`, a name made of the holder and the content
-- (`files::blob_of`): one copy for the same content of one holder, never shared
-- with another holder.
CREATE TABLE files (
    id         TEXT PRIMARY KEY,
    owner      TEXT NOT NULL,
    token      TEXT NOT NULL,
    blob       TEXT NOT NULL,
    -- The SHA-256 of the content, in hex.
    sha256     TEXT NOT NULL,
    bytes      INTEGER NOT NULL,
    -- The name to show (the last part of what the caller called it); never a path.
    name       TEXT NOT NULL,
    mime       TEXT NOT NULL,
    -- `image`, `audio`, `video`, `text` or `document`.
    kind       TEXT NOT NULL,
    -- `upload` (the caller's) or `output` (what a tool made).
    origin     TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE INDEX files_owner ON files(owner, created_at);
CREATE INDEX files_token ON files(token);
CREATE INDEX files_blob ON files(blob);
CREATE INDEX files_expiry ON files(expires_at);

-- A copy in the store's directory: whose (one holder's: the copies are never
-- shared between holders), how large, and how many files hold it. A file's row
-- and its copy's count are written in one transaction; the copy goes when the
-- count does (after the transaction is committed).
CREATE TABLE blobs (
    blob  TEXT PRIMARY KEY,
    owner TEXT NOT NULL,
    token TEXT NOT NULL,
    bytes INTEGER NOT NULL,
    refs  INTEGER NOT NULL
) WITHOUT ROWID;

CREATE INDEX blobs_owner ON blobs(owner);
CREATE INDEX blobs_token ON blobs(token);

-- What the copies hold in all, changed with them: what a write is held to (`[files]
-- total_mb`) without counting every copy. One row; counted again from the files
-- when the store opens.
CREATE TABLE files_held (
    one   INTEGER PRIMARY KEY CHECK (one = 1),
    bytes INTEGER NOT NULL
);

INSERT INTO files_held (one, bytes) VALUES (1, 0);
