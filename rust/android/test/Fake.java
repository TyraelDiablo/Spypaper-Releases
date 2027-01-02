import java.io.*;
import java.nio.file.*;
import java.time.*;
import java.time.format.*;

/** Denemedeki sahte Minecraft sunucusu: gerçeği gibi logs/latest.log yazar, `stop` ile kapanır. */
class Fake {
    static synchronized void say(String m) throws IOException {
        String line = "[" + LocalTime.now().format(DateTimeFormatter.ofPattern("HH:mm:ss")) + "] [Server thread/INFO]: " + m;
        System.out.println(line);
        Files.write(Paths.get("logs/latest.log"), (line + "\n").getBytes("UTF-8"), StandardOpenOption.CREATE, StandardOpenOption.APPEND);
    }

    public static void main(String[] a) throws Exception {
        Files.createDirectories(Paths.get("logs"));
        Files.deleteIfExists(Paths.get("logs/latest.log"));
        say("Starting minecraft server version 26.3");
        say("Done (1.0s)! For help, type \"help\"");
        say("Ali joined the game");
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in));
        for (String l; (l = in.readLine()) != null; ) {
            if (l.equals("stop")) {
                say("Stopping the server");
                say("Stopping server");
                return;
            }
        }
        Thread.sleep(600_000); // Spypaper kapandı ama sunucu sürüyor
    }
}
