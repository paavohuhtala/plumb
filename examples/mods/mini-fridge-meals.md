# Mini fridge meals

The "MMM" Mini Fridge (0xEE841380) cooks every meal type and stores and returns leftovers, like the full-size fridges. It keeps its small food capacity (80 units against 200 for the EconoCool).

```
plumb build examples/mods/mini-fridge-meals -o target/mods/ts2test-mini-fridge-meals.package
```

Copy the package into the game's `Downloads` folder to try it. Fridges already in a save keep their old interaction table, so sell and buy the mini fridge again.

## Why the mini fridge is limited

Its menus are the same as any fridge's: Have Meal, Serve Meal, Serve Dessert and the rest are all in its pie menu. Two things set it apart:

- **Cook types.** Its `Function - Init` (`0x100F`) sets attribute 2, "Restrict Cook Types?", to 1. `Function Test - Cook` (`0x2031`, FridgeGlobals) checks that attribute on the fridge and, when it is 1, clears cook types 1, 2 and 4 to 10 from the types the lot can cook. Only types 0 and 3 are left, which is snacks and grilled food.
- **Leftovers.** It has no Get Leftovers interaction, and the dishes skip it: `Test - Mini Fridge?` (`0x2098`, FoodDish_Globals) is true for its GUID, and both `Interaction - Store LeftOvers TEST` and `Find - Closest Refrigerator` skip any fridge it matches. Its animation tables also end before the leftover animations, which sit at adult and child 33 and object 38 and 39.

## What it does

- `Function - Init` of the mini fridge no longer sets the attribute.
- **Get Leftovers** (the fridges' trees `0x208B` and `0x208C`) is a new interaction 22 of the mini fridge, with the string in every language copied from the other fridges.
- `Test - Mini Fridge?` is always false, so Store Leftovers on a dish finds the mini fridge. It is in a semi-global shared by the 11 food dish objects, and nothing else calls it.
- The mini fridge's four animation tables get the leftover entries. The mini fridge has no animation for putting leftovers away, so they point at its Put Away Groceries animations (`minifridge-put-marketBasket`, adult, child and object). Those fire the same event 102 that snaps the held dish into the fridge, so the game's leftover event trees work unchanged. Getting leftovers uses the mini fridge's own ingredient tray animations.

## Notes

- The mini fridge's `Function - Init`, interaction table, interaction strings and animation tables are replaced as a whole, so another mod that replaces them conflicts with this one. The same goes for `Test - Mini Fridge?`.
- The put-away animation is made for a basket of groceries, so the Sim's hands and the dish may not look right.
- Cooking still needs the lot's usual cook and prep objects (a stove and a counter); the mini fridge only supplies the food units.
