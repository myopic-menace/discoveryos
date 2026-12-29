"""Disposable Local AI sidebar and trigram cache. JSON remains authoritative."""
import json
import os
import sqlite3
import sys
import unicodedata

os.umask(0o077)
folder, cache = sys.argv[1:]
term = json.load(sys.stdin)
db = sqlite3.connect(cache, timeout=0.05)
db.execute("PRAGMA temp_store=MEMORY")
db.execute("PRAGMA secure_delete=ON")
db.execute("BEGIN IMMEDIATE")
db.execute("CREATE TABLE IF NOT EXISTS chats (id TEXT UNIQUE, stamp TEXT, info TEXT)")
# No second copy of message bodies. Requires SQLite 3.43+ with FTS5.
db.execute("""CREATE VIRTUAL TABLE IF NOT EXISTS words USING fts5(
    body, content='', contentless_delete=1, tokenize='trigram case_sensitive 1')""")
if not db.execute("PRAGMA user_version").fetchone()[0]:
    db.execute("INSERT INTO words(words,rank) VALUES('secure-delete',1)")
    db.execute("PRAGMA user_version=1")
old = {key: (row, stamp) for row, key, stamp in db.execute("SELECT rowid,id,stamp FROM chats")}


def forget(row):
    db.execute("DELETE FROM words WHERE rowid=?", (row,))
    db.execute("DELETE FROM chats WHERE rowid=?", (row,))


for entry in os.scandir(folder):
    if not entry.name.endswith(".json") or not entry.is_file(follow_symlinks=False):
        continue
    key = entry.name[:-5]
    st = entry.stat(follow_symlinks=False)
    stamp = f"{st.st_dev}:{st.st_ino}:{st.st_size}:{st.st_mtime_ns}:{st.st_ctime_ns}"
    last = old.pop(key, None)
    if last:
        if last[1] == stamp:
            continue
        forget(last[0])
    with open(entry.path, "rb") as src:
        chat = json.load(src)
    if chat["id"] != key:
        raise ValueError("Unexpected chat id")
    info = {k: chat[k] for k in ("id", "title", "pinned", "project", "updated") if k in chat}
    body = "\n".join([chat["title"]] + [m["text"] for m in chat["msgs"]])
    # Keep a superset of matches for the desktop's filename and accent search.
    # Rust verifies each hit with the current search rules before displaying it.
    names = []
    for message in chat["msgs"]:
        names.extend(a["name"] for a in message.get("attachments", []))
        names.extend(os.path.basename(f) for f in message.get("files", []))
    body = "\n".join([body, *names]).lower()
    if not body.isascii():
        latin = body.translate(str.maketrans("đıłø’", "dilo'"))
        folded = "".join(c for c in unicodedata.normalize("NFD", latin)
                         if not "\u0300" <= c <= "\u036f")
        if folded != body:
            body += "\n" + folded
    row = db.execute("INSERT INTO chats VALUES(?,?,?)", (key, stamp, json.dumps(info))).lastrowid
    db.execute("INSERT INTO words(rowid,body) VALUES(?,?)", (row, body))
for row, _ in old.values():
    forget(row)
if term:
    query = '"' + term.replace('"', '""') + '"'
    rows = db.execute("SELECT info FROM chats WHERE rowid IN (SELECT rowid FROM words WHERE words MATCH ?)", (query,))
else:
    rows = db.execute("SELECT info FROM chats")
result = "[" + ",".join(row[0] for row in rows) + "]"
db.commit()
print(result)
