# Spypaper Privacy Notice

**Version 2.0 · Applies to Spypaper 3.1 and later**

> If this English version conflicts with the Turkish version ([GIZLILIK.md](GIZLILIK.md)), the Turkish version prevails.

This notice explains what data Spypaper ("Software") processes, where it is stored and when it is sent to third parties.

## In short

- Spypaper **runs on your computer**. It sends no data to the developer (Serkan Aynacı). There is **no** telemetry, usage analytics, advertising or crash reporting.
- External connections are made for actions **you start**, such as updating server software and asking Esplora a question. There are two exceptions: the startup check for a new Spypaper version on GitHub (see 2.4) and downloading player heads from Mojang (see 2.5); both can be turned off.
- If you use Esplora, information about your server (including player names and logs) is sent to **the AI provider you choose**.

## 1. Data processed on your computer

The Software **locally** reads and displays files in your Minecraft server folder:

| Data | Source | Purpose |
|---|---|---|
| Player names and UUIDs | `usercache.json`, `whitelist.json`, `ops.json`, `banned-*.json` | Player list, permissions and bans |
| Inventory, position, death location, statistics | `world/playerdata/*.dat`, `world/stats/*.json` | Players page |
| Chat, join/leave, death and command records | `logs/latest.log`, `logs/*.log.gz` | Console, Log and Dashboard |
| Crash reports | `crash-reports/` | Esplora context (sent only if you ask a question) |
| Server settings | `server.properties` and config files | Settings page |

This data is not copied elsewhere or uploaded by the Software. Backups are written to the `backups/` folder inside your server folder.

### Data the Software stores itself

`config.json` (next to the Software, or in `spypaper/` in your user data folder if that location is not writable):

