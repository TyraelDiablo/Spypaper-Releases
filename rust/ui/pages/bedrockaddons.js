// Add-on'lar: Bedrock davranış ve kaynak paketleri; dosyadan ya da CurseForge'dan kurma.
import { html, useEffect, useRef, useState } from '../vendor/preact.js';
import { call, openLink, upload, watch } from '../api.js';
import { t } from '../i18n.js';
import { running } from '../state.js';
import { Button, Card, Empty, Progress, Tabs, Toggle } from '../widgets.js';
import { ask, error, info, prompt } from '../dialogs.js';
import { num } from '../units.js';

const KINDS = { behavior: 'Davranış', resource: 'Kaynak' };
const plain = (n) => n.replace(/§./g, '');
const title = () => t("Add-on'lar");

const installed = (names) => info(title(), t('Kuruldu ve dünyada açıldı: {list}. Sunucu yeniden başlayınca geçerli olur.', { list: names.map(plain).join(', ') }));

function Installed({ s, d, setD, load }) {
  const [id, setId] = useState(null);
  const [builtin, setBuiltin] = useState(false);
  const [busy, setBusy] = useState('');
  const file = useRef();
  const packs = d.packs.filter((p) => builtin || !p.builtin);
  const p = packs.find((x) => x.id === id);
  const act = async (args) => {
    try {
      setD(await call('server.addon_act', { server: s.id, id, ...args }));
      if (running(s)) info(title(), t('Değişiklik sunucu yeniden başlayınca geçerli olur.'));
    } catch (e) {
      error(e);
      load();
    }
  };
  const remove = async () => (await ask(t('Onay'), t("'{name}' paketi sunucudan silinsin mi? Bu geri alınamaz.", { name: plain(p.name) }), { danger: true })) && act({ do: 'remove' });
  const add = async (e) => {
    const files = [...e.target.files];
    e.target.value = '';
    const names = [];
    for (const f of files) {
      setBusy(t('{name} yükleniyor…', { name: f.name }));
      try {
        names.push(...(await upload(s.id, f)));
      } catch (x) {
        await error(x);
      }
    }
    setBusy('');
    load();
    if (names.length) installed(names);
  };
  const notes = (x) => [x.encrypted && t('Marketplace (şifreli), kullanılamaz'), x.broken && t('manifest.json okunamadı'), x.missing.length && t('Gerekli paket eksik'), x.beta && t('Deneysel özellik ister'),
    x.dev && t('Geliştirme klasörü'), x.builtin && t('Oyunun kendi paketi')].filter(Boolean).join(', ');
  const usable = p && p.uuid && !p.encrypted;
  return html`<${Card} title=${t('Yüklü Paketler')} sub=${t('Davranış paketleri oynanışı, kaynak paketleri doku ve sesleri değiştirir. Değişiklikler sunucu yeniden başlayınca geçerli olur.')}
      actions=${html`<div class="row wrap"><${Button} onClick=${load}>${t('Yenile')}</${Button}><${Button} kind="primary" disabled=${!!busy} onClick=${() => file.current.click()}>${t('Paket Kur (.mcpack / .mcaddon)')}</${Button}></div>`}>
    <input ref=${file} type="file" hidden multiple accept=".mcpack,.mcaddon,.zip" onChange=${add} />
    ${busy && html`<p class="muted" role="status">${busy}</p><${Progress} />`}
    ${packs.length ? html`<div class="table-box"><table class="table pick"><thead><tr><th>${t('Paket')}</th><th>${t('Tür')}</th><th>${t('Sürüm')}</th><th>${t('Dünyada')}</th><th>${t('Not')}</th></tr></thead><tbody>
      ${packs.map((x) => html`<tr key=${x.id} class=${x.id === id ? 'on' : ''} onClick=${() => setId(x.id)}><td><button type="button" class="plain-pick" aria-pressed=${x.id === id}>${plain(x.name)}</button></td><td>${t(KINDS[x.kind])}</td><td>${x.version.join('.')}</td>
        <td class="nowrap">${x.order ? html`<b class="accent">${t('Etkin')} #${x.order}</b>` : html`<span class="muted">${t('Kapalı')}</span>`}</td><td class="muted">${notes(x)}</td></tr>`)}</tbody></table></div>` : html`<p class="muted none">${t('Yüklü paket yok.')}</p>`}
    <div class="row wrap"><${Button} kind="primary" disabled=${!usable} onClick=${() => act({ do: p.order ? 'off' : 'on' })}>${p?.order ? t('Dünyada Kapat') : t('Dünyada Aç')}</${Button}>
      <${Button} disabled=${!p?.order || p.order === 1} onClick=${() => act({ do: 'up' })}>${t('Yukarı')}</${Button}><${Button} disabled=${!p?.order || !packs.some((x) => x.kind === p.kind && x.order > p.order)} onClick=${() => act({ do: 'down' })}>${t('Aşağı')}</${Button}>
      <${Button} kind="danger" disabled=${!p || p.builtin || running(s)} onClick=${remove}>${t('Sil')}</${Button}></div>
    ${p && html`<div class="stack tight">${p.description && html`<p>${plain(p.description)}</p>`}${p.min_engine && html`<p class="muted">${t('En düşük oyun sürümü: {v}', { v: p.min_engine })}</p>`}
      ${p.missing.length > 0 && html`<p class="tint warn">${t('Eksik gerekli paketler: {list}', { list: p.missing.join(', ') })}</p>`}
      ${p.beta && html`<p class="tint warn">${t('Bu paket Beta API kullanıyor; dünyada deneysel özellikler (Beta APIs) açık olmalı.')}</p>`}</div>`}
    <${Toggle} label=${t('Oyunun kendi paketlerini de göster')} checked=${builtin} onChange=${setBuiltin} />
    <${Toggle} label=${t('Oyuncular kaynak paketlerini indirmek zorunda olsun (texturepack-required)')} checked=${d.textures} onChange=${(on) => act({ do: 'textures', on })} />
    <p class="muted">${t('Listede üstteki paket önceliklidir. Marketplace paketleri şifrelidir ve Bedrock sunucusunda kullanılamaz.')}</p></${Card}>`;
}

function Store({ s, d, load }) {
  const [q, setQ] = useState('');
  const [found, setFound] = useState(null); // { game, items }
  const [id, setId] = useState(null);
  const [job, setJob] = useState(null);
  const m = found?.items.find((x) => x.id === id);
  const run = async (method, args, done) => {
    setJob({ method });
    try {
      await done(await watch(await call(method, { server: s.id, ...args }), (x) => setJob({ method, ...x })));
    } catch (e) {
      error(e);
    }
    setJob(null);
  };
  const search = (e) => {
    e.preventDefault();
    run('server.cf_search', { q: q.trim(), game: found?.game }, (r) => { setFound(r); setId(r.items[0]?.id ?? null); });
  };
  const setKey = async () => {
    const key = await prompt(t('CurseForge API anahtarı'), t("console.curseforge.com'dan aldığın anahtarı yapıştır (boş bırakırsan silinir):"), { type: 'password' });
    if (key !== null) call('server.cf_key', { server: s.id, key }).then(load, error);
  };
  const install = () => run('server.cf_install', { id: m.id, file: m.file.id }, async (names) => {
    if (names) {
      load();
      return installed(names);
    }
    if (await ask('CurseForge', t("Yazar bu dosyanın başka uygulamalardan indirilmesine izin vermiyor. Sayfasını açıp elle indirmek ister misin? İndirdikten sonra 'Paket Kur' ile kurabilirsin."))) openLink(m.url);
  });
  return html`<${Card} title="CurseForge" sub=${t("Ücretsiz Bedrock add-on'larını ara ve tek tıkla kur.")} actions=${html`<${Button} onClick=${setKey}>${t('API Anahtarı…')}</${Button}>`}>
    <p class="muted">${d.key ? t('API anahtarı ayarlı.') : t('CurseForge araması için ücretsiz bir API anahtarı gerekir: console.curseforge.com → API keys.')}</p>
    <form class="row" onSubmit=${search}><input type="search" class="grow" value=${q} onInput=${(e) => setQ(e.target.value)} placeholder=${t('Ara: ör. furniture, guns, more ores')} aria-label=${t('Ara…')} /><${Button} kind="primary" type="submit" disabled=${!d.key || !!job}>${t('Ara')}</${Button}></form>
    ${job && (job.method.endsWith('search') ? html`<p class="muted" role="status">${t('Aranıyor…')}</p>` : html`<${Progress} ...${job} />`)}
    ${found && html`<p class="muted">${t('{n} sonuç', { n: found.items.length })}</p>`}
    ${found?.items.length > 0 && html`<div class="table-box"><table class="table pick"><thead><tr><th>Add-on</th><th>${t('İndirme')}</th><th>${t('Sürümler')}</th><th>${t('Yazar')}</th></tr></thead><tbody>
      ${found.items.map((x) => html`<tr key=${x.id} class=${x.id === id ? 'on' : ''} onClick=${() => setId(x.id)}><td><button type="button" class="plain-pick" aria-pressed=${x.id === id}>${x.name}</button></td><td>${num(x.downloads)}</td><td>${x.file?.versions.slice(0, 3).join(', ')}</td><td>${x.authors}</td></tr>`)}</tbody></table></div>`}
    ${m && html`<p>${m.summary}</p><p class="muted">${m.file ? t('Dosya: {f}', { f: m.file.name }) : t('Kurulabilecek dosya yok.')}</p>
      <div class="row wrap"><${Button} kind="primary" disabled=${!m.file || !!job} onClick=${install}>${t('Kur ve Dünyada Aç')}</${Button}><${Button} disabled=${!m.url} onClick=${() => openLink(m.url)}>${t('Sayfasını Aç')}</${Button}></div>`}</${Card}>`;
}

export function BedrockAddonsPage({ s }) {
  const [d, setD] = useState(null);
  const [tab, setTab] = useState('mine');
  const load = () => call('server.addons', { server: s.id }).then(setD, error);
  useEffect(() => { load(); }, [s.id]);
  if (!d) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  const p = { s, d, setD, load };
  return html`<div class="stack"><div><${Tabs} value=${tab} onChange=${setTab} items=${[['mine', t('Yüklü')], ['cf', 'CurseForge']]} /></div>
    <div hidden=${tab !== 'mine'}><${Installed} ...${p} /></div><div hidden=${tab !== 'cf'}><${Store} ...${p} /></div></div>`;
}
