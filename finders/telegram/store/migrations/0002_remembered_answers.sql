CREATE TABLE remembered_answers (
    model TEXT NOT NULL,
    prompt TEXT NOT NULL,
    answer TEXT NOT NULL,
    PRIMARY KEY (model, prompt)
);
