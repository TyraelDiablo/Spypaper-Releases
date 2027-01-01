// Eklentiler / Modlar sayfasının "Kaynak Paketi" ve "Spypaper Modları" sekmeleri.
import { html, useEffect, useState } from './vendor/preact.js';
import { call, watch } from './api.js';
import { t } from './i18n.js';
import { Button, Card, Empty, Progress, Toggle } from './widgets.js';
import { ask, error, info } from './dialogs.js';

/** store: Modrinth ekranı (paket seçilince `use(sürüm, zorunlu)` çağrılır). */
export function ResourcePack({ s, store }) {
  const [c, setC] = useState(null);
  const [f, setF] = useState({ url: '', sha1: '', required: false });
  const [job, setJob] = useState(null);
  const title = t('Sunucu Kaynak Paketi');
  const args = { server: s.id };
  useEffect(() => {
    call('server.pack', args).then((r) => {
      setC(r);
      setF((o) => ({ ...o, required: r.required }));
    }, error);
  }, [s.id]);
  if (!c) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  const set = async (v, text) => {
    try {
      setC(await call('server.pack_set', { ...args, ...v }));
      if (text) await info(title, text);
    } catch (e) {
      error(e);
    }
  };
  const clear = async () => (await ask(t('Onay'), t('Sunucunun kaynak paketi kaldırılsın mı?'), { danger: true })) && set({ url: '' });
  const save = (e) => {
    e.preventDefault();
    set({ url: f.url.trim(), sha1: f.sha1.trim(), required: f.required }, t('Kaydedildi. Değişiklik sunucu yeniden başlatılınca geçerli olur.'));
  };
  const calc = async () => {
    setJob({});
    try {
      const sha1 = await watch(await call('server.pack_sha1', { ...args, url: f.url.trim() }), setJob);
      setF((o) => ({ ...o, sha1 }));
    } catch (e) {
      error(e);
    }
    setJob(null);
  };
  const use = (v, name) => set({ url: v.url, sha1: v.sha1, required: f.required }, t("'{name}' sunucu kaynak paketi yapıldı. Sunucu yeniden başlatılınca oyunculara sunulur.", { name }));
  return html`<${Card} title=${title} sub=${t('Oyuncular girerken bu paketi indirmeleri istenir')}>
      <p class="break">${c.url ? html`${t('Şu an: {url}', { url: c.url })}<br /><span class="muted">${c.sha1 ? `SHA-1: ${c.sha1}` : t('SHA-1 yok (oyuncular her girişte yeniden indirebilir)')}${c.required && `  ·  ${t('Zorunlu')}`}</span>` : t('Sunucuda kaynak paketi yok.')}</p>
      <form class="stack" onSubmit=${save}><div class="row wrap"><input class="grow" type="url" required value=${f.url} onInput=${(e) => setF({ ...f, url: e.target.value })} placeholder=${t('doğrudan indirme adresi (https://…/paket.zip)')} aria-label=${t('Adres')} />
          <input class="mono" size="40" value=${f.sha1} onInput=${(e) => setF({ ...f, sha1: e.target.value })} placeholder="SHA-1" aria-label="SHA-1" spellcheck=${false} /><${Button} disabled=${!f.url.trim() || !!job} onClick=${calc}>${t('SHA-1 Hesapla')}</${Button}></div>
        ${job && html`<${Progress} ...${job} />`}
        <div class="row wrap"><${Toggle} label=${t('Zorunlu')} checked=${f.required} onChange=${(required) => setF({ ...f, required })} /><span class="grow"></span><${Button} kind="danger" disabled=${!c.url} onClick=${clear}>${t('Kaldır')}</${Button}><${Button} type="submit" kind="primary">${t('Kaydet')}</${Button}></div></form></${Card}>
    ${store(use)}`;
}

export function SpyMods({ s }) {
  const [list, setList] = useState(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => { call('server.spymods', { server: s.id }).then(setList, error); }, [s.id]);
  if (!list) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  const toggle = async (m) => {
    if (m.on && !(await ask(t('Onay'), t("'{name}' kaldırılsın mı?", { name: t(m.name) }), { danger: true }))) return;
    setBusy(true);
    try {
      const r = await call('server.spymod_toggle', { server: s.id, id: m.id });
      setList(r.list);
      let text;
      if (r.resource) {
        text = [r.on ? t('Kaynak paketine eklendi.') : t('Kaldırıldı.')];
        if (r.shared) text.push(t('Paylaşılan paket güncellendi. Oyuncular sunucu yeniden başlatılınca yeni paketi alır.'));
        else if (r.pack) text.push(t("Oyunculara gitmesi için İçerik Editörü'nde kaynak paketi paylaşımını aç."));
        if (r.skipped.length) text.push(t("İçerik Editörü'ndeki eksik içerikler pakete eklenmedi: {names}", { names: r.skipped.join(', ') }));
      } else if (r.on) text = [r.live ? t('Kuruldu. Etkinleşmesi için sunucuyu yeniden başlat.') : t('Kuruldu. Sunucu açılınca etkinleşir.')];
      else text = [r.live ? t('Kaldırıldı. Sunucuda hemen durduruldu.') : t('Kaldırıldı.')];
      await info(t(m.name), text.join('\n'));
    } catch (e) {
      error(e);
    }
    setBusy(false);
  };
  return html`<p class="muted">${t("Spypaper'ın hazır modları veri ya da kaynak paketi olarak kurulur: tüm sunucu türlerinde çalışır, oyuncuların bir şey kurması gerekmez.")}</p>
    ${list.map((m) => html`<${Card} key=${m.id} title=${t(m.name)}><p>${t(m.about)}</p>${m.warning && html`<p class="muted">${t(m.warning)}</p>`}
      <div class="row"><b class="grow ${m.on ? 'accent' : 'muted'}">${m.on ? t('Kurulu') : t('Kurulu değil')}</b><${Button} kind=${m.on ? 'danger' : 'primary'} disabled=${busy} onClick=${() => toggle(m)}>${m.on ? t('Kaldır') : t('Kur')}</${Button}></div></${Card}>`)}`;
}
