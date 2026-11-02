// Names functions (creating them if needed) and adds plate comments. Run without -readOnly.
// Usage: -postScript Rename.java <file of lines "address name [comment]">
//@category TS2
import java.io.File;
import java.nio.file.Files;

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.Function;
import ghidra.program.model.symbol.SourceType;

public class Rename extends GhidraScript {
	@Override
	public void run() throws Exception {
		for (String line : Files.readAllLines(new File(getScriptArgs()[0]).toPath())) {
			String[] parts = line.trim().split("\s+", 3);
			if (parts.length < 2 || parts[0].startsWith("#")) {
				continue;
			}
			Address a = toAddr(parts[0]);
			Function f = getFunctionAt(a);
			if (f == null) {
				f = createFunction(a, parts[1]);
			}
			if (f == null) {
				printerr("cannot create function at " + a);
				continue;
			}
			f.setName(parts[1], SourceType.USER_DEFINED);
			if (parts.length == 3) {
				f.setComment(parts[2]);
			}
		}
	}
}
