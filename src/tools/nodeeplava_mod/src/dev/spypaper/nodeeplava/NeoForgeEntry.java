package dev.spypaper.nodeeplava;

import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.level.ChunkEvent;

@Mod("spypaper_nodeeplava")
public final class NeoForgeEntry {
    public NeoForgeEntry() {
        NeoForge.EVENT_BUS.addListener(ChunkEvent.Load.class, e -> {
            if (e.isNewChunk()) Cleaner.safeClean(e.getChunk());
        });
    }
}
