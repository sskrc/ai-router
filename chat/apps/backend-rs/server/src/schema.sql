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
