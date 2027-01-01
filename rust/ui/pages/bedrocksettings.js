// Bedrock Sunucu Ayarları: form, sunucunun kendi server.properties dosyasındaki açıklamalardan üretilir.
import { html, useEffect, useState } from '../vendor/preact.js';
import { call } from '../api.js';
import { t } from '../i18n.js';
import { running } from '../state.js';
import { Button, Card, Empty, Select, Toggle } from '../widgets.js';
import { error, info } from '../dialogs.js';

const GROUPS = [
  ['Genel', ['server-name', 'gamemode', 'force-gamemode', 'difficulty', 'allow-cheats', 'max-players', 'default-player-permission-level', 'level-name', 'level-seed']],
  ['Bağlantı', ['online-mode', 'allow-list', 'server-port', 'server-portv6', 'enable-lan-visibility', 'player-idle-timeout', 'transport']],
  ['Performans', ['view-distance', 'tick-distance', 'max-threads', 'compression-threshold', 'compression-algorithm', 'client-side-chunk-generation-enabled']],
  ['Oyuncular ve İçerik', ['texturepack-required', 'chat-restriction', 'disable-player-interaction', 'disable-custom-skins', 'disable-persona', 'content-log-file-enabled', 'content-log-console-output-enabled', 'content-log-level']],
  ['Hile Önleme (sunucu denetimi)', ['server-authoritative-movement-strict', 'server-authoritative-dismount-strict', 'server-authoritative-entity-interactions-strict', 'server-authoritative-entity-attack-request-validation',
    'server-authoritative-entity-attack-range-validation', 'server-authoritative-entity-attack-range-tolerance', 'player-position-acceptance-threshold', 'player-movement-action-direction-threshold',
    'server-authoritative-block-breaking-pick-range-scalar', 'server-build-radius-ratio']],
];
/** Bilinen ayarların adı ve açıklaması; bilinmeyende Mojang'ın İngilizce açıklaması gösterilir. */
const KNOWN = {
  'server-name': ['Sunucu adı', 'Oyuncuların sunucu listesinde gördüğü ad.'],
  gamemode: ['Oyun modu', 'Yeni oyuncuların oyun modu.'],
  'force-gamemode': ['Oyun modunu zorla', 'Açıksa oyuncular her girişte yukarıdaki oyun moduna döner.'],
  difficulty: ['Zorluk', 'Dünyanın zorluğu.'],
  'allow-cheats': ['Hilelere izin ver', 'Açıksa operatörler hile komutlarını kullanabilir.'],
  'max-players': ['En fazla oyuncu', 'Aynı anda girebilecek oyuncu sayısı.'],
  'default-player-permission-level': ['Yeni oyuncu yetkisi', 'İlk kez giren oyuncunun yetkisi: ziyaretçi, üye ya da operatör.'],
  'level-name': ['Dünya adı', 'worlds klasöründeki dünyanın adı. Değiştirirsen yeni bir dünya açılır.'],
  'level-seed': ['Seed', 'Yeni dünya oluşturulurken kullanılır; boşsa rastgele.'],
  'online-mode': ['Xbox girişi zorunlu', 'Açıksa oyuncular Microsoft/Xbox hesabıyla doğrulanır.'],
  'allow-list': ['İzin listesi', "Açıksa yalnızca allowlist.json'daki oyuncular girebilir."],
  'server-port': ['Port (IPv4)', 'UDP port; varsayılan 19132.'],
  'server-portv6': ['Port (IPv6)', 'UDP port; varsayılan 19133.'],
  'enable-lan-visibility': ['Yerel ağda görünsün', 'Açıksa aynı ağdaki oyuncular sunucuyu Arkadaşlar sekmesinde görür.'],
  'player-idle-timeout': ['Hareketsizlik süresi (dk)', 'Bu kadar dakika hareketsiz kalan oyuncu atılır; 0 kapatır.'],
  transport: ['Bağlantı altyapısı', 'Gelişmiş: raknet ya da nethernet. Emin değilsen değiştirme.'],
  'view-distance': ['Görüş mesafesi', 'Oyunculara gönderilen en fazla chunk uzaklığı (en az 5).'],
  'tick-distance': ['Etkin alan mesafesi', 'Oyuncunun çevresinde dünyanın işlemeye devam ettiği chunk uzaklığı (4–12).'],
  'max-threads': ['En fazla iş parçacığı', 'Sunucunun kullanacağı en fazla iş parçacığı; 0 sınırsız.'],
  'compression-threshold': ['Sıkıştırma eşiği', 'Bu boyuttan büyük ağ paketleri sıkıştırılır (bayt).'],
  'compression-algorithm': ['Sıkıştırma yöntemi', 'Ağ paketlerinin sıkıştırma algoritması.'],
  'client-side-chunk-generation-enabled': ["Chunk'ları oyuncu da üretsin", 'Açıksa oyuncunun cihazı da chunk üretir; sunucu yükü azalır.'],
  'texturepack-required': ['Kaynak paketi zorunlu', 'Açıksa oyuncular sunucunun kaynak paketlerini indirmek zorundadır.'],
  'chat-restriction': ['Sohbet kısıtlaması', 'None: serbest, Dropped: mesajlar görünmez, Disabled: sohbet kapalı.'],
  'disable-player-interaction': ['Oyuncu etkileşimini kapat', 'Açıksa oyuncular birbirleriyle etkileşemez.'],
  'disable-custom-skins': ['Özel görünümleri kapat', 'Açıksa oyuncular yalnızca varsayılan görünümleri kullanabilir.'],
  'disable-persona': ['Karakter oluşturucuyu kapat', 'Açıksa karakter oluşturucu (persona) görünümleri kapanır.'],
  'content-log-file-enabled': ['İçerik günlüğünü dosyaya yaz', 'Add-on hatalarını bir dosyaya kaydeder.'],
  'content-log-console-output-enabled': ['İçerik günlüğünü konsola yaz', 'Add-on hataları konsolda da görünür.'],
  'content-log-level': ['İçerik günlüğü düzeyi', 'Hangi önemdeki add-on iletilerinin yazılacağı.'],
};
const CHOICES = {
  survival: 'Hayatta Kalma', creative: 'Yaratıcı', adventure: 'Macera', peaceful: 'Barışçıl', easy: 'Kolay', normal: 'Normal', hard: 'Zor', visitor: 'Ziyaretçi', member: 'Üye', operator: 'Operatör',
  None: 'Serbest', Dropped: 'Mesajlar görünmez', Disabled: 'Kapalı', disabled: 'Kapalı', observe: 'Yalnızca izle', enforce: 'Uygula', error: 'Hata', warning: 'Uyarı', info: 'Bilgi', verbose: 'Ayrıntılı',
};

