# AI grouping brief

The instructions Plumb Launcher writes for *Suggestions from an AI…* ([mod-manager-design.md](../mod-manager-design.md#grouping)), and a trial of them on a real Downloads folder. A player sends the file to any chat assistant and pastes the answer back; the groups become unchecked suggestions.

Tags: **Confirmed** means measured in the trial; **Inferred** means reasoned from it and not tested.

## The file

One Markdown file, sent with no message of its own. It has three parts: the task and rules, the package list, and the answer format.

```
You are helping sort mods for The Sims 2. Below is a list of package files from one player's Downloads folder. Group the packages that belong to the same mod: files a creator released together as one download, such as a set of objects with its recolours, a hair mesh with its colours, or the parts of one gameplay mod.

Rules
- A group is one item or one matching set, as its creator released it. Objects made as one matching set are one group.
- All ages of one outfit or hairstyle are one group. File names often mark the age and gender at the start (af, am, tf, tm, cf, cm, ef, em, pf, pm).
- The creator's own colours of an item belong in the item's group. They follow the item's naming pattern.
- Recolours by someone else are a group of their own. They usually follow a different naming pattern from the item.
- A folder that collects many different items is not one group: group each item or set in it.
- Do not put everything by one creator in one group: creators put their name at the start of all their file names.
- A package that stands alone gets no group. Leave out any package you are unsure about.
- Use each id at most once. Use only ids from the list.
- Name each group as a player would recognise it, in a few words, without the creator's file prefix and without the age.

The list
Columns: id | folder | file | size | date | contents

p1 | Kitchen | maple_counter.package | 212 KB | 2009-03-12 | objects 1, code 14, meshes 1, textures 3, text 2
p2 | Kitchen | maple_counter_island.package | 198 KB | 2009-03-12 | objects 1, code 14, meshes 1, textures 3, text 2
p3 | . | afbodylacedress_red.package | 640 KB | 2011-07-02 | CAS parts 1, textures 2, text 1
…

Answer
Reply with one code block. One line per group: the group's name, a colon, then its ids separated by spaces. For example:

Maple kitchen: p12 p13 p14 p90
```

### The list

- **id**: `p` and a number, unique within the file. Short ids keep the answer small, and the assistant can't misspell them the way it can a file name.
- **folder**: the path under the mod folder, `.` for its root. Nothing outside the mod folders appears.
- **contents**: counts of resources by kind, from their types: *objects* (OBJD), *code* (BHAV, BCON, TTAB), *meshes* (GMDC), *recolours* (MMAT), *CAS parts* (GZPS), *textures* (TXTR), *text* (STR#); `other` when none apply.
- Packages identical to one already listed are left out. The launcher knows duplicates by digest, and an assistant shown both copies has to guess whether they are one item.
- Names from inside packages (catalogue, object and tree names) are not sent. The index has one for about a third of packages, and the groups that needed judgement were of clothing and hair, which have none. **Confirmed.**

## Reading the answer

- A group line is a name, a colon, and one or more ids separated by spaces or commas, with an optional list marker in front. Every other line is ignored, code fences and prose included. Two of the four models answered without a code block. **Confirmed.**
- An id the file didn't contain is dropped. An id used a second time is dropped from the later group. A group left with fewer than two packages is dropped.
- A group that includes a package grouped since the file was written is skipped and counted.

## Trial

670 packages from one player's Downloads folder, sorted into 34 folders and mostly store and bonus content, with a few gameplay mods. Four models: two of Claude's and two of Gemini's, in each case a small, cheap one and a larger one. Nine answers in all, over two versions of the rules and with the folder column present and removed.

- **The format held.** No answer had an unknown id, a repeated id or a group line the parser couldn't read. **Confirmed.**
- **One file is enough.** Every model took all 670 packages, about 90 KB, in one file and answered in between a few seconds and a few minutes. The cheapest models were as error-free as the larger ones. **Confirmed.**
- **The models agree on what belongs together and differ on group size** when the rules don't state it. Under a first version that said only "released together", answers ranged from 51 groups (whole folders) to 108 (one outfit per age). Almost every pair of packages a finer answer grouped was also together in the coarser ones. **Confirmed.**
- **Stating the size fixes that.** With the rules above, the four models gave between 98 and 116 groups with a largest group of about 30, merged ages, and left age and creator out of the names. The model that had grouped 28 whole folders grouped 7. **Confirmed.**
- **Folders barely matter.** With the folder column removed, one model grouped 98% of the same pairs as with it, and no group joined packages from different folders except same-named duplicates. **Confirmed.**
- **What an assistant adds over a prefix rule** is joining ages and differently styled names of one item (`AF Full Bob` with `tfhairfullbob`), and naming the group readably. Colour variants alone are mechanical. **Inferred.**

### Not tested

- A folder of many third-party creators' mods. The rules about creator prefixes and recolours by someone else had almost nothing to act on in this folder.
- Whether a group is right, beyond agreement between models and folder boundaries. A wrong group inside one folder doesn't show in those measures.
- Folders much larger than 670 packages.
