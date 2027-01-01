# Local AI: comparing and checking documents

Attach two versions of a document to a Local AI chat (or add them to its
project) and ask what changed. Local AI finds the changed lines itself and the
model only tells about them: how many were taken out and put in, how many
stayed the same, and for each place what it said and what it says now.

- Spacing, blank lines and where a PDF breaks its lines don't count.
- One word more in a PDF's paragraph moves every line after it. Then the words
  are compared, so only the word that changed is told.
- File names may be written loosely ("lease 2026" for `Lease_2026.pdf`). Two
  files with the same name are taken in the order they were attached.

Ask "does it say 'no pets are allowed' anywhere?" and it looks for those words
in the whole document, whatever the capitals and however the lines run on, and
says on which lines they stand. It doesn't judge what they mean.

It reads TXT, Markdown, PDF, DOCX, ODT and RTF, up to 256 KB of text and 2,000
lines each, and up to 20 phrases at once. It reads words only, not pictures,
layout or a scan. Nothing in the files is changed.

Only models on this computer can use it, with the Skills tool on. The code is
`crates/discovery-core/src/localai_workflows.rs`.
