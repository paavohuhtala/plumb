// Decompiles functions to C, each preceded by its callers and callees. An address with no
// function around it but an instruction at it gets a function created there.
// Usage: -postScript Decompile.java <output file> <address or function name>...
//@category TS2
import java.io.File;
import java.io.PrintWriter;

import ghidra.app.decompiler.DecompInterface;
import ghidra.app.decompiler.DecompileResults;
import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.Instruction;

public class Decompile extends GhidraScript {
	@Override
	public void run() throws Exception {
		String[] args = getScriptArgs();
		DecompInterface decompiler = new DecompInterface();
		decompiler.openProgram(currentProgram);
		try (PrintWriter w = new PrintWriter(new File(args[0]), "UTF-8")) {
			for (int i = 1; i < args.length; i++) {
				Function f = resolve(args[i]);
				if (f == null) {
					w.println("// no function at " + args[i] + "; instructions from there:");
					listInstructions(w, args[i]);
					continue;
				}
				w.println("// ==== " + f.getName() + " @ " + f.getEntryPoint());
				for (Function c : f.getCallingFunctions(monitor)) {
					w.println("// caller: " + c.getName() + " @ " + c.getEntryPoint());
				}
				for (Function c : f.getCalledFunctions(monitor)) {
					w.println("// callee: " + c.getName() + " @ " + c.getEntryPoint());
				}
				DecompileResults r = decompiler.decompileFunction(f, 300, monitor);
				w.println(r.decompileCompleted() ? r.getDecompiledFunction().getC() : "// failed: " + r.getErrorMessage());
			}
		}
		decompiler.dispose();
	}

	private void listInstructions(PrintWriter w, String arg) {
		try {
			Instruction insn = getInstructionContaining(toAddr(arg.replaceFirst("^0x", "")));
			for (int n = 0; insn != null && n < 60; n++, insn = insn.getNext()) {
				w.println("//   " + insn.getAddress() + "  " + insn);
			}
		}
		catch (Exception e) {
			w.println("//   " + e);
		}
	}

	private Function resolve(String arg) {
		try {
			Address a = toAddr(Long.parseUnsignedLong(arg.replaceFirst("^0x", ""), 16));
			Function f = getFunctionContaining(a);
			if (f == null && getInstructionAt(a) != null) {
				// Analysis missed this function; create it (not saved in read-only runs).
				f = createFunction(a, null);
			}
			if (f != null) {
				return f;
			}
		}
		catch (NumberFormatException e) {
			// Not an address; try it as a name.
		}
		return getGlobalFunctions(arg).stream().findFirst().orElse(null);
	}
}
