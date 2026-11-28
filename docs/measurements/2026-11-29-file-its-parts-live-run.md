# File its parts: one run against a real model, 2026-11-29

The owner allowed one real run (plan question 5). It was made outside the editor, on copies in a
scratch folder: a throwaway program built the request with the toolkit's `parts::request` (at
`a8ee3b2`), sent it through this branch's release `mdedit-ai` over the Claude Code connection
(the CLI's default model), read the answer with `parts::parse`, and composed and proved every
note and the source. The editor's window, settings and library were not used; the write path
in the editor is covered by its tests.

**The group.** `uncategorized.md` (eight paragraphs under a title) and three notes: `pasta.md`
(Sauces, Shapes), `bread.md` (Sourdough, Flours), `soups.md` (Hot). One paragraph, a reminder
to call a plumber, belongs nowhere. Instruction: "Put each part in the note it belongs to. Leave
anything that fits no note where it is."

**Result.** Answer in 9.7 s, 787 bytes, read with no fault. Seven parts, all ticked (confidence
0.7 to 0.9), no check failed. Four went under existing headings (pesto under Sauces, the
starter under Sourdough, rye under Flours, lentil soup under Hot). Three came with new
headings, each level 2 and each placed at the end of its note: "Cold" in `soups.md` (gazpacho),
"Cooking" and "Fresh dough" in `pasta.md`. The plumber reminder stayed in the source, which kept
its title. Every note and the source passed their proofs.

**What this does not show.** One model, one small group, one run. A model with a small context
window, a large group, and answers that fail the checks remain untested against a real model;
the checks themselves are covered by the toolkit's tests and fuzzing.

The answer, as it came: the model wrapped it in a code fence, and the reader found the object
inside it.

````text
```json
{"version":1,"parts":[{"from":3,"to":3,"note":0,"under":3,"confidence":0.7,"why":"Pesto is a pasta sauce"},{"from":5,"to":5,"note":1,"under":3,"confidence":0.9,"why":"Caring for a sourdough starter"},{"from":7,"to":7,"note":2,"heading":"Cold","confidence":0.8,"why":"Gazpacho is a cold soup, and no heading for cold soups exists"},{"from":11,"to":11,"note":0,"heading":"Cooking","confidence":0.8,"why":"Tip for cooking pasta, which fits neither sauces nor shapes"},{"from":13,"to":13,"note":1,"under":7,"confidence":0.7,"why":"Proofing time for rye flour compared with wheat"},{"from":15,"to":15,"note":2,"under":3,"confidence":0.85,"why":"Lentil soup is served hot"},{"from":17,"to":17,"note":0,"heading":"Fresh dough","confidence":0.8,"why":"Ratio for fresh pasta dough"}]}
```
````
