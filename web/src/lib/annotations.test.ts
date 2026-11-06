import { expect, test } from "vitest";
import type { Source } from "../api/Source";
import { commentsOf, describeVariable, isVariable, nodeAddress, slotOf, treeAddress, variablesOf } from "./annotations";

test("annotation addresses are on the tree's entity key, without its owner", () => {
  expect(treeAddress("plumb:BHAV/7f61cd20/2005")).toBe("plumb:tree/7F61CD20/2005");
  expect(treeAddress("plumb:tree/7F61CD20/2005?owner=7F2785FB")).toBe("plumb:tree/7F61CD20/2005");
  expect(nodeAddress("plumb:BHAV/7F61CD20/2005", 15)).toBe("plumb:tree/7F61CD20/2005#n15");
});

test("locals and temps with their web are variables; parameters, fields and nodes aren't", () => {
  expect(isVariable("plumb:tree/7F61CD20/2005#local[0]@n17")).toBe(true);
  expect(isVariable("plumb:tree/7F61CD20/2005#temp[0]@entry")).toBe(true);
  expect(isVariable("plumb:tree/7F61CD20/2005#param[0]")).toBe(false);
  expect(isVariable("plumb:field/12/21")).toBe(false);
  expect(slotOf("plumb:tree/7F61CD20/2005#local[0]@n17")).toBe("local[0]");
});

test("a source's annotations by node and by address, and a variable as its hover shows it", () => {
  const address = "plumb:tree/7F61CD20/2005#local[0]@n17";
  const source = {
    annotations: {
      path: "annotations/semiglobals/videogame_globals/2005 interaction-play.toml",
      stale: false,
      variables: [{ address, name: "menu_obj", type: null }],
      comments: [{ node: 2, text: "Pick the channel" }],
    },
  } as Source;
  expect(commentsOf(source).get(2)).toBe("Pick the channel");
  expect(describeVariable(variablesOf(source).get(address))).toBe("menu_obj");
  expect(describeVariable({ address, name: "best", type: "i16" })).toBe("best: i16");
  expect(describeVariable(undefined)).toBeUndefined();
  expect(commentsOf({ annotations: null } as Source).size).toBe(0);
});
