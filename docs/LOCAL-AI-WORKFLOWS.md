# Local AI: document skills

With Skills enabled, attach two versions of a document to a Local AI chat (or
add them to the same project) and ask what changed. A local tool-capable model
can use the built-in comparison skill. It identifies inserted and removed
extracted text lines, counts them across both entire documents, and reports
their line numbers. It can request the next set of changes when needed.
A changed line is counted as one removal and one addition.

For example, attach a revised letter and say, “Check that it contains
‘Your appointment is confirmed’ and does not contain ‘provisional date’.”
The document checklist skill tests literal wording across the extracted text
and reports a count, example line numbers, and a result for each check. The
model doesn't need to recount the matches.

These skills use the existing document readers for TXT, Markdown, PDF, DOCX,
ODT and RTF. They check extracted text, not the original visual layout, not
images, and not whether a requirement was met in meaning or in law. A scanned
document without readable text may not work. Exact phrase checks are
case-sensitive. Attach different filenames if two copies share a name.

The comparison supports at most 256 KB and 2,000 extracted lines per document.
The checklist supports at most 256 KB of extracted text, with up to 20 literal
phrases of up to 180 bytes. Neither skill changes the source files or runs
arbitrary commands. They're not offered to online models, and an online
model cannot invoke them by asking for the tool by name. The ordinary
attachment and project-sharing behavior is otherwise unchanged.
