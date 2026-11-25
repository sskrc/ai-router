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
    revoked_at INTEGER,
    -- Set while the admin has the token off for a time (disable-switches-2026-11-25.md):
    -- it is refused as a revoked one is, and taken back by clearing it. Last, so
    -- the column an operator adds by hand (`ALTER TABLE ... ADD COLUMN`) makes
    -- the same table.
    disabled_at INTEGER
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

-- What the admin has turned off for a time (disable-switches-2026-11-25.md):
-- a GPU group (`kind` 'group', the rows' `group`), a row ('row', its id) or a
-- bundle ('bundle', its id). A row is off when it, or its group, is here. A
-- name the table or the bundles no longer have is dropped when they are
-- replaced, and a row's follows its rename.
CREATE TABLE disabled (
    kind TEXT NOT NULL,
    name TEXT NOT NULL,
    PRIMARY KEY (kind, name)
) WITHOUT ROWID;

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

-- What only the router knows: the key that seals what a caller holds for the
-- router to read back (`content_key`: the compatible API's web search results).
-- It is made when it is first asked for, and never leaves this file.
CREATE TABLE secrets (
    name  TEXT PRIMARY KEY,
    value BLOB NOT NULL
) WITHOUT ROWID;

-- The latest benchmark of each endpoint row (`benchmark`, J6 of
-- admin-redesign-benchmark-multimodel-2026-11-16.md): one row per endpoint id.
-- `signature` is what the row was when it was measured (service, URL and
-- model): a row edited since is not the one that was measured, and its result
-- is dropped when it is next read. `result` is the `BenchResult` as JSON.
CREATE TABLE benchmarks (
    row_id      TEXT PRIMARY KEY,
    signature   TEXT NOT NULL,
    result      TEXT NOT NULL,
    -- Seconds since the epoch.
    measured_at INTEGER NOT NULL
) WITHOUT ROWID;

-- What a model was found to do when the admin tried it (`model_checks`,
-- model-checks-2026-11-25.md), by its kind, its server's URL (no slash at its
-- end) and its name; no key. Each part is kept when it is tried, with when:
-- how it thinks (`thinking`: toggle, always or none; `thinking_wire`, the way
-- that does it; `thinking_tries`, each way tried on and off, as JSON), whether
-- it reads an image (`images`, with what it answered), the window it ran in
-- once loaded (`context_length`), the depths that change how much it thinks
-- (`effort_levels`, on `effort_wire`; `effort_tries`, each depth asked for and
-- how much it thought, as JSON). A row that leaves these empty is read by them.
CREATE TABLE model_checks (
    service        TEXT NOT NULL,
    url            TEXT NOT NULL,
    model          TEXT NOT NULL,
    thinking       TEXT,
    thinking_wire  TEXT,
    thinking_tries TEXT,
    thinking_at    INTEGER,
    images         INTEGER,
    images_answer  TEXT,
    images_at      INTEGER,
    context_length INTEGER,
    context_at     INTEGER,
    effort_wire    TEXT,
    effort_levels  TEXT,
    effort_tries   TEXT,
    effort_at      INTEGER,
    PRIMARY KEY (service, url, model)
) WITHOUT ROWID;
