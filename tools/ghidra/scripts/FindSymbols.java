// Lists symbols whose names match a regular expression, with their functions.
// Usage: -postScript FindSymbols.java <output file> <regex>
//@category TS2
import java.io.File;
import java.io.PrintWriter;
import java.util.regex.Pattern;

import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.Function;
import ghidra.program.model.symbol.Symbol;
import ghidra.program.model.symbol.SymbolIterator;

public class FindSymbols extends GhidraScript {
	@Override
	public void run() throws Exception {
		String[] args = getScriptArgs();
		Pattern pattern = Pattern.compile(args[1]);
		try (PrintWriter w = new PrintWriter(new File(args[0]), "UTF-8")) {
			SymbolIterator it = currentProgram.getSymbolTable().getAllSymbols(true);
			while (it.hasNext() && !monitor.isCancelled()) {
				Symbol s = it.next();
				if (pattern.matcher(s.getName(true)).find()) {
					Function f = getFunctionContaining(s.getAddress());
					w.println(s.getAddress() + "\t" + s.getName(true) + (f == null ? "" : "\t" + f.getName() + "@" + f.getEntryPoint()));
				}
			}
		}
	}
}
