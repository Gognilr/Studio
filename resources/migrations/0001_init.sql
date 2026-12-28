-- Schema v1 matching RustStudio-Plan/spec/ENGINE.md Section 1

CREATE TABLE IF NOT EXISTS schema_meta (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    schema_version INTEGER NOT NULL,
    updated_at TEXT NOT NULL
);

INSERT OR IGNORE INTO schema_meta (id, schema_version, updated_at)
VALUES (1, 1, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'));

CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    root_ref TEXT NOT NULL UNIQUE,
    source_sha TEXT NOT NULL,
    active_rev INTEGER NOT NULL,
    last_good_rev INTEGER,
    last_step TEXT NOT NULL DEFAULT 'intake',
    last_unit TEXT,
    updated_at TEXT NOT NULL,
    archived_at TEXT
);

CREATE TABLE IF NOT EXISTS revisions (
    project_id TEXT NOT NULL,
    rev INTEGER NOT NULL,
    parent_rev INTEGER,
    draft_seq INTEGER NOT NULL DEFAULT 0,
    source_sha TEXT NOT NULL,
    plan_sha TEXT,
    speaker_rev TEXT,
    engine_sha TEXT,
    state TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (project_id, rev),
    FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS speakers (
    speaker_id TEXT PRIMARY KEY,
    display_name TEXT NOT NULL,
    active_rev INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS speaker_revs (
    speaker_id TEXT NOT NULL,
    rev INTEGER NOT NULL,
    identity_ref TEXT NOT NULL,
    consent_state TEXT NOT NULL,
    consent_source_ref TEXT NOT NULL,
    reference_manifest_sha TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (speaker_id, rev),
    FOREIGN KEY (speaker_id) REFERENCES speakers(speaker_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS services (
    id TEXT PRIMARY KEY,
    provider TEXT NOT NULL,
    base_url TEXT NOT NULL,
    model_id TEXT NOT NULL,
    capabilities_json TEXT NOT NULL,
    credential_ref TEXT NOT NULL,
    rate_limit INTEGER,
    budget_config TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS jobs (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    rev INTEGER NOT NULL,
    kind TEXT NOT NULL,
    state TEXT NOT NULL,
    attempt INTEGER NOT NULL DEFAULT 1,
    dedup_key TEXT NOT NULL UNIQUE,
    cancel_mode TEXT,
    last_seq INTEGER NOT NULL DEFAULT 0,
    error_code TEXT,
    started_at TEXT NOT NULL,
    ended_at TEXT,
    FOREIGN KEY (project_id, rev) REFERENCES revisions(project_id, rev)
);

CREATE TABLE IF NOT EXISTS job_units (
    job_id TEXT NOT NULL,
    stage TEXT NOT NULL,
    unit_id TEXT NOT NULL,
    attempt INTEGER NOT NULL,
    ord INTEGER NOT NULL,
    input_sha TEXT NOT NULL,
    output_sha TEXT,
    state TEXT NOT NULL,
    relative_receipt TEXT,
    reason TEXT,
    PRIMARY KEY (job_id, stage, unit_id, attempt),
    FOREIGN KEY (job_id) REFERENCES jobs(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS events (
    job_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    project_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    event_type TEXT NOT NULL,
    safe_payload TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (job_id, seq),
    FOREIGN KEY (job_id) REFERENCES jobs(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_events_project_time ON events(project_id, created_at);

CREATE TABLE IF NOT EXISTS artifacts (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    rev INTEGER NOT NULL,
    role TEXT NOT NULL,
    unit_id TEXT,
    input_sha TEXT NOT NULL,
    file_sha TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    bytes INTEGER NOT NULL,
    state TEXT NOT NULL,
    FOREIGN KEY (project_id, rev) REFERENCES revisions(project_id, rev)
);

CREATE TABLE IF NOT EXISTS reviews (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    rev INTEGER NOT NULL,
    kind TEXT NOT NULL,
    target_id TEXT NOT NULL,
    target_sha TEXT NOT NULL,
    coverage_json TEXT NOT NULL,
    basis TEXT NOT NULL,
    outcome TEXT NOT NULL,
    listened INTEGER NOT NULL DEFAULT 0,
    watched INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    FOREIGN KEY (project_id, rev) REFERENCES revisions(project_id, rev)
);

CREATE TABLE IF NOT EXISTS calls (
    id TEXT PRIMARY KEY,
    service_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    rev INTEGER NOT NULL,
    scope_sha TEXT NOT NULL,
    prompt_rev TEXT NOT NULL,
    request_sha TEXT NOT NULL,
    provider_request_id TEXT,
    attempt INTEGER NOT NULL DEFAULT 1,
    usage_json TEXT,
    cost_micros INTEGER,
    currency TEXT,
    status TEXT NOT NULL,
    FOREIGN KEY (service_id) REFERENCES services(id),
    FOREIGN KEY (project_id, rev) REFERENCES revisions(project_id, rev)
);

CREATE TABLE IF NOT EXISTS exports (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    rev INTEGER NOT NULL,
    manifest_sha TEXT NOT NULL,
    dest_ref TEXT NOT NULL,
    state TEXT NOT NULL,
    finished_at TEXT,
    FOREIGN KEY (project_id, rev) REFERENCES revisions(project_id, rev)
);

CREATE INDEX IF NOT EXISTS idx_exports_project_rev ON exports(project_id, rev);

-- A confirmed missing request must not be accepted if its IPC is delivered late.
-- Contains opaque identifiers only; schema v1 clients ignore this additive table.
CREATE TABLE IF NOT EXISTS production_start_fences (
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    request_id TEXT NOT NULL,
    PRIMARY KEY (project_id, request_id)
);
