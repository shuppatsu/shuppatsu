// Ghidra headless script: creates a function at every entry of a Windows CE `.pdata` section
// (8-byte entries, the function's start VA first). Ghidra skips the exception data of SH-4
// images ("unsupported architecture"), and its own analysis finds only about 70 % of the
// Dreamcast exe's functions (docs/re/dreamcast.md §10).
import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.mem.MemoryBlock;

public class CreatePdataFunctions extends GhidraScript {
    @Override
    public void run() throws Exception {
        MemoryBlock pdata = currentProgram.getMemory().getBlock(".pdata");
        if (pdata == null) {
            println("no .pdata section");
            return;
        }
        int made = 0;
        long size = pdata.getSize();
        for (long off = 0; off + 8 <= size; off += 8) {
            int va = currentProgram.getMemory().getInt(pdata.getStart().add(off));
            if (va == 0) break;
            Address a = toAddr(va & 0xffffffffL);
            if (getFunctionAt(a) != null) continue;
            disassemble(a);
            if (createFunction(a, null) != null) made++;
        }
        println("created " + made + " functions from .pdata");
    }
}
