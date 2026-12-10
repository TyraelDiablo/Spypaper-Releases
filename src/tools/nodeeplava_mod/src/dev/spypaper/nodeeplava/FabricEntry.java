package dev.spypaper.nodeeplava;

import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerChunkEvents;

public final class FabricEntry implements ModInitializer {
    @Override
    public void onInitialize() {
        ServerChunkEvents.CHUNK_GENERATE.register((level, chunk) -> Cleaner.safeClean(chunk));
    }
}
