---
name: ui-copy
description: How Plumb's user-facing text is written. Use when writing or reviewing UI copy (labels, buttons, hints, dialogs, warnings, problems, outcome messages, menus) or CLI and tool output people read.
---

# UI copy

Plumb's copy is **plain, technical and exact**: the words familiar software uses, one idea per sentence, nothing the product can't back up. Each rule below comes with examples from past reviews, written as *before → after*.

## Conventional words

Use the term people know, the one they'd search for. When naming a new concept, look where the audience already has words for it, in this order:

1. **The Sims 2 community and its tools.** SimPE is the most used TS2 mod tool, and the community speaks its terms (GUID, group, instance, BHAV, recolour, clone). Keep them, unless a change fixes a common misunderstanding or swaps in a word that's even more widely known.
2. **Other modding and game development tools**: xEdit, LOOT, Mod Organizer, Unity and the like (*override*, *load order*, *profile*, *conflict*, *patch*).
3. **General development tools and build systems**, since Plumb is also an IDE with two languages and a build system: VS Code, Visual Studio, Cargo, Git, CMake (*build*, *deploy*, *dependency*, *problems*, *workspace*).

Coin a term only when none of these has one, and then define it in the glossary.

- "Works without it" → *Optional*. "Requires" → *Required*.
- "Diverge" / "Converge" → *Separate copy per package…* / *Use one copy for all packages*.
- "Retarget GUID" → *Use this clone's GUID*.
- "Runs on a scratch root" → "a copy of your saves and settings".

## Consistent terms, chosen for the audience

Within one interface, a concept always has the same name, and by default the code, CLI, MCP and UI share it. A surface uses a different word only for a reason its audience gains from: a term familiar from comparable tools, or a higher-level idea than the operation underneath. The glossary (`GLOSSARY.md`) records each concept's word and where another one applies.

- The UI says *Create override* and *Delete override…* where the CLI's file operations are `fork` and `revert`: the UI names what the user achieves.
- A clone's parts read *Copied* or *Inherited* everywhere in the UI, never *Forked* on one screen and *Copied* on another.

## Neutral voice

Describe the thing, the way settings and dialogs in mature apps do.

- "Your package needs it installed." → "Must be installed."
- "Changed under you" → *Base updated*: what happened to the thing, in plain words.
- "Fork into No nightmares" → *Create override*. The title bar already names the project; name it again only where the target is in question.

## One idea per sentence

A semicolon or an em dash in copy means two sentences, or one too many ideas. Rewrite until each sentence reads once. Noun stacks and metaphors ("override starts", "keeps working", "Make a fix on top") get rewritten into what actually happens.

- "The installed file keeps working until your first deploy, which replaces it and keeps the original beside it as FairTV.package.backup." → "The original package will be disabled and backed up on first deploy."
- "Your game loads BedTweaks.package's copy. Edit starts from Maxis, base game." on a lock bar → "BedTweaks.package" with *Read-only* and *Create override…*.
- "This override starts from these mods' versions" → a *Dependencies* heading with "This resource has a version in BedTweaks.package."
- Text runs carry no middle dots as separators. Separate facts go on separate lines ([structure](#structure)).

## Say it once

Titles, labels and layout already carry meaning; copy adds only what they don't. Rationale, edge cases and guarantees about internals stay in the docs.

- "It becomes a package of its own in the project." under "Import into this project": cut.
- "Unchanged resources are copied as stored, so only the 3 edited ones differ from the original.": cut, a build guarantee.
- "Official base game and expansions", not a sentence about shipped content and install-folder mods.
- **Expected behaviour goes unsaid.** Global features (undo, history, saving, shortcuts) are taught where they live: the app menu, the palette, the shortcut list. Local copy doesn't remind people of them: "Ctrl+Z undoes it" in a notice is cut. Copy speaks up only when an expectation breaks: an action that can't be undone says so in its confirmation, "This can't be undone." Reassurance that a frightening action is reversible is for the rare case where people would otherwise not dare to use it.
- "Maxis, base game" → *Base game*. Every pack is Maxis's, so sources read "Base game", the pack name, or the package file name.

## Exact

Copy states what the product knows and can compute, at the precision it knows it.

- "This resource comes from A and B" → "This resource has versions in A and B." A resource comes from one package.
- "Both packages will load and conflict." → "Both packages will load with the same resources." State the fact, not a prediction that changes with what the user does next.
- History labels name the operation that ran ("Set 4 values in Retro TV Tuning", "External: 14 files"). Copy never paraphrases arbitrary changes in prose that would have to be generated.
- Facts about the game are checked against the formats and research docs, not recalled. A warning about a value that can't hold the thing it names is a wrong warning.

## Hints describe the current state

A hint under a control says what the current choice means, and changes with it.

- Under a checked box: "Unchecked, it's optional and only sets load order." → "Must be installed." Unchecked: "Optional. Loads after it when installed."

## Structure

- **Outcomes** are a status line, then one detail line per item: "Deployed with errors" / "File already exists and doesn't match the last deploy:" / the full path as a link.
- **Actions** are verbs, with "…" when more input follows (*Create override…*, *Import as a new project…*).
- **Control groups** get a heading and at most one short line: *Dependencies* / "This resource has versions in BookshelfFix.package and Bookshelf.package."
- **Dialogs** that explain a situation state it: "You need to create an override to edit this resource." **Confirmations** ask one short question naming the action, list what it affects if anything, and repeat the verb on the button: "Delete override?" with *Delete override* and *Cancel*.
- **Warnings** are one line, under the control that causes them: "Both packages will load with the same resources."
## Review

Done when every string on the screen passes each section above, read aloud once. Keep the before → after pairs you changed; they become the next examples here.
