// Lists references to addresses: the referencing instruction or data, its function, and the
// reference type. For data addresses it also prints the initial 32-bit value.
// Usage: -postScript Xrefs.java <output file> <address>...
//@category TS2
import java.io.File;
import java.io.PrintWriter;

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.Instruction;
import ghidra.program.model.symbol.Reference;

public class Xrefs extends GhidraScript {
	@Override
	public void run() throws Exception {
		String[] args = getScriptArgs();
		try (PrintWriter w = new PrintWriter(new File(args[0]), "UTF-8")) {
			for (int i = 1; i < args.length; i++) {
				Address target = toAddr(args[i].replaceFirst("^0x", ""));
				String value;
				try {
					value = String.format("%08x", getInt(target));
				}
				catch (Exception e) {
					value = "?";
				}
				w.println("== " + target + " (initial dword " + value + ")");
				for (Reference r : getReferencesTo(target)) {
					Address from = r.getFromAddress();
					Instruction insn = getInstructionAt(from);
					Function f = getFunctionContaining(from);
					w.printf("  %s %-8s %-40s %s%n", from, r.getReferenceType(), insn == null ? "(data)" : insn.toString(),
						f == null ? "" : f.getName() + "@" + f.getEntryPoint());
				}
			}
		}
	}
}
