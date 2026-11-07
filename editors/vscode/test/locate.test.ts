import { describe, expect, it } from "vitest";

import { type Machine, resolveExecutable, workingFolder } from "../src/locate";

const windows = (files: string[], PATH: string): Machine => ({
  platform: "win32",
  env: { Path: PATH },
  isFile: (p) => files.includes(p),
});

describe("finding plumb", () => {
  it("searches only PATH's absolute folders, never the working folder", () => {
    const m = windows(["C:\\tools\\plumb.exe", "plumb.exe", "C:\\mod\\plumb.exe"], ".;C:\\empty;C:\\tools");
    expect(resolveExecutable("plumb", m)).toBe("C:\\tools\\plumb.exe");
    expect(resolveExecutable(".\\plumb", m)).toBeUndefined();
    expect(resolveExecutable("bin/plumb", m)).toBeUndefined();
  });

  it("takes an absolute path as it is", () => {
    const m = windows(["D:\\plumb\\plumb.exe"], "");
    expect(resolveExecutable("D:\\plumb\\plumb.exe", m)).toBe("D:\\plumb\\plumb.exe");
    expect(resolveExecutable("D:\\plumb\\plumb", m)).toBe("D:\\plumb\\plumb.exe");
    expect(resolveExecutable("D:\\other\\plumb.exe", m)).toBeUndefined();
  });

  it("reads PATH on other platforms", () => {
    const m: Machine = { platform: "linux", env: { PATH: "bin:/usr/bin" }, isFile: (p) => p === "/usr/bin/plumb" };
    expect(resolveExecutable("plumb", m)).toBe("/usr/bin/plumb");
  });
});

describe("the working folder", () => {
  it("is the nearest folder with plumb.local.toml up to the workspace, else the source root", () => {
    const m = windows(["C:\\repo\\plumb.local.toml"], "");
    expect(workingFolder("C:\\repo\\tests\\mod", "C:\\repo", m)).toBe("C:\\repo");
    expect(workingFolder("C:\\other\\mod", "C:\\other", m)).toBe("C:\\other\\mod");
  });
});
