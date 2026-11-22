---
name: ui-design
description: How Plumb UI is designed, from use cases to a verified mockup. Use when designing or reviewing screens, dialogs, menus, flows or mockups for PlumbEd, Plumb Launcher or any Plumb UI.
---

# UI design

Every element **earns its keep**: it serves a use case someone has, shows what the product really knows, and reads at a glance. Copy follows the `ui-copy` skill; the visual style is [Pearl](../../../docs/ui-visual-style.md).

## Steps

1. **Use cases.** Write down who uses the flow, when, and how often, before drawing anything. When the use cases aren't already well known and the user is at hand, check the list with them before going on. Working unattended, write the list anyway: it's the starting point for their review. Done when each use case is one sentence and you know which is the common one.
2. **Elements.** For every control, option, screen and line, name the use case it serves (see [Earn its keep](#earn-its-keep)). Done when nothing is left without one.
3. **Grounding.** Check every value, limit and behaviour the design shows against the code, the format specs (`docs/formats/`) and the research docs (see [Real](#real)). Done when each claim has a source.
4. **Layout and copy.** Arrange information by [Structure](#structure) and [Controls](#controls); write the text by `ui-copy`.
5. **Verification.** Screenshot every changed screen in light and dark, and compare it with the docs (see [Verify](#verify)). Done when the screenshots match the intent and the docs say the same thing as the mockup.

## Earn its keep

- **The common case decides.** A choice that's rare, or that people can't answer at that moment, becomes a sensible default plus an action available later. Paths stay free of choices that can be made later: inheriting parts and copying them when first edited beats asking which parts to copy up front.
- **Challenge requests**, explicit ones included, when a simpler model covers them. Propose the simpler model before drawing the requested one.
- **One way to do each thing.** A task has one workflow, and within a view an action has one control. A second button for something an existing action already does (a *Restore* beside *Undeploy*) is left out, and so is a second flow that reaches the same result by other steps. Different inputs to the same workflow are fine when people expect each of them: dropping files, picking them in a file dialog and pasting a link all start the same *Add mod* flow.
- **Reuse the model you have.** Before adding a new state, mode or relationship, check whether something the system already does covers it. Each new one brings its own actions to enter, leave and explain it. An imported mod package first had a link to the original it replaced, with *Restore original* and *Deploy as a new package* to undo it. Treating the import as just another package removed all of that: the existing conflict view already shows what it shares with the original.
- **Show only what applies.** A note, checkbox or menu item appears only when its condition holds (the original is in the profile, the project gets a second package, conflicts exist).

## Real

- **Realistic data**: real names, sizes, field widths and counts. A 16-bit value never holds a 32-bit GUID; a mockup row shows what a real file would. When the Plumb MCP tools or the `plumb` CLI are available, take examples from the actual base game and mods with them.
- **Implementable**: a check or lint appears only if it can be detected confidently; copy appears only if the product can compute it.
- **Current**: data shown is current. When something can't be read, the view says so and shows the current text with errors marked, never an older version as if it were current.
- **Verified answers**: before stating how something works (to the user, in a reply, in a doc), check it. Generated or remembered explanations are drafts.

## Structure

- **Facts as label and value**: a GUID, a base, a source each get their own label and value, not a clause in a sentence.
- **Content matches its container**: a pane, section or column holds only what its label says. A newly allocated GUID under a *Files* heading belongs elsewhere.
- **Counts as numbers beside headings** (*Files 3*), not in sentences.
- **One fact per line**: separate notes are separate lines, with an icon when it helps scanning.
- **Lists and tables** for sets of items; prose only for a single statement.

## Controls

- **Checkboxes** for independent parts, **radios** for exclusive choices. When neither fits cleanly, question whether the choice is needed.
- **Defaults** are the safe, common case.
- **Warnings** sit inline under the control that causes them, with the warning icon and accent.
- **Explain inline** rather than add a modal; a first-time dialog is a last resort.
- **Buttons or context menus.** A view's primary actions, the ones people come to it for, are buttons. The actions of the items it lists (rows, tabs, fields) go in context menus rather than a button per item. A detail pane for the selected item may keep the one or two actions people use most as buttons (*Open page* on a mod); the rest stay in the item's menu. In PlumbEd, every menu action is also a command in the palette, acting on the focused or selected item and asking for its target when there is none, so a context menu is never the only way to reach it. Plumb Launcher has no palette: its context menus open from the keyboard's menu key as well as the mouse. Menus keep one group order everywhere: the item's own actions, then the shared ones. Destructive actions go last in their group.
- **Hidden or disabled.** A menu item that never applies to that kind of item is hidden. One that applies but can't run right now is disabled, with the reason in a tooltip.
- **Safety**: inside a project, Plumb edits, renames and deletes files as any editor does. Outside projects (the install, mods it didn't deploy, saves), it writes only files it placed itself, plus changes the user explicitly chooses, such as disabling a package or applying a save edit. Prefer reversible actions (disable in a profile) to replacing and backing up. An irreversible action lives in a menu with a dialog that states exactly what happens.

## Verify

- Screenshot each changed screen, in both themes, and look at it before calling it done.
- Mockups and design docs describe one design. A change to either updates the other in the same commit.