function Field({ e, value, put }) {
  const id = 'bp-' + e.key;
  const input = (more) => html`<input id=${id} value=${value} onInput=${(x) => put(x.target.value)} ...${more} />`;
  if (e.type === 'bool') return html`<${Toggle} id=${id} checked=${value.toLowerCase() === 'true'} onChange=${(on) => put(String(on))} />`;
  if (e.type === 'enum') {
    const list = e.choices.includes(value) ? e.choices : [...e.choices, value];
    return html`<${Select} id=${id} value=${value} options=${list.map((c) => [c, CHOICES[c] ? t(CHOICES[c]) : c])} onChange=${put} />`;
  }
  if (e.type === 'int') return input({ type: 'number', required: true, min: e.min, max: e.max });
  if (e.type === 'float') return input({ type: 'number', required: true, step: 'any' });
  return input({ spellcheck: false, maxlength: 200 });
}

export function BedrockSettingsPage({ s }) {
  const [list, setList] = useState(null);
  const [now, setNow] = useState({});
  const load = () => call('server.bedrock_settings', { server: s.id }).then((r) => {
    setList(r);
    setNow(Object.fromEntries(r.map((e) => [e.key, e.value])));
  }, error);
  useEffect(() => { load(); }, [s.id]);
  if (!list) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  if (!list.length) return html`<${Empty} icon="settings" title="server.properties">${t('server.properties dosyası bulunamadı!')}</${Empty}>`;
  const changed = Object.fromEntries(list.filter((e) => now[e.key] !== e.value).map((e) => [e.key, now[e.key]]));
  const count = Object.keys(changed).length;
  const save = async (x) => {
    x.preventDefault();
    try {
      const live = await call('server.bedrock_settings_save', { server: s.id, values: changed });
      const on = running(s);
      await load();
      info(t('Sunucu Ayarları'), [t('{n} ayar kaydedildi.', { n: count }), live.length && t('Hemen uygulananlar: {list}', { list: live.join(', ') }),
        on && live.length < count && t('Diğerleri sunucu yeniden başlayınca geçerli olur.')].filter(Boolean).join('\n'));
    } catch (e) {
      error(e);
    }
  };
  const known = new Set(GROUPS.flatMap(([, keys]) => keys));
  const groups = [...GROUPS.map(([name, keys]) => [name, keys.map((k) => list.find((e) => e.key === k)).filter(Boolean)]), ['Gelişmiş', list.filter((e) => !known.has(e.key))]];
  return html`<form class="stack" onSubmit=${save}>
    <${Card} title="server.properties" sub=${t('Bedrock sunucusunun ayarları. Çoğu, sunucu yeniden başlayınca geçerli olur; zorluk, en fazla oyuncu ve izin listesi açıkken de hemen uygulanır.')}
      actions=${html`<div class="row wrap"><${Button} onClick=${load}>${t('Yeniden Oku')}</${Button}><${Button} kind="primary" type="submit" disabled=${!count}>${t('Kaydet')}</${Button}></div>`} />
    ${groups.filter(([, all]) => all.length).map(([name, all]) => html`<${Card} key=${name} title=${t(name)} sub=${name === 'Gelişmiş' ? t("Bu ayarların açıklaması Mojang'ın dosyasından alınır.") : ''}><div class="form wide">
      ${all.map((e) => html`<label key=${e.key} for=${'bp-' + e.key} title=${e.key} class=${e.key in changed ? 'accent' : ''}>${KNOWN[e.key] ? t(KNOWN[e.key][0]) : e.key}</label>
        <div key=${e.key + '-'}><${Field} e=${e} value=${now[e.key]} put=${(v) => setNow((o) => ({ ...o, [e.key]: v }))} /><small class="muted" title=${e.allowed}>${KNOWN[e.key] ? t(KNOWN[e.key][1]) : e.comment}</small></div>`)}</div></${Card}>`)}</form>`;
}
