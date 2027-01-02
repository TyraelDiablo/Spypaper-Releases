#!/usr/bin/env bash
# Sanal telefonda gerçek Termux ile: kurulum adımları, başlatma, giriş, bildirimden durdurma, yeniden başlatma.
# Kullanım (rust klasöründe): android/test/run.sh Spypaper-x86_64.apk   (ekran görüntüleri SHOTS klasörüne; SHOTS_LOG=1 ise günlüğe de)
set -euo pipefail
apk=$1
app=io.github.tyraeldiablo.spypaper
shots=${SHOTS:-shots}
termux=https://github.com/termux/termux-app/releases/download/v0.118.3/termux-app_v0.118.3+github-debug_x86_64.apk
mkdir -p "$shots"
n=0

shot() {
  n=$((n + 1))
  adb exec-out screencap -p > "$shots/$n-$1.png"
  if [ -n "${SHOTS_LOG:-}" ]; then
    echo "@@@ $n-$1"
    convert "$shots/$n-$1.png" -resize 360x -quality 55 jpg:- | base64 -w 0
    echo; echo "@@@"
  fi
}
screen() { adb shell uiautomator dump /sdcard/ui.xml > /dev/null 2>&1 && adb shell cat /sdcard/ui.xml || true; }
fail() {
  echo "HATA: $1"
  shot hata
  screen | grep -o 'text="[^"]\+"' || true
  adb logcat -d -t 400 | grep -iE "spypaper|AndroidRuntime|termux|RunCommand|ActivityManager: .*Background" | tail -n 60 || true
  termux 'tail -n 20 ~/.spypaper-serve.log; ls -la ~' || true
  exit 1
}
# "metin" ekranda görünene kadar bekler
see() {
  for _ in $(seq "${2:-20}"); do
    if grep -qF "$1" <<< "$(screen)"; then echo "görüldü: $1"; return; fi
    sleep 1
  done
  fail "ekranda yok: $1"
}
tap() {
  see "$1"
  read -r x y <<< "$(screen | python3 -c '
import re, sys
s, want = sys.stdin.read(), sys.argv[1]
for node in re.findall(r"<node [^>]*>", s):
    t = re.search(r" text=\"([^\"]*)\"", node)
    b = re.search(r"bounds=\"\[(\d+),(\d+)\]\[(\d+),(\d+)\]\"", node)
    if t and b and t[1].lower() == want.lower():
        a = list(map(int, b.groups()))
        print((a[0] + a[2]) // 2, (a[1] + a[3]) // 2)
        break
' "$1")"
  adb shell input tap "$x" "$y"
  sleep 1
}
launch() { adb shell am start -W -n "$app/.Main" > /dev/null; }
# Termux'ın kendi kullanıcısıyla (komut, tırnaklar bozulmasın diye base64 gider)
termux() {
  local home=/data/data/com.termux/files/home usr=/data/data/com.termux/files/usr
  adb shell "run-as com.termux $usr/bin/env -i HOME=$home PREFIX=$usr PATH=$usr/bin:/system/bin TMPDIR=$usr/tmp LANG=en_US.UTF-8 \
ANDROID_DATA=/data ANDROID_ROOT=/system LD_PRELOAD=$usr/lib/libtermux-exec.so $usr/bin/bash -c 'eval \"\$(echo $(base64 -w 0 <<< "$1") | base64 -d)\"'" < /dev/null
}
running() { termux "pgrep -f '^\\./spypaper-headless serve'" > /dev/null; }

adb shell settings put global hide_error_dialogs 1 # sanal telefonun kendi uyarıları ekranı örtmesin
adb shell settings put global auto_time_zone 0 # yoksa sanal telefon ağdan GMT alıyor
adb shell cmd alarm set-timezone Europe/Istanbul
adb shell 'getprop ro.build.version.release; getprop persist.sys.timezone; ls -R /apex/com.android.tzdata/etc/tz' || true
adb install "$apk"
launch
see "Install Termux first"
shot termux-yok

curl -fsSL -o /tmp/termux.apk "$termux"
adb install /tmp/termux.apk
launch
see "Allow access to Termux"
shot izin
tap Allow
sleep 1
shot izin-penceresi
# sırayla iki izin: Termux ve bildirim
for _ in 1 2; do
  if screen | grep -qi 'text="Allow"' && ! screen | grep -qF "Allow access to Termux"; then tap Allow; fi
done
see "Set up Termux" 30
shot hazirlik

adb shell monkey -p com.termux -c android.intent.category.LAUNCHER 1 > /dev/null 2>&1
for _ in $(seq 90); do
  adb shell run-as com.termux ls files/usr/bin/login > /dev/null 2>&1 && break
  sleep 1
done
sleep 5
shot termux
setup=$(python3 - <<'P'
import pathlib, re
s = pathlib.Path("android/src/io/github/tyraeldiablo/spypaper/Termux.java").read_text("utf-8")
body = re.search(r"String SETUP = (.*?);\n", s, re.S)[1]
print("".join(re.findall(r'"([^"]*)"', body)))
P
)
echo "kurulum: $setup"
ok=
for _ in 1 2 3 4; do # rastgele seçilen indirme sunucusu bozuk olabiliyor; satır yeniden yapıştırılınca başkası seçilir
  if termux "$setup" > /tmp/setup.log 2>&1; then ok=1; break; fi
  grep -E "^(Picking|Err|E:)" /tmp/setup.log | tail -n 4
done
[ -n "$ok" ] || { tail -n 40 /tmp/setup.log; fail "Termux kurulumu"; }
tail -n 3 /tmp/setup.log
termux 'java -version' 2>&1 | head -n 2

launch
for _ in $(seq 60); do
  [ "$(termux "grep -c '#k=' ~/.spypaper-serve.log" 2> /dev/null | tr -d '\r')" = 2 ] && break
  sleep 1
done
[ "$(termux "grep -c '#k=' ~/.spypaper-serve.log" | tr -d '\r')" = 2 ] || fail "panele giriş yapılmadı"
sleep 6
see "run in background" # termux-wake-lock, pil kısıtlamasını kaldırmayı sorar
shot pil
tap Allow
sleep 2
shot panel
running || fail "program çalışmıyor"
saat=$(termux '~/spypaper-headless now' | tr -d '\r')
echo "saat: $saat ($(adb shell getprop persist.sys.timezone))"
[[ "$saat" == *+03:00 ]] || fail "saat dilimi yanlış"

adb shell input keyevent HOME
sleep 2
launch
sleep 3
shot panel-geri-donus
adb shell cmd statusbar expand-notifications
sleep 2
shot bildirim
tap Stop
for _ in $(seq 30); do running || break; sleep 1; done
running && fail "durmadı"
adb shell cmd statusbar collapse
launch
see "Spypaper has stopped"
shot durdu

tap Start
for _ in $(seq 30); do running && break; sleep 1; done
sleep 8
shot yeniden
[ "$(termux "grep -c '#k=' ~/.spypaper-serve.log" | tr -d '\r')" = 1 ] || fail "oturum hatırlanmadı"

# Sunucu açıp kapatma: süre, çevrimiçi sayısı, öldürülen sunucu, açık sunucuya yeniden bağlanma
mkdir -p /tmp/fake
javac -Xlint:-options --release 11 -d /tmp/fake android/test/Fake.java
printf 'Main-Class: Fake\n' > /tmp/fake/m
jar cfm /tmp/server.jar /tmp/fake/m -C /tmp/fake Fake.class
termux "mkdir -p ~/deneme && cd ~/deneme && echo $(base64 -w 0 /tmp/server.jar) | base64 -d > server.jar && echo eula=true > eula.txt && touch server.properties"
adb forward tcp:18767 tcp:8767
step() {
  local code
  code=$(termux "grep -o '#k=[A-Z0-9-]*' ~/.spypaper-serve.log | tail -n 1 | cut -c4-" | tr -d '\r')
  python3 android/test/server.py http://127.0.0.1:18767 "$code" /data/data/com.termux/files/home/deneme "$1" || fail "sunucu: $1"
}
step ilk
termux "pkill -9 -f 'jar server.jar'"
sleep 3
step olduruldu
launch
sleep 4
shot sunucu
termux "pkill -9 -f '^\./spypaper-headless serve'"
see "Spypaper has stopped"
termux "pgrep -f 'jar server.jar'" > /dev/null || fail "sunucu da kapandı"
tap Start
for _ in $(seq 30); do running && break; sleep 1; done
sleep 4
step bagli
termux "pkill -9 -f 'jar server.jar'"
# Gerçek sunucu yazılımları (EULA kabul edilmez, açılışın başında kendileri kapanır): log donanım hatalarıyla dolmasın
for k in paper vanilla fabric; do
  termux "cd ~ && mkdir -p s-$k && ./spypaper-headless --config p.json add ~/s-$k s-$k > /dev/null && ./spypaper-headless --config p.json install s-$k $k 26.3 < /dev/null | tail -n 1"
  termux "cd ~ && timeout 200 ./spypaper-headless --config p.json run s-$k < /dev/null 2>&1" > /tmp/out.txt || true
  termux "cat ~/s-$k/logs/latest.log" > /tmp/latest.txt || true
  echo "### $k"; tail -n 30 /tmp/out.txt
  grep -q "EULA" /tmp/out.txt || fail "$k açılmadı"
  grep -q "agree to the EULA" /tmp/latest.txt || fail "$k latest.log yazmadı"
  if grep -nE "at oshi\\.|SystemReport|NoClassDefFoundError|udev" /tmp/out.txt /tmp/latest.txt; then fail "$k donanım hatası yazdı"; fi
done

# NetherNet: Geyser'ın WebRTC kitaplığı Termux'ta açılmalı (Velocity üzerinde: EULA gerektirmez)
termux "cd ~ && mkdir -p v/plugins && ./spypaper-headless --config p.json add ~/v v > /dev/null && ./spypaper-headless --config p.json install v velocity < /dev/null | tail -n 1"
termux "curl -fsSL -o ~/v/plugins/Geyser-Velocity.jar https://download.geysermc.org/v2/projects/geyser/versions/latest/builds/latest/downloads/velocity"
geyser() {
  termux "cd ~ && (sleep 45; echo) | timeout 60 ./spypaper-headless --config p.json run v 2>&1" > /tmp/out.txt || true
  echo "### $1"; grep -iE "geyser|nether|webrtc|signal|datachannel|Error|Link" /tmp/out.txt | cut -c1-250 | tail -n 40
}
geyser ilk
termux "ls ~/v/plugins ~/v/plugins/[Gg]eyser*/ ; grep -n 'transport\\|webrtc-port' ~/v/plugins/[Gg]eyser*/config.yml ; ls -la ~/.cache/spypaper-webrtc" || true
echo "TAMAM"
