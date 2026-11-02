// Lists instructions whose text matches a regex, with their functions and the next few instructions.
// Usage: -postScript InsnGrep.java <output file> <regex> [following instruction count]
// Instruction text is Ghidra's listing form, e.g. "TEST byte ptr [ESI + 0x23],0x2".
//@category TS2
import java.io.File;
import java.io.PrintWriter;
import java.util.regex.Pattern;

import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.Instruction;
import ghidra.program.model.listing.InstructionIterator;

public class InsnGrep extends GhidraScript {
	@Override
	public void run() throws Exception {
		String[] args = getScriptArgs();
		Pattern pattern = Pattern.compile(args[1]);
		int follow = args.length > 2 ? Integer.parseInt(args[2]) : 0;
		try (PrintWriter w = new PrintWriter(new File(args[0]), "UTF-8")) {
			InstructionIterator it = currentProgram.getListing().getInstructions(true);
			while (it.hasNext() && !monitor.isCancelled()) {
				Instruction insn = it.next();
				String s = insn.toString();
				if (!pattern.matcher(s).find()) {
					continue;
				}
				Function f = getFunctionContaining(insn.getAddress());
				StringBuilder b = new StringBuilder(s);
				Instruction n = insn.getNext();
				for (int i = 0; n != null && i < follow; i++, n = n.getNext()) {
					b.append(" ; ").append(n);
				}
				w.printf("%s\t%s\t%s%n", insn.getAddress(), f == null ? "?" : f.getName() + "@" + f.getEntryPoint(), b);
			}
		}
	}
}
