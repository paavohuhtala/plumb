# R3: how the game picks its language

Which language the game plays in, and so which STR# language entries it shows. Behaviour from the UC executable; function names are those in the Binary Ninja database. **Verified** means read from the code, **inferred** a reading not yet checked in code or in game.

## Lookup order

`lang_InitGameLanguage` runs once at startup and sets the language manager's language from the first of these that applies (**verified**):

1. **Command line.** A switch `l` on the game's command line (`cIGZFrameWork::CommandLine()`, `IsSwitchPresent`). Its value is handed to the language manager, which turns a language name into an ID. Which spellings it accepts was not traced; the manager's name table is the English names below (**inferred**).
2. **Registry.** The DWORD value `Language` under `HKLM\<game key>\1.0`, read from the 32-bit registry view. `<game key>` is the string value `Game Registry` of `HKLM\Software\Microsoft\Windows\CurrentVersion\App Paths\<exe>`, e.g. `Software\EA GAMES\The Sims 2 Fun with Pets Collection` for the Ultimate Collection's `Sims2EP9.exe`. Whether `<exe>` is the running file's name or a fixed one was not traced; it matters for renamed executables such as Sims2RPC's `Sims2EP9RPC.exe`. The value is an installer language number, mapped to a language ID by the table below; numbers outside 1–24, and 12 and 13, give no language.
3. **Default.** English (ID 1) when there is no switch and the registry value can't be read.

Nothing else overrides it: `SIMS_LANGUAGE` (under `HKCU\Software\Electronic Arts\The Sims 25`) and `LanguageName` don't occur in the executable, so the game never reads them. On the local install, `LanguageName` under the game key says `English US` while `Language` is 7 (Finnish) and the game plays in Finnish, which agrees.

## Installer language numbers

`lang_InstallerLanguageToId` (**verified**):

| `Language` | ID | Language | `Language` | ID | Language |
|---|---|---|---|---|---|
| 1 | 1 | English (US) | 13 | — | none |
| 2 | 3 | French | 14 | 15 | Japanese |
| 3 | 4 | German | 15 | 20 | Korean |
| 4 | 5 | Italian | 16 | 13 | Russian |
| 5 | 6 | Spanish | 17 | 17 | Simplified Chinese |
| 6 | 9 | Swedish | 18 | 18 | Traditional Chinese |
| 7 | 11 | Finnish | 19 | 2 | English (UK) |
| 8 | 7 | Dutch | 20 | 16 | Polish |
| 9 | 8 | Danish | 21 | 19 | Thai |
| 10 | 35 | Brazilian Portuguese | 22 | 10 | Norwegian |
| 11 | 26 | Czech | 23 | 14 | Portuguese |
| 12 | — | none | 24 | 28 | Hungarian |

The IDs are the STR# language IDs. The game's own names for all 44 of them are in [str.md](../formats/str.md#language-codes) (`lang_GetEnglishName`).
