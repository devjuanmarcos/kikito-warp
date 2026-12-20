CREATE TABLE project_browser_state (
    id INTEGER PRIMARY KEY NOT NULL CHECK (id = 1),
    snapshot TEXT NOT NULL
);
