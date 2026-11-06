// Tokenizes sources from the repository with the grammars, through the same TextMate engine
// VS Code uses.

import { readFileSync } from "node:fs";
import { createRequire } from "node:module";

import { describe, expect, it } from "vitest";
import * as oniguruma from "vscode-oniguruma";
import { INITIAL, Registry, parseRawGrammar } from "vscode-textmate";

const require = createRequire(import.meta.url);
const here = (path: string) => new URL(path, import.meta.url);

async function registry() {
  const wasm = readFileSync(require.resolve("vscode-oniguruma/release/onig.wasm"));
  await oniguruma.loadWASM(wasm.buffer.slice(wasm.byteOffset, wasm.byteOffset + wasm.byteLength));
  return new Registry({
    onigLib: Promise.resolve({
      createOnigScanner: (patterns) => new oniguruma.OnigScanner(patterns),
      createOnigString: (s) => new oniguruma.OnigString(s),
    }),
    loadGrammar: async (scope) => {
      const file = { "source.sima": "sima", "source.sasm": "sasm" }[scope];
      if (!file) return null;
      const path = here(`../syntaxes/${file}.tmLanguage.json`);
      return parseRawGrammar(readFileSync(path, "utf8"), path.pathname);
    },
  });
}

/** Each token's text with its innermost scope, line by line. */
async function tokens(scope: string, text: string): Promise<Map<string, string[]>> {
  const grammar = await (await registry()).loadGrammar(scope);
  if (!grammar) throw new Error(`no grammar for ${scope}`);
  const out = new Map<string, string[]>();
  let state = INITIAL;
  for (const line of text.split(/\r?\n/)) {
    const r = grammar.tokenizeLine(line, state);
    for (const t of r.tokens) {
      const word = line.slice(t.startIndex, t.endIndex).trim();
      if (word) out.set(word, [...(out.get(word) ?? []), t.scopes.at(-1) ?? ""]);
    }
    state = r.ruleStack;
  }
  return out;
}

const scopeOf = (found: Map<string, string[]>, word: string) => found.get(word)?.[0] ?? "(none)";

describe("the Sima grammar", () => {
  it("scopes the TV library", async () => {
    const text = readFileSync(here("../../../library/semiglobals/televisionglobals.sima"), "utf8");
    const found = await tokens("source.sima", text);
    expect(scopeOf(found, "/// How much a Sim likes a TV channel.")).toBe("comment.line.documentation.sima");
    expect(scopeOf(found, "enum")).toBe("keyword.declaration.sima");
    expect(scopeOf(found, "Like")).toBe("entity.name.type.sima");
    expect(scopeOf(found, "find_max_fun_channel")).toBe("entity.name.function.sima");
    expect(scopeOf(found, "bhav")).toBe("entity.name.function.attribute.sima");
    expect(scopeOf(found, "0x200A")).toBe("constant.numeric.hex.sima");
    expect(scopeOf(found, "i16")).toBe("storage.type.primitive.sima");
  });

  it("scopes statements", async () => {
    const found = await tokens(
      "source.sima",
      "fn a() -> bool {\n    let mut tv: Option<Channel> = None;\n    if temp[0] == Like::Love { b()?; }\n}",
    );
    expect(scopeOf(found, "let")).toBe("keyword.other.sima");
    expect(scopeOf(found, "None")).toBe("constant.language.sima");
    expect(scopeOf(found, "temp")).toBe("variable.language.owner.sima");
    expect(scopeOf(found, "Love")).toBe("constant.other.variant.sima");
    expect(scopeOf(found, "b")).toBe("entity.name.function.sima");
  });
});

describe("the .sasm grammar", () => {
  it("scopes a tree", async () => {
    const text = [
      'bhav 0x0119 "Wait For Notify" {',
      "    format 0x8009",
      "    param[1] == 0                                else n5  // why",
      "n2:",
      "    idle_for_input(ticks: param[0]) -> true",
      "    call global 0x0123 literals(1, -1)",
      "}",
    ].join("\n");
    const found = await tokens("source.sasm", text);
    expect(scopeOf(found, "bhav")).toBe("keyword.declaration.bhav.sasm");
    expect(scopeOf(found, "format")).toBe("keyword.other.header.sasm");
    expect(scopeOf(found, "else")).toBe("keyword.control.sasm");
    expect(scopeOf(found, "n2")).toBe("entity.name.label.sasm");
    expect(scopeOf(found, "idle_for_input")).toBe("entity.name.function.sasm");
    expect(scopeOf(found, "ticks")).toBe("variable.parameter.field.sasm");
    expect(scopeOf(found, "true")).toBe("constant.language.exit.sasm");
    expect(scopeOf(found, "global")).toBe("storage.modifier.scope.sasm");
    expect(scopeOf(found, "// why")).toBe("comment.line.double-slash.sasm");
    expect(scopeOf(found, "Wait For Notify")).toBe("string.quoted.double.sasm");
  });
});
