package io.github.tyraeldiablo.spypaper;

import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.os.Build;

/** Termux'ta komut çalıştırır (RUN_COMMAND). Betikler standart girdiden gider: `pgrep` kendi satırını bulmasın. */
final class Termux {
    static final String APP = "com.termux";
    static final String PERMISSION = "com.termux.permission.RUN_COMMAND";
    static final String SERVE = "serve", CODE = "code", STOP = "stop";
    /** Java kurulu değil. */
    static final int NO_JAVA = 3;

    /** Termux'a bir kez yapıştırılır: dışarıdan komuta izin verir, Java'yı kurar. */
    static final String SETUP = "mkdir -p ~/.termux && echo 'allow-external-apps=true' >> ~/.termux/termux.properties; "
            + "pkg --check-mirror upgrade -y -o Dpkg::Options::=--force-confold && pkg install -y openjdk-25";

    /** $1: APK'daki program, $2: APK'nın kimliği. APK yenilenince program da yenilenir; ayarlar ve sunucular yanında durur. */
    private static final String SERVE_SH = String.join("\n",
            "cd ~ || exit 1",
            "command -v java > /dev/null || exit " + NO_JAVA,
            "if [ ! -x spypaper-headless ] || [ \"$(cat .spypaper-apk 2> /dev/null)\" != \"$2\" ]; then",
            "  cp \"$1\" spypaper-headless.new && chmod 700 spypaper-headless.new && mv -f spypaper-headless.new spypaper-headless"
                    + " && printf %s \"$2\" > .spypaper-apk || exit 4",
            "fi",
            "termux-wake-lock",
            "./spypaper-headless serve > .spypaper-serve.log 2>&1 < /dev/null",
            "r=$?",
            "termux-wake-unlock",
            "grep -v '#k=' .spypaper-serve.log | tail -n 8 >&2",
            "exit $r", "");

    /** Son giriş kodu: kullanılan kodun yerine hemen yenisi yazılır. */
    private static final String CODE_SH = String.join("\n",
            "for i in 1 2 3 4 5 6 7 8 9 10; do",
            "  k=$(grep -o '#k=[A-Z0-9-]*' ~/.spypaper-serve.log 2> /dev/null | tail -n 1)",
            "  [ -n \"$k\" ] && echo \"$k\" && exit",
            "  sleep 0.5",
            "done", "");

    /** Ctrl+C gibi: açık sunucular kaydedilip kapatılır. */
    private static final String STOP_SH = "pkill -INT -f '^\\./spypaper-headless serve'\n";

    private Termux() {}

    static boolean installed(Context c) {
        try {
            c.getPackageManager().getPackageInfo(APP, 0);
            return true;
        } catch (PackageManager.NameNotFoundException e) {
            return false;
        }
    }

    static boolean allowed(Context c) {
        return c.checkSelfPermission(PERMISSION) == PackageManager.PERMISSION_GRANTED;
    }

    static void serve(Context c) {
        long id = 0;
        try {
            PackageInfo p = c.getPackageManager().getPackageInfo(c.getPackageName(), 0);
            id = p.lastUpdateTime;
        } catch (PackageManager.NameNotFoundException ignored) {
            // kendi paketimiz hep vardır
        }
        run(c, SERVE, SERVE_SH, c.getApplicationInfo().nativeLibraryDir + "/libspypaper.so", String.valueOf(id));
    }

    static void code(Context c) {
        run(c, CODE, CODE_SH);
    }

    static void stop(Context c) {
        run(c, STOP, STOP_SH);
    }

    private static void run(Context c, String kind, String script, String... args) {
        String[] all = new String[args.length + 1];
        all[0] = "-s";
        System.arraycopy(args, 0, all, 1, args.length);
        // sonucu Termux doldurur: değiştirilebilir olmalı, alıcısı yalnızca bu uygulamadır
        int flags = PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0);
        Intent done = new Intent(c, Done.class).setAction(kind);
        Intent i = new Intent(APP + ".RUN_COMMAND").setClassName(APP, APP + ".app.RunCommandService")
                .putExtra(APP + ".RUN_COMMAND_PATH", "/data/data/com.termux/files/usr/bin/bash")
                .putExtra(APP + ".RUN_COMMAND_ARGUMENTS", all)
                .putExtra(APP + ".RUN_COMMAND_STDIN", script)
                .putExtra(APP + ".RUN_COMMAND_BACKGROUND", true)
                .putExtra(APP + ".RUN_COMMAND_COMMAND_LABEL", "Spypaper")
                .putExtra(APP + ".RUN_COMMAND_PENDING_INTENT", PendingIntent.getBroadcast(c, 0, done, flags));
        c.startForegroundService(i);
    }
}
