CREATE TABLE invitation_lifetime (
    id INTEGER PRIMARY KEY CHECK(id=1),
    days INTEGER NOT NULL CHECK(days BETWEEN 1 AND 365)
);
