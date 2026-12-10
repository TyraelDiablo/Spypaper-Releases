package dev.spypaper.nodeeplava;

import net.minecraftforge.event.level.ChunkEvent;
import net.minecraftforge.fml.common.Mod;

@Mod("spypaper_nodeeplava")
public final class ForgeEntry {
    public ForgeEntry() {
        ChunkEvent.Load.BUS.addListener(e -> {
            if (e.isNewChunk()) Cleaner.safeClean(e.getChunk());
        });
    }
}
