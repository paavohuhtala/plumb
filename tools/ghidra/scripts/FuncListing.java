// Writes the disassembly of whole functions, one instruction per line as "address  text", so a
// listing can be searched with grep (e.g. every operand-byte read in a primitive handler).
// Usage: -postScript FuncListing.java <output file> <function address or name>...
//@category TS2
import java.io.File;
import java.io.PrintWriter;

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.Instruction;
import ghidra.program.model.listing.InstructionIterator;

public class FuncListing extends GhidraScript {
	@Override
	public void run() throws Exception {
		String[] args = getScriptArgs();
		try (PrintWriter w = new PrintWriter(new File(args[0]), "UTF-8")) {
			for (int i = 1; i < args.length; i++) {
				Function f = resolve(args[i]);
				if (f == null) {
					w.println("// no function at " + args[i]);
					continue;
				}
				w.println("// ==== " + f.getName() + " @ " + f.getEntryPoint());
				InstructionIterator it = currentProgram.getListing().getInstructions(f.getBody(), true);
				while (it.hasNext() && !monitor.isCancelled()) {
					Instruction insn = it.next();
					w.println(insn.getAddress() + "  " + insn);
				}
			}
		}
	}

	private Function resolve(String s) {
		try {
			Address a = toAddr(s);
			if (a != null) {
				Function f = getFunctionAt(a);
				return f != null ? f : getFunctionContaining(a);
			}
		} catch (Exception e) {
			// not an address; try a name
		}
		for (Function f : currentProgram.getFunctionManager().getFunctions(true)) {
			if (f.getName().equals(s)) {
				return f;
			}
		}
		return null;
	}
}
