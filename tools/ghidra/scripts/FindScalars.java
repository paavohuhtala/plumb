// Lists instructions that use any of the given constants as an operand, with their functions.
// Usage: -postScript FindScalars.java <output file> <value>... (values in hex)
//@category TS2
import java.io.File;
import java.io.PrintWriter;
import java.util.HashSet;
import java.util.Set;

import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.Instruction;
import ghidra.program.model.listing.InstructionIterator;
import ghidra.program.model.scalar.Scalar;

public class FindScalars extends GhidraScript {
	@Override
	public void run() throws Exception {
		String[] args = getScriptArgs();
		Set<Long> values = new HashSet<>();
		for (int i = 1; i < args.length; i++) {
			values.add(Long.parseLong(args[i].replaceFirst("^0x", ""), 16));
		}
		try (PrintWriter w = new PrintWriter(new File(args[0]), "UTF-8")) {
			InstructionIterator it = currentProgram.getListing().getInstructions(true);
			while (it.hasNext() && !monitor.isCancelled()) {
				Instruction insn = it.next();
				for (int op = 0; op < insn.getNumOperands(); op++) {
					for (Object o : insn.getOpObjects(op)) {
						if (o instanceof Scalar s && values.contains(s.getUnsignedValue())) {
							Function f = getFunctionContaining(insn.getAddress());
							w.printf("%x\t%s\t%s%n", s.getUnsignedValue(), insn.getAddress(),
								insn + (f == null ? "" : "\t" + f.getName() + "@" + f.getEntryPoint()));
						}
					}
				}
			}
		}
	}
}
