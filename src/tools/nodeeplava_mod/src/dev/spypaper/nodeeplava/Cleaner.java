package dev.spypaper.nodeeplava;

import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.LevelChunkSection;

/** Spypaper: yeni oluşan chunk'larda derin mağara lavını (Y -55 ve altı, tabanın 10 blok üstüne kadar) havaya çevirir.
 *  Paper eklentisi SpypaperNoDeepLava ile aynı kural. Fabric, NeoForge ve Forge girişleri bunu çağırır. */
public final class Cleaner {
    static final int LAVA_TOP = -55;
    static final int FLOOR_KEEP = 10;

    private static volatile boolean broken;

    private Cleaner() {}

    /** Girişlerin çağırdığı güvenli sürüm: yeni bir Minecraft sürümünde iç adlar değişirse sunucuyu düşürmez,
     *  bir kez uyarı yazıp kendini kapatır. */
    public static void safeClean(ChunkAccess chunk) {
        if (broken) return;
        try {
            clean(chunk);
        } catch (LinkageError | RuntimeException e) {
            broken = true;
            System.err.println("[Spypaper No Deep Lava] Not compatible with this Minecraft version; turned itself off: " + e);
        }
    }

    public static void clean(ChunkAccess chunk) {
        int minY = chunk.getMinY();
        int low = minY + FLOOR_KEEP;
        if (low > LAVA_TOP) return;                 // normal dünya (-64) ya da Nether: dokunulmaz
        BlockState air = Blocks.AIR.defaultBlockState();
        boolean changed = false;
        for (int s = (low - minY) >> 4; s <= (LAVA_TOP - minY) >> 4; s++) {
            LevelChunkSection sec = chunk.getSection(s);
            if (sec == null || sec.hasOnlyAir() || !sec.maybeHas(st -> st.getBlock() == Blocks.LAVA)) continue;
            int base = minY + (s << 4);
            for (int ly = 0; ly < 16; ly++) {
                int y = base + ly;
                if (y < low || y > LAVA_TOP) continue;
                for (int x = 0; x < 16; x++)
                    for (int z = 0; z < 16; z++)
                        if (sec.getBlockState(x, ly, z).getBlock() == Blocks.LAVA) {
                            sec.setBlockState(x, ly, z, air, false);
                            changed = true;
                        }
            }
        }
        if (changed) chunk.markUnsaved();
    }
}
