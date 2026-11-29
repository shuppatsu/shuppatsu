// Ghidra headless post-script: print the instructions of address ranges, for call sites whose
// stack arguments the decompiler drops. Writes <outdir>/<start>.txt; the output is
// game-derived and must stay in gitignored re/.
// Args: <outdir> <hex start> <hex end> [<hex start> <hex end>]...
import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.*;
import java.io.*;

public class ListingAt extends GhidraScript {
    @Override
    public void run() throws Exception {
        String[] args = getScriptArgs();
        File out = new File(args[0]);
        out.mkdirs();
        Listing listing = currentProgram.getListing();
        for (int i = 1; i + 1 < args.length; i += 2) {
            Address a = toAddr(Long.parseLong(args[i].replace("0x", ""), 16));
            Address b = toAddr(Long.parseLong(args[i + 1].replace("0x", ""), 16));
            String name = String.format("%08x", a.getOffset());
            try (PrintWriter w = new PrintWriter(new File(out, name + ".txt"), "UTF-8")) {
                InstructionIterator it = listing.getInstructions(a, true);
                while (it.hasNext()) {
                    Instruction ins = it.next();
                    if (ins.getAddress().compareTo(b) >= 0) {
                        break;
                    }
                    w.printf("%s  %s%n", ins.getAddress(), ins);
                }
            }
        }
    }
}
