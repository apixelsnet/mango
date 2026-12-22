-- Signing in without a password: passkeys, and an account at the provider the server names.

-- A passkey's public half. `host` is the name Mango had in the browser that made it: the
-- browser offers it under that name only.
CREATE TABLE passkeys (
    id         INTEGER PRIMARY KEY,
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    credential TEXT NOT NULL UNIQUE,    -- its id, base64url
    key        BLOB NOT NULL,           -- SubjectPublicKeyInfo
    algorithm  INTEGER NOT NULL,        -- as COSE numbers them: -7 or -257
    counter    INTEGER NOT NULL,        -- of its uses, where the device counts them; else 0
    host       TEXT NOT NULL,
    name       TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    used_at    INTEGER
);

CREATE INDEX passkeys_user ON passkeys(user_id);

-- Who an account is at the provider: by the provider's own number for them, never by a
-- name or an email address, which can pass to someone else.
CREATE TABLE identities (
    user_id    INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    issuer     TEXT NOT NULL,
    subject    TEXT NOT NULL,
    name       TEXT NOT NULL,           -- shown to its holder only
    created_at INTEGER NOT NULL,
    UNIQUE (issuer, subject)
);
