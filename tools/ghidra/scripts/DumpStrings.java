// Writes every defined string with the addresses (and functions) that reference it, one per
// line: address, string, then " from(function@entry)" for each reference.
// Usage: -postScript DumpStrings.java <output file>
//@category TS2
import java.io.File;
import java.io.PrintWriter;

import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.Data;
import ghidra.program.model.listing.DataIterator;
import ghidra.program.model.listing.Function;
import ghidra.program.model.symbol.Reference;

public class DumpStrings extends GhidraScript {
	@Override
	public void run() throws Exception {
		File out = new File(getScriptArgs()[0]);
		try (PrintWriter w = new PrintWriter(out, "UTF-8")) {
			DataIterator it = currentProgram.getListing().getDefinedData(true);
			while (it.hasNext() && !monitor.isCancelled()) {
				Data d = it.next();
				if (!d.hasStringValue()) {
					continue;
				}
				StringBuilder line = new StringBuilder();
				line.append(d.getAddress()).append('\t').append(d.getDefaultValueRepresentation()).append('\t');
				for (Reference r : getReferencesTo(d.getAddress())) {
					line.append(' ').append(r.getFromAddress());
					Function f = getFunctionContaining(r.getFromAddress());
					if (f != null) {
						line.append('(').append(f.getName()).append('@').append(f.getEntryPoint()).append(')');
					}
				}
				w.println(line);
			}
		}
	}
}
