# R8: the in-game UI and dialogs opened by interactions

How a window that an interaction opens gets on screen, what of it is data and what is code, traced end to end through the computer's *Write Novel* (*Kirjoita romaania*) interaction. From the UC `Sims2EP9.exe` (Binary Ninja, Ghidra headless), the corpus through the plumb index, and the install's `ui.package` files. Nothing here was tested in game; the [capture plan](#capture-plan) lists what to check. Tags: **RE** (read in the executable), **Seen** (corpus), **Inferred**.

## Summary

- **Interaction dialogs are C++ classes with data layouts.** BHAVs open them with the Dialog primitive (`0x24`); its type byte picks a window class, the class loads a fixed **UI script** (type `0x00000000`, [ui-script.md](../formats/ui-script.md)) from `ui.package`, finds its controls by ID and does the work. **RE.**
- **The layout is moddable data; the behaviour is not.** A UI script holds the control tree, positions, images, fonts, colours, string references, sounds and a few load-time conditions and Lua snippets. What a dialog does, which controls it expects and what it returns to the tree are in the executable.
- **Generic dialogs are fully data-driven.** Message, yes/no, yes/no/cancel and the notification types take all their text from the calling object's STR# `0x12D`. These are most uses: of 3,060 Dialog nodes in the newest pack's `objects.package`, 2,886 are notifications, messages, yes/no, yes/no/cancel, tutorial steps or game tips, and 174 open a dialog with its own class (**Seen**).
- **New dialog types need code.** The type → class map is a `switch` in the executable; nothing in a package adds a type. A mod can restyle or rearrange an existing dialog, or reuse a generic type with its own strings. Extender's `OverrideUI(old, new)` redirects one script instance to another at load time, which swaps a layout but still runs the old class (**inferred**: the hook sits in the loader, below the class).
- **Write Novel** opens two dialogs: type `0x53` *Novel Writing* (genre cover and five plot icons, layout `0x0BB40020`) when a novel starts, and type `0x54` *customize created item* (title and description, layout `0x0BB40021`, shared with sewing) when it is finished. The picks become attributes of a *Book - Novel* object kept as an inventory token. The cover selects the genre (cover model, reading sounds); the plot icons are only shown as thought bubbles while someone reads it. No tree reads them for interest or attraction (**Seen**).

## Case study: Write Novel

### Interaction and trees

- Entry *Write Novel* of every computer's TTAB runs `plumb:BHAV/7F441294/2030` *Interaction - Write Novel* in the ComputerGlobals library (guard `…/202F`). Seven TTABs run it: the four base computers, both Teen computers and the Upscale one (**Seen**, `plumb resource callers`).
- At the start (n69 → n53) it calls *Sub - Novel in Progress in T0* (`…/209C`): the Sim's neighbour inventory is searched for a *Book - Novel* token (GUID `0xF3F5C2AC`) whose *Writing Progress* (attribute 20) is 0. If none, **Dialog type `0x53`** (n45) opens; Cancel leaves the interaction.
- On Accept (n40) the tree creates a *Book - Novel* out of world and copies Temps 0–5 into its attributes: Temps 0–4 → attributes 14–18 (*Plot Icon 1–5*), Temp 5 → attribute 13 (*Cover Art*, "index of cover art (specifies genre)"). Then it runs the book's *CT - Swap Cover From Dialog To Genre* by name (`7F1B0FBB/100E`), which maps the dialog's cover index 0–6 through the global *book genres* constants to Childrens, Cooking, Drama, Mystery, Romance, SciFi and Reference, and changes the cover model. The object goes back into the inventory as a token **with its instance data** (`manage_inventory` *add token and instance info*) and is deleted from the world. So the choices persist in the token, not in the computer (**Seen**). That the dialog returns its picks in Temps 0–5 is **inferred** from this tree.
- The writing loop counts a progress token (GUID `0x2B55B9F8`) against *SG - Tuning - Write Novel* and plays thinking animations. When it reaches the target, *Dialog - Novel Customization* (`…/2096`) takes the in-progress novel out of the inventory and opens **Dialog type `0x54`** with title string 50 *Customize Novel* and message 51 *" by $FullNameLocal:0"* (local 0 = the writer's neighbour ID; Finnish *Oma romaani*, *($FullNameLocal:0)*). On Accept it sets *Writing Progress* to 100; Cancel deletes the novel. The interaction then satisfies the want, records the first-novel memory and shows the *done writing* notification.
- Sewing reuses type `0x54` (*CT - Create CAS Clothing Bundle*, *CT - Create Custom Clothing Bundle* in `7F6D0F4F`), with the same layout's other panel (below).

### What the picks do

- **Cover / genre** (attribute 13): the book's cover model and material (*CT - Change To Novel Cover*), the ambient sound of the *Hobby - The Zone* state while reading (`7F4B1557/100D`), and copied when the novel is duplicated (*CT - Duplicate Novel*) (**Seen**). The genre-dependent motive changes in *Sub - Start Read Motive Changes* (`7FE64A8D/205E`) apply to another book GUID (`0xC4F7A548`), not to written novels.
- **Plot icons** (attributes 14–18): *CT - Display Thought Bubble* (`7F1B0FBB/1007`) shows icon *n* in a thought bubble once the reader's *Read Progress* passes `Tuning - Novel` threshold *n*. The value is a conversation-icon index plus one: `(v − 1) / 16` is the icon sheet, `(v − 1) % 16` the icon (*Display Bubble w/Icon*, `…/1008`). No tree in the book, novel or computer groups reads them otherwise, so they don't decide which Sims like the book (**Seen**; a tree elsewhere that reads them by attribute number is not ruled out).
- **Title and description**: held by the engine, not in object attributes. The dialog fills its text fields from two object methods (vtable offsets `0x4AC` and `0x4B0`) and, on Accept, presumably writes them back (**RE** for the read; the write, and where they persist in the save and the inventory token, are **inferred**). The author line is built from the writer's neighbour ID when the dialog opens.

### The two layouts

Both are in `Res/UI/ui.package`, group `0xA99D8A11`; the strings in `UIText.package` STR# `0xBB41` (group `0x7FA7DC7C`).

**`0x0BB40020` Novel Writing** (type `0x53`, 735×614):

| Control ID | Class | Role |
|---|---|---|
| `0x000a6001` | GZWinText | title *Novel Writing* / *Romaanin kirjoittaminen* (`bb41001f`) |
| `0x6c92793c` | GZWinFlatRect | *Covers* column with heading *Cover* / *Kansi* (`bb410021`) |
| `0x4debc7e1` | custom `0x49495e7f` | cover list; `0x00001016` item area, `0x00001014`/`0x00001015` scroll up/down |
| `0x6c855807` | custom `0x49495e7f` | plot icon picker; `0x00001006` icon area, `0x00001004`/`0x00001005` previous/next page |
| `0x00002001` | GZWinFlatRect | the five plot slots, with four arrow bitmaps between them |
| — | GZWinText | *Plot Elements* / *Juonikuviot* (`bb410022`) |
| `0x000a6002`, `0x000a6003` | GZWinBtn | Accept, Cancel |

The icons inside the pickers are filled by code; the layout gives only their frames and backgrounds.

**`0x0BB40021` customize created item** (type `0x54`), caption *Custom Crafting dialog*, two panels on one background:

| Control ID | Role |
|---|---|
| `0x7068ec1a` | *Customize Clothing* panel |
| `0x7068ec1b` | *Customize Novel* panel: heading *Customize Your Novel* / *Muokkaa omaa romaania* (`bb41001e`), **Publish** / *Julkaise* button `0x000a600a`, Cancel |
| `0x00002002` | name field, one line, at most 20 characters, hint *Enter a name here...* (`{7f96c284,00d80001}`) |
| `0x00002003` | description field, wrapped with a scrollbar, at most 575 characters |

The class shows one panel and hides the other depending on the object (**RE**: both panel IDs are looked up and toggled in the same function).

## Engine side

| Address | Name | What |
|---|---|---|
| `0x9419A0` | `prim_24_Dialog` | Dialog primitive. Notifications (`0x08`–`0x0A`, `0x1C`), tutorial (`0x16`, `0x19`) and game tip (`0x39`) have their own paths; every other type goes through a UI-manager method (vtable `+0x138`) and the primitive waits for the result. |
| `0x4A3D1B` | `dialog_CreateForType` | `switch` from Dialog type to window class ID, then creates the class through the class factory. Default class `0x3798E2DB` (the generic message dialog). Reached only through a vtable; that the primitive's `+0x138` call leads here is **inferred** (its cases match the Dialog types' uses, e.g. `0x53` and `0x54`). |
| `0x423C0E` | `ui_RegisterWindowClasses` | registers each window class's factory under its class ID at start-up. |
| `0x45462E`, `0x454916`, `0x45470F` | `NovelWritingDialog_ClassId`, `_Create`, `_LayoutId` | class `0x340E3301`; its layout virtual returns `0x0BB40020`. |
| `0x450C17`, `0x450DB6` | `NovelCustomizeDialog_ClassId`, `guess_NovelCustomizeDialog_LoadLayout` | class `0xF419103F`; loads `0x0BB40021`. |
| `0x48330D` | `guess_CraftableDialog_Init` | the type `0x23` crafting dialog's set-up: fills the text fields from the object, picks the panel. |
| `0xCDE1B0` | `nTSUI_LoadUIScript` | loads a UI script by instance into a new window (Extender hooks it under this name). 153 call sites. |
| `0xCDCDA0` | `ui_CacheScreenSizeForLayouts` | screen size for the resolution group. |
| `0xCDDFC0` | `guess_ui_ApplyConditionalParams` | evaluates `wparam` conditions and runs a window's inline Lua. |

Dialog types with their own class (**RE**, from `dialog_CreateForType`; names from PJSE where it has them, else from the trees using them):

| Types | Class | | Types | Class |
|---|---|---|---|---|
| `0x05`, `0x0F` | `0xCC16C63A` phone services | | `0x23` | `0x506B65CA` customize craftable |
| `0x06` | `0x8C16CA13` phone invite | | `0x1D`, `0x1E`, `0x25`–`0x27`, `0x43`, `0x44`, `0x47` | `0x0F663A67` lot/neighbourhood chooser |
| `0x07`, `0x46` | `0xEC16CA68` party / transportation | | `0x45`, `0x48`–`0x4A`, `0x4C` | Bon Voyage: vacation, photos |
| `0x0B`, `0x0D`, `0x2B`, `0x2D` | `0x6CB2591D` racks | | `0x4D`, `0x4E` | sewing (`0xF3EA4F52`, `0xF3EA4F54`) |
| `0x0C`, `0x2C` | `0xB2F1021B` jewellery rack | | `0x4F` | food contest |
| `0x0E`, `0x1B`, `0x1F`, `0x2A` | `0x2CB5FAEA` | | `0x50` | drawing complete |
| `0x10`, `0x2E` | `0x8CCDE0FF` clothing purchase | | `0x51` | bug collection |
| `0x11`, `0x31` | `0x0CC7335E` clothing selection | | `0x52` | creativity save |
| `0x18`, `0x22` | `0x8D9BA4AE` aspiration / turn-ons | | `0x53` | `0x340E3301` novel writing |
| other types `0x14`–`0x42` | mostly one class each | | `0x54` | `0xF419103F` customize created item |
| | | | `0x55`, `0x56` | abilities, find roommate |

53 classes in all. Types 0–4, `0x12`, `0x13`, `0x4B` and any unlisted value fall to the generic class. Each class loads its own fixed layout.

## How much is data

- **Layouts: all data.** 448 distinct UI scripts across the packs; each pack ships the full set, 130 keys differ between copies (later packs updated them) (**Seen**). Every interaction dialog checked loads its layout from `ui.package`; no dialog builds its controls in code (**inferred** from the 153 loader call sites and the factory pattern, not checked class by class).
- **Text: data.** Generic dialog text comes from the object's STR# `0x12D` and pie-menu text from TTAs; layout text from `UIText.package` STR#s by `captionres`.
- **Art: data.** `IMG` resources in `ui.package`.
- **Behaviour: code.** What each control does, what the dialog reads from and writes to the object and the tree, which layout a class loads, and the type → class map. The exceptions are the conditional `wparam`s and inline Lua in a few layouts (pack-dependent buttons), and `kName=value` tunables in *Constants Table* windows.

## What a modder can change

| Change | How | Notes |
|---|---|---|
| Restyle or rearrange a dialog | override its UI script key | controls the code looks up by ID must stay, with compatible classes |
| Change its art | override the `IMG` keys, or point `image=` at new ones | |
| Change its text | override the STR# entries, or the object's STR# `0x12D` for generic dialogs | per language |
| Add decoration, hide controls | add ID-less windows; `winflag_visible=no` | a hidden control still works if code reaches it |
| Tune list layouts | edit `Constants Table` captions | only where the class reads them |
| Show a new choice in an existing dialog | no: the code fills pickers | |
| New dialog for a new interaction | reuse a generic type (message, yes/no/cancel, text entry, …) with own strings; or a DLL mod | |
| Swap a layout per situation | Extender `OverrideUI(old, new)` | |

Whether UI scripts override from Downloads is **inferred** yes: the loader asks the resource manager by key like every other lookup, and [r3-resource-loading.md](r3-resource-loading.md) found no type that only loads from the install apart from Lua. The UI loads at start-up, before or after user packages register is not traced.

## Community tools and knowledge

- **SimPE** lists type `0x00000000` as *UI Data* (`tgi.xml`, extension `uiScript`) and opens it as plain text; there is no layout editor or preview (**read**, `external/SimPE`).
- **PJSE** names Dialog types up to `0x42` (plus `0x44`, `0x46`); `0x43`, `0x45` and `0x47`–`0x56` are *unknown* in its `GlobalStrings.package` STR# `0xD9`.
- **TS2 Extender** hooks `nTSUI::LoadUIScript` for `OverrideUI` and a debug log of loaded scripts (`SetLoadUIScriptDebug`) ([r4](r4-extender-sims2tools-mermaid.md)).
- With only SimPE's text view, community UI mods are hand-edited script text (**inferred**; no UI mod was surveyed). The *UI editor* named in every script's first line is Maxis' internal tool and never shipped.

## Plumb support

- **Format and text form.** Unpack UI scripts as `.uiscript` files, verbatim, under the group folder; build them back unchanged. They are text already, so the round trip is exact without a parser ([ui-script.md](../formats/ui-script.md#round-trip)).
- **Index.** Parse scripts into the database: control tree, IDs, `captionres`, `image` and sound keys, wparam conditions and inline Lua. That gives references both ways (a STR# entry → the layouts showing it, an `IMG` → the layouts using it) and search by caption text in any language.
- **Dialog knowledge.** Name every Dialog type and record its class and layout instance, so a Dialog node in `.sasm` and the IDE links to the layout it opens, with what the tree passes and gets back. A survey can extract each class's layout ID from its layout virtual or its `nTSUI_LoadUIScript` call.
- **Preview.** Render a layout (rectangles, images, text from the chosen language) in PlumbEd; the controls the code fills stay empty frames. That covers the useful part of an editor; a drag-and-drop editor can come later.
- **Checks.** Warn when an override drops or changes the class of a control ID the game looks up, and when `captionres` or `image` points at nothing.

## Capture plan

In game, on a scratch copy of Testilaakso, nothing saved; deploys only as `ts2test-` packages with the user's go-ahead.

1. Write a novel with known picks; screenshot both dialogs and compare with the layouts above. Read the book's attributes 13–18 in the debugger.
2. Finish it with a known title and description, save the scratch copy, and diff the save (`plumb save diff`) to find where the strings are stored: the lot's object record, the inventory token, or both.
3. A `ts2test-` package in Downloads overriding `0x0BB40021` with a moved Publish button and a changed caption: does the override load from Downloads, and does the dialog still work?
4. The same layout with control `0x00002003` removed: does the dialog fail cleanly or crash?
5. `SetLoadUIScriptDebug` under Extender, or a breakpoint on `nTSUI_LoadUIScript`, while opening several dialogs, to log class → layout instances.

## Open questions

- The type → layout map for every class (one survey of the layout virtuals and `nTSUI_LoadUIScript` call sites would settle it).
- Where the novel's title and description persist, and whether other Sims ever read them.
- The source of the plot and cover icons in the pickers (a table in code, or an icon sheet by index).
- Whether UI scripts load from Downloads, and at which point of start-up.
- The wparam IDs not traced (`0x030000f2`, `0x030092ac`, `0x030075dc`, `0x0300f9a4`, …) and the custom control classes (37 hex `clsid`s).
- How the inline Lua's UI state relates to the `ui` Lua state the engine API lists.
- The Expensive computer's TTAB entry running *Write Novel* takes TTAs entry 10, which reads *Find Own Place* in the effective view (the TTAs comes from a pie-menu text fix in the install's `Res/UI`). Whether that mod mislabels the menu or the TTAB is off by one in game is unchecked.

## Tooling gaps

Found while doing this research; each is written to be filed as its own issue.

1. **Dialog types above `0x46` have no names.** Repro: `plumb resource read plumb:BHAV/7F441294/2030` (or MCP `read`). Expected: `dialog.v1(type: novel_writing, …)`. Actual: `type: 83`, likewise 67, 69, 71–86 and 255 elsewhere. Fix: extend `DIALOG_TYPES` in `crates/simantics-asm/src/names.rs` with names for `0x43`–`0x56` from this doc's type table (needs the format round-trip gate, since names are a text form).
2. **UI scripts read as raw bytes.** Repro: MCP `read` `plumb:00000000/A99D8A11/0BB40021`. Expected: the script text, with `UI` as the type's short name. Actual: `other/a99d8a11/raw/00000000-0BB40021.bin`, "raw, 10116 bytes", and the key prints as `plumb:00000000/A99D8A11/BB40021` (instance without its leading zero). Fix: a `.uiscript` text form per [ui-script.md](../formats/ui-script.md); print instances with eight hex digits.
3. **UI scripts aren't indexed.** Repro: MCP `search` `"Novel Writing"`. Expected: the STR# hit plus the layout `0x0BB40020` whose `captionres` shows it; `references` on `plumb:STR#/local:uitext/BB41` listing layouts. Actual: only the STR# hit; no references from layouts to strings or images. Fix: parse UI scripts into the xref tables (`captionres`, `tipres`, `image`, sounds).
4. **Run Tree by Name callers are missing.** Repro: MCP `callers` or `references` on `plumb:BHAV/7F1B0FBB/1007` (*CT - Display Thought Bubble*). Expected: *Read - Display Thought Bubble* (`7FE64A8D/2052`), which runs it by name in the stack object. Actual: "none" / "Referred to by 0". Fix: resolve `run_tree_by_name` targets by name against the private and semi-global groups of the objects that can be the stack object, at least as "possible callers" (same for *CT - Swap Cover From Dialog To Genre* run from the computer).
5. **Large string tables overflow the MCP result.** Repro: MCP `read` `plumb:STR#/local:uitext/BB41` (148 kB) or `plumb:STR#/7F441294/12D` (270 kB). Expected: a usable answer. Actual: the result exceeds the client's token limit and is spilled to a file. Fix: `lang` and entry-range parameters on `read` for STR#/TTAs (e.g. `lang: fi, entries: 29..33`), defaulting to en-us plus the configured game language.
6. **`plumb package ls` panics on a closed pipe.** Repro: `plumb package ls <ui.package> | head`. Expected: quiet exit. Actual: `failed printing to stdout: The pipe is being closed (os error 232)` panic. Fix: treat `BrokenPipe` on stdout as a normal exit in the CLI's output helpers.
7. **No way to dump a resource from a package file.** Repro: wanting the decompressed bytes of `00000000/A99D8A11/0BB40020` from a pack's `ui.package`. Expected: `plumb package cat <package> <type/group/instance> [-o file]` (or `extract --type`). Actual: only `ls`, `disasm`, `asm`; this research used a throwaway Python DBPF reader. Fix: add `package cat`/`package extract` with type and group filters, writing decompressed resources.
8. **No dialog-type metadata in the IDE.** Repro: reading any Dialog node of type ≥ `0x05` in `.sasm`. Expected: what window opens and what the tree gets back (Temps, button). Actual: only the type. Fix: a dialog table (type → class, layout instance, returned values) in `simantics-ir`'s primitive semantics, shown on hover and linked to the layout once gap 2 is done.
