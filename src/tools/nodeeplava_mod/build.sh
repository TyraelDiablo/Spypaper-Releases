#!/bin/sh
# SpypaperNoDeepLava-mod.jar: tek jar Fabric + NeoForge + Forge (Minecraft 26.x, karıştırılmamış Mojang adları).
# Derlemek için oyun/yükleyici jar'ları gerekir; depoya girmez. MCJARS klasöründe: mc.jar (sunucu), fabric-loader,
# fabric-lifecycle-events, fabric-api-base, neoforge universal, bus, fancymodloader loader, forge universal,
# eventbus, javafmllanguage, fmlcore.
# Oyun jar'ları Java 25 (sınıf sürümü 69); javac 21 okuyabilsin diye sınıf başlıkları 65'e indirilmiş kopyalar kullanılır.
set -e
cd "$(dirname "$0")"
MCJARS=${MCJARS:-/home/claude/mcjars/v65}
CP=$(ls "$MCJARS"/*.jar | tr "\n" ":")
rm -rf out && mkdir out
javac --release 21 -nowarn -cp "$CP" -d out $(find src -name '*.java')
cp -r res/. out/
(cd out && jar cf ../../../ui/assets/plugins/SpypaperNoDeepLava-mod.jar .)
rm -rf out
