# Local AI's playbook

Thirty short guides for usual jobs: notes from a meeting, an answer to an
email, a complaint, a trip, a week's dinners, a monthly update from numbers,
slides and so on. Each says in a few steps how that job is done well. When a
question is such a job, its guide goes to the model with the question, so a
small local model keeps to the facts, the rules and the length that a big one
would keep to by itself.

- **Picking** is the app's (`localai_playbook.rs`), never the chat model's. First
  by the words of the question and by what came with it. When they say nothing,
  by what it means: the search model (if it is there) compares the question
  with the asks in `localai_playbook_asks.txt`, on the processor. Nothing near
  enough, no guide.
- **The person wins.** What they say in the question counts over the guide.
  Their own skills come before guides. A guide they changed in Settings ›
  Skills is used their way, and one they switched off isn't used.
- The answer has a line that says which guide was used.
- Online models don't get guides. Spoken answers, lessons and research have a
  form of their own.

## Writing or changing one

A guide is a built-in skill, `iso/airootfs/usr/share/discovery/skills/NAME/SKILL.md`,
with two lines more than any other skill:

```
match: meeting|call|transcript + summar*|notes|recap ; what did we decide
not: invite|remind me
```

Ways are split by ` ; `. The parts of a way, split by ` + `, must all be there.
A part has choices, split by `|`: whole words, a beginning (`summar*`), or
`@file`, `@sheet`, `@long` (a pasted text) and `@any`. Nothing from `not:` may
be there.

1. Put real ways of asking in `localai_playbook_asks.txt`, also some that only
   sound like it (`none:`). Then write down what they mean again, with Ollama
   and `embeddinggemma` running, and check both ways of picking:
   `cargo test -p discovery-core write_down_the_asks -- --ignored`
   `cargo test -p discovery-core playbook`
2. Keep the steps under about 1,000 letters. Say what small models get wrong
   (made-up dates, a "maybe" told as a decision, sums done in the head), not
   what they do anyway. Nothing the app already works out.
3. Measure with and without it: see `localai_jobs/guide.rs`.
