// Removes memory blocks by name before analysis, e.g. the SecuROM sections, whose data the
// analyzers otherwise spend hours decompiling as code.
// Usage: -preScript RemoveBlocks.java <block name>...
//@category TS2
import ghidra.app.script.GhidraScript;
import ghidra.program.model.mem.MemoryBlock;

public class RemoveBlocks extends GhidraScript {
	@Override
	public void run() throws Exception {
		for (String name : getScriptArgs()) {
			MemoryBlock block = currentProgram.getMemory().getBlock(name);
			if (block == null) {
				printerr("no block named " + name);
				continue;
			}
			currentProgram.getMemory().removeBlock(block, monitor);
			println("removed " + name);
		}
	}
}
