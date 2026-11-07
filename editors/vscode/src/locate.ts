// Where the extension finds plumb and the mod sources it serves, kept apart from VS Code so the
// rules are testable.

import * as path from "node:path";

/** What the lookups read from the machine. */
export interface Machine {
  platform: NodeJS.Platform;
  env: NodeJS.ProcessEnv;
  isFile: (p: string) => boolean;
}

/**
 * The executable `command` names, as an absolute path: the command itself if it is absolute,
 * otherwise the first match on `PATH`'s absolute folders, with `.exe` and `.com` on Windows.
 * The working folder is never searched, so a workspace can't supply its own plumb.
 */
export function resolveExecutable(command: string, m: Machine): string | undefined {
  const p = m.platform === "win32" ? path.win32 : path.posix;
  const windows = m.platform === "win32";
  const names = windows && !/\.(exe|com)$/i.test(command) ? [`${command}.exe`, `${command}.com`] : [command];
  if (p.isAbsolute(command)) return names.find(m.isFile);
  // A relative path with folders would be read from the working folder.
  if (command.includes("/") || (windows && command.includes("\\"))) return undefined;
  const pathVar = (windows ? Object.entries(m.env).find(([k]) => k.toUpperCase() === "PATH")?.[1] : m.env.PATH) ?? "";
  for (const folder of pathVar.split(p.delimiter)) {
    const dir = folder.replace(/^"(.*)"$/, "$1");
    if (!dir || !p.isAbsolute(dir)) continue;
    for (const name of names) {
      const candidate = p.join(dir, name);
      if (m.isFile(candidate)) return candidate;
    }
  }
  return undefined;
}

/**
 * The folder plumb runs in for the source tree at `root`: the nearest folder from `root` up to
 * `top` that holds `plumb.local.toml`, or `root` itself.
 */
export function workingFolder(root: string, top: string, m: Machine): string {
  const p = m.platform === "win32" ? path.win32 : path.posix;
  const inside = (a: string) => {
    const r = p.relative(top, a);
    return r === "" || (!r.startsWith("..") && !p.isAbsolute(r));
  };
  for (let dir = root; inside(dir); dir = p.dirname(dir)) {
    if (m.isFile(p.join(dir, "plumb.local.toml"))) return dir;
    if (p.dirname(dir) === dir) break;
  }
  return root;
}
