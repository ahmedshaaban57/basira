# Does a Basira prompt help another AI build a better app? (2026-12-28)

Until now the prompts were tested by asking an AI what the studied app is. The one app built from a prompt, [Rozma](../prompt-test/README.md), was built by a strong AI. This test lets a small AI on the laptop (`qwen3.5:9b`) write five kinds of terminal tool: one that measures commands, one that searches text, one that filters JSON, one that makes backups, one that shows files with colours.

One side got a one-sentence wish. The other side got Basira's prompt about a well-known tool of that kind, with the name hidden. A list of 10 to 12 features per tool was written before the programs were scored, and a script ran every program in a scratch folder.

## Results

| How the AI was asked | One sentence | With Basira's prompt |
|---|---|---|
| Whole app in one answer, no repair | most crash | most crash |
| Whole app in one answer, up to 5 tries with the error given back: main job works | 2 of 5 | 0 of 4 |
| Small steps from the same tiny working program, 6 turns: features that work | 5 of 56 | 14 of 56 |

Features after six small steps:

| Tool | One sentence | With Basira's prompt |
|---|---|---|
| Measures commands | 1 of 10 | 4 of 10 |
| Searches text | 2 of 12 | 2 of 12 |
| Filters JSON | 1 of 12 | 4 of 12 |
| Makes backups | 0 of 10 | 1 of 10 |
| Shows files with colours | 1 of 12 | 3 of 12 |

The tiny starting programs already had 2 of these: one in the first tool and one in the last.

## What it means

- **In small steps the prompt helps.** The AI knew which features such a tool needs and added them.
- **All at once it hurts a small AI.** It writes a long list of options and never finishes the main job.
- **A small AI still doesn't build a full tool.** The JSON tool got many options but still can't pick an item from a list. In the backup tool one feature of ten works.

## What changed in the prompt

- For terminal tools it lists the commands and options with what each one does, read from the program's own help text and its completion scripts. For the JSON tool that went from no options to 29.
- It says: main job first, then one feature at a time, never the whole app in one answer, and no option that does nothing.

## The small steps, two more times

The small-steps test ran two more full times, with new answers from the AI. The list now counts 53 features instead of 56. The first run's programs were scored again with that list.

| Run | One sentence | With Basira's prompt |
|---|---|---|
| 1 (the one above) | 5 of 53 | 14 of 53 |
| 2 | 5 of 53 | 16 of 53 |
| 3 | 6 of 53 | 15 of 53 |

One more run stopped after three tools, because Windows had locked a file. It isn't counted. In runs 2 and 3 the backup tool stayed at 0 of 8 on both sides.

Because small steps work so much better, Basira now also writes its prompt as small messages, one for each step (`build-steps.md`). Those messages came after these runs, and were not measured themselves.

## How far to trust this

- One small AI. The first tables come from one run of each case, the last one from three runs.
- The feature list describes well-known tools of each kind, and Basira's prompt comes from such a tool. The test shows that Basira passes that knowledge on, not that the apps are better in every way.
- The scoring was not blind. The script's doubtful answers were checked by hand, which changed three of them: Basira's side went from 15 to 14.
- The fifth "whole app" case with Basira stopped on an error in Ollama and was not repeated.
- A strong AI needs less help, so the difference would probably be smaller there. That was not measured.