- Panel settings (language, theme, font size…)
- Server profiles (name, folder, Java path, RAM, safe mode level)
- **PIN**: not in plain text, but hashed with PBKDF2-HMAC-SHA256 (200,000 iterations, random salt)
- **AI API key**: on Windows, encrypted with DPAPI bound to your Windows account. *On other systems the key is only base64-obfuscated; this is not encryption.*
- The contact information you entered for PaperMC (if any)
- Browsers paired with **Spypaper Remote** or signed in to the headless version (see 2.3): device name (e.g. "iPhone · Safari"), pairing and last connection times, the access level you gave, and only the SHA-256 hash of the session key
- Your server **notes** (plain text; don't write passwords), the maintenance schedule and crash watchdog / backup limit settings
- The **Danger Zone PIN** (set if the server has no PIN): stored only as a PBKDF2 hash, like the server PIN
- Player **homes** (name, dimension, coordinates), the **server info** you write for Esplora, and Content Editor items
- **Anti-Cheat** settings and the Permission Guard's allowed OP list (player names)
- While maintenance is running: the whitelist and MOTD from before maintenance. The whitelist is also written to `backups/whitelist_maintenance.json` in the server folder and deleted when maintenance ends.

If you connect Google Drive, the connection key is kept in `gdrive_token.json`; if you use *Connect Without Port Forwarding*, the playit agent key is kept in playit's own folder (`playit_gg/playit.toml`). Do not share these files.

Player head images are cached in `cache/skins/` next to the Software and Modrinth icons in `cache/modrinth/`. Images and audio you add in the Content Editor are kept in `spypaper_content/` in the server folder. When Anti-Cheat is on, the names and verification dates of verified players (`verified.json`) and protection events (`guard.log`: player name and what happened) are written to `spypaper_guard/` in the server folder; IP addresses are not written.

If you turn on *Start with the computer*, the Software's path is written to the registry on Windows (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`) or to your autostart folder on Linux and macOS; turning it off removes it.

If *Save chats on this computer* is on (the default), Esplora chats are stored **only on this computer** as JSON files under `esplora_chats/<server>/` in the Software's folder: your questions, Esplora's answers, the data notes you approved, and their times. **Images you send are not saved**; only their count is kept. Up to 100 chats are kept per server; older ones are deleted. These files are not sent anywhere; however, if you continue a saved chat, the earlier messages are sent again to the AI provider you chose, as with every question. In Esplora → **History** you can delete chats one by one or all at once, and turn saving off.

## 2. Data sent to third parties

### 2.1 Server software and Java downloads (Update window, Java Manager)

When you open the Update window or download, or click *Download Java* in the Java Manager, the Software connects to the official servers of the software you select:

| Service | Address |
|---|---|
| PaperMC | fill.papermc.io |
| PurpurMC | api.purpurmc.org |
| Mojang | piston-meta.mojang.com, piston-data.mojang.com |
| FabricMC | meta.fabricmc.net |
| Minecraft Forge | files.minecraftforge.net, maven.minecraftforge.net |
| NeoForged | maven.neoforged.net |
| Eclipse Adoptium (Java) | api.adoptium.net, github.com |

Sent: your IP address (as with any internet connection), the requested version, and a User-Agent containing "Spypaper/version". If you entered the **contact information** PaperMC asks for, it is included in the User-Agent. Your server files, player data and logs are **not** sent.

### 2.2 Esplora (AI assistant)

When you send Esplora a question (typed or via a preset button), the following is sent to **the provider you selected** in ☰ → AI Settings:

- Your question, earlier messages in that chat and any **images** you attach (screenshots; up to 4 per message)
- Server name, software, Minecraft version, state, jar and Java path, RAM limits, safe mode level
- Online and known **player names** (up to 60)
- Plugin / mod list
- Selected `server.properties` values (MOTD, port, whitelist, difficulty, etc.)
- A summary of the day (player, death, lag and error counts)
- The last **60 log lines** (which may contain chat messages and player names) and recent error/warning lines
- The first lines of the **most recent crash report** from the last 7 days (if any)
- The **server info** you wrote for Esplora (Esplora → Server Info)
- When relevant to the question, parts of the server's **configuration files** (e.g. `spigot.yml`, `config/paper-world-defaults.yml`, the `config.yml` of a plugin named in the question). Values such as passwords, tokens, API keys, database credentials and webhook URLs are replaced with `***` before sending; still, don't put personal data in configuration files.

You decide which of these items are sent in Esplora → **Data Permissions**: each data type can be *No access*, *Ask first* (you're asked each time) or *Allowed*. The list above is the default. In addition, only if you allow it and Esplora asks for a named player, the following may be sent:

- A player's **coordinates** (last position, last death point, saved homes), **advancements**, **inventory** (including armor, offhand and ender chest) and **values** (health, food, XP, game mode, statistics)
- Player names on the whitelist, ban and OP lists; the backup list and maintenance schedule; teams and members; Content Editor items; Anti-Cheat settings and recent events (contain player names); your server notes (off by default)

If **In-Game AI** (Bots page; off by default) is on, messages that players write to `@esplora` or to a bot are sent to the same provider together with the player's name; server information is not added to these requests. If you translate with AI in the Spypaper Language Wizard, only interface texts are sent.

By default you're asked for each request; if you choose *Always allow*, that data type is sent without asking from then on.

Providers and their privacy policies:

- Anthropic: https://www.anthropic.com/legal/privacy
- Google (Gemini API): https://ai.google.dev/gemini-api/terms
- OpenAI: https://openai.com/policies/privacy-policy
- Any other OpenAI-compatible service or local model (e.g. Ollama, LM Studio): that service's own policy. With a local model, data does not leave your computer.

These providers process data under their own policies, and their servers may be located outside your country. Using Esplora is entirely up to you; no data is sent unless you enter an API key.

### 2.3 Spypaper Remote (phone) and use in a browser

Spypaper Remote is **off by default**. If you turn it on, the Software runs a small web server on your computer and serves the panel only to devices you paired with a one-time code (QR). You choose what a device may do when pairing it:

- **Watch only**: server state, RAM/CPU, console and log lines (including chat), players and their inventories, the map.
- **Start, stop and maintenance**: the above plus these actions.
- **Full access**: the same panel as on the computer.

With the first two levels **IP addresses are hidden**, and configuration files, notes, Esplora chats and passwords are not sent to the device. No data goes to third parties; it travels between your phone and your computer on your local network or a network you set up yourself (such as Tailscale). The connection is unencrypted HTTP: use it only on networks you trust and do not expose it by forwarding a port. You can remove devices in the Remote window at any time.

The headless version (`serve`) works the same way; by default it can only be opened on the device it runs on.

### 2.4 Spypaper update check

If *Check for updates on startup* is on (the default), the Software asks GitHub (`api.github.com`) for the latest Spypaper version each time it starts. The request contains only standard connection data (your IP address) and a User-Agent with Spypaper's version; no data about your servers, players or settings is sent. If you accept an update, the new version is downloaded from GitHub and verified with its SHA-256 hash. See the [GitHub Privacy Statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement) for how GitHub handles data. You can turn the check off in ☰ → *Check for updates on startup*.

### 2.5 Player heads (Mojang)

If *Show player heads* is on (the default), the Players page downloads players' skins from Mojang: for premium players the player's UUID is sent to `sessionserver.mojang.com`, for offline players the player name is sent to `api.mojang.com`; the image comes from `textures.minecraft.net`. Images are cached for 1 day. See the [Microsoft Privacy Statement](https://privacy.microsoft.com/privacystatement). Turn it off with ☰ → *Show player heads*.

### 2.6 Modrinth and Newgrounds (when you start it)

- When you click **Check for updates**, the SHA-1 hashes of your installed `.jar` files (not the files themselves) are sent to `api.modrinth.com` to find newer versions. This happens only when you click the button; there are no background checks. See the [Modrinth Privacy Policy](https://modrinth.com/legal/privacy).

- When you search in the **Modrinth** tab, your search text, the selected Minecraft version and loader are sent to `api.modrinth.com`; plugins/mods/resource packs and icons are downloaded from `cdn.modrinth.com`. See the [Modrinth Privacy Policy](https://modrinth.com/legal/privacy).
- When you click *Install* on the **Anti-Cheat** page, the GrimAC anti-cheat plugin and its dependencies are downloaded from `api.modrinth.com` / `cdn.modrinth.com`, sending your server version and loader.
- When you enter a Newgrounds ID in the **Content Editor** and click *Fetch*, that ID's page is downloaded from `www.newgrounds.com` and the audio from `audio.ngfiles.com`. See the [Newgrounds Privacy Policy](https://www.newgrounds.com/wiki/help-information/privacy-policy). Tracks belong to their artists; only add tracks you have permission to use.

### 2.7 Resource pack sharing

If you turn on *Let Spypaper share the resource pack* in the Content Editor, the Software runs a small web server on the port you choose (default 8766) that only serves the generated resource pack file. The IP addresses of players downloading the pack reach your computer through this connection but are not written to disk. When **Bot Verification** is on, these IP addresses and download times are kept in memory only (at most the last 1000 downloads) to compare them with the IP in the server log of a player who logs in, and are cleared when the Software closes. This option is off by default.

### 2.8 Discord notifications

If you turn on notifications on a server's **Discord** page and enter a webhook URL, the Software sends a message to that URL (`discord.com`) for the events you choose. Messages include your server's name and, depending on the event: that the server started, stopped or crashed (with its exit code), the name of a player who joined, left or died and the death message, an advancement earned, maintenance starting or ending, scheduled task results and, if **Chat messages** is on, the player's name and what they wrote. IP addresses are never sent. The webhook URL is stored encrypted in `config.json` (DPAPI on Windows). See the [Discord Privacy Policy](https://discord.com/privacy). The feature is off by default; the *Deaths*, *Advancements*, *Chat* and *Scheduled tasks* events are not sent unless you select them separately.

### 2.9 Google Drive backup

If you connect Google Drive on the *Maintenance & Backup* page, your world backups (world files and the player data in them) are uploaded to **your own Drive account**. The Software asks only for the `drive.file` permission, which covers files it created itself, and for your account's email address; it cannot see your other files. Nothing is sent to the Developer. See the [Google Privacy Policy](https://policies.google.com/privacy). You can disconnect on the same page; backups already on Drive are not deleted.

### 2.10 Other services used only when you start them

| Feature | Address | What is sent |
|---|---|---|
| Connect Without Port Forwarding | api.playit.gg, playit.gg | Your Playit agent key and the tunnel request; player traffic passes through Playit's servers |
| Lag Analysis (spark) | spark.lucko.me | The spark plugin on your server uploads a performance report; anyone with the link can view it |
| Bedrock Connection | download.geysermc.org | Download request |
| CurseForge add-ons | api.curseforge.com | Search text and your own CurseForge API key |
| Ready-made maps | raw.githubusercontent.com, github.com | Download request |
| Game Files | piston-meta.mojang.com, resources.download.minecraft.net | Download request (only with your consent; your own Minecraft installation is checked first) |
| Bedrock server | net-secondary.web.minecraft-services.net, www.minecraft.net | Download request |
| Bots | api.mojang.com | The bot's name (to check whether a real account has it) |

### 2.11 Other connections

- The **Live Map** page opens the map address you configured (default `http://localhost:8100`).
- Documentation links in the drawer open in your default browser.

## 3. Your responsibilities as a server owner

You are the **data controller** for the personal data of players who connect to your server (player names, IP addresses, chat content); the Software is only a tool you use. You may have obligations under the GDPR, Türkiye's Law No. 6698 (KVKK) or local law. In particular:

- If you use Esplora, you may need to inform players that logs containing their names and chat may be sent to an AI provider abroad.
- If you turn on player events or chat in Discord notifications, inform your players that their names and chat messages are posted to a Discord channel.
- Some Minecraft players may be children; take extra care with their data.
- Keep your backups and `config.json` secure and do not share them.

## 4. Deleting your data

- Delete `config.json` to remove the data the Software stores.
- Revoke your API key in your provider's dashboard.
- For data already sent to a provider, refer to that provider's privacy policy; the Developer has no access to it.

## 5. Changes

This notice may change when the Software is updated. Changes that add new data transfers will be noted in the release notes.

## 6. Contact

Serkan Aynacı (TyraelDiablo) · Questions and reports: [GitHub Issues](https://github.com/TyraelDiablo/Spypaper-Releases/issues)
