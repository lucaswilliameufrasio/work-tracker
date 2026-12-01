CREATE TABLE disposable_domains (
    domain TEXT PRIMARY KEY NOT NULL
);
CREATE TABLE disposable_list_state (
    id INTEGER PRIMARY KEY CHECK(id=1),
    version TEXT NOT NULL
);
