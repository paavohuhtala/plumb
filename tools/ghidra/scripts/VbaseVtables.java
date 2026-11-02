// Lists vtables that constructors store into virtual-base subobjects (MOV [reg + reg*1 + 4], imm),
// with the entry at a given vtable offset and, when that entry is an adjustor thunk, its jump target.
// Usage: -postScript VbaseVtables.java <output file> <slot offset> (hex)
//@category TS2
import java.io.File;
import java.io.PrintWriter;
import java.util.Map;
import java.util.TreeMap;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.Instruction;
import ghidra.program.model.listing.InstructionIterator;

public class VbaseVtables extends GhidraScript {
	private static final Pattern STORE =
		Pattern.compile("MOV dword ptr \\[E[A-Z]{2} \\+ E[A-Z]{2}\\*0x1 \\+ 0x4\\],0x([0-9a-f]+)");

	@Override
	public void run() throws Exception {
		String[] args = getScriptArgs();
		long slot = Long.parseLong(args[1].replaceFirst("^0x", ""), 16);
		Map<Long, String> vtables = new TreeMap<>();
		InstructionIterator it = currentProgram.getListing().getInstructions(true);
		while (it.hasNext() && !monitor.isCancelled()) {
			Instruction insn = it.next();
			Matcher m = STORE.matcher(insn.toString());
			if (m.matches()) {
				Function f = getFunctionContaining(insn.getAddress());
				vtables.putIfAbsent(Long.parseLong(m.group(1), 16),
					f == null ? insn.getAddress().toString() : f.getName() + "@" + f.getEntryPoint());
			}
		}
		try (PrintWriter w = new PrintWriter(new File(args[0]), "UTF-8")) {
			for (Map.Entry<Long, String> e : vtables.entrySet()) {
				Address vt = toAddr(e.getKey());
				String entry = "?";
				String target = "";
				try {
					Address fn = toAddr(getInt(vt.add(slot)) & 0xffffffffL);
					entry = fn.toString();
					Instruction insn = getInstructionAt(fn);
					for (int i = 0; insn != null && i < 4; i++, insn = insn.getNext()) {
						if (insn.getMnemonicString().equals("JMP")) {
							target = insn.getDefaultOperandRepresentation(0);
							break;
						}
					}
				}
				catch (Exception ex) {
					// not a readable vtable
				}
				w.printf("%s\t%s\t%s\t%s%n", vt, entry, target, e.getValue());
			}
		}
	}
}
