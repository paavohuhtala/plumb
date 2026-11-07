# Toilet seat

The two plain base-game toilets (Toilet - Cheap, Toilet - Expensive) work as armchairs. Sims sit on them to recover comfort, autonomously when their comfort is low, and watch TV or read from there.

```
plumb build examples/mods/toilet-seat -o target/mods/ts2test-toilet-seat.package
```

Copy the package into the game's `Downloads` folder to try it. The stall toilet, the urinal and the expansion pack toilets are unchanged.

## What it does

- **Sit** is a new pie menu entry (toilet interaction 15) with comfort advertising. Autonomy only picks it below comfort 50, so armchairs win when there is one. The interaction allows sub-queue interactions, so the TV's Watch TV from the toilet is offered to the seated Sim.
- **Function - Sit** and **Function - Stand** are registered as the toilets' OBJf `sit` and `stand`. Everything that looks for a seat finds toilets next to armchairs, among them reading a book or a magazine, drinks and holding a baby. The game stands a seated Sim up through `stand` when the interaction ends.
- **TV** `Interaction - Toilet SubQ - Watch - TEST` accepts interaction 15 as well as Use (0). The Sim still has to face the TV from within 7 tiles in the same room.

All new trees are in `ToiletGlobals` at `0x2100`-`0x2106`, written as Sima. The toilet objects only get a TTAB entry, its string in every language, and the two OBJf hooks.

## Notes

- Sitting does not touch the bladder. Use is still the way to pee.
- Comfort recovers at 50 per hour up to 75, whatever the toilet's own Use tuning says.
- The toilets' TTAB and TTAs are replaced as a whole, so another mod that replaces them conflicts with this one.
