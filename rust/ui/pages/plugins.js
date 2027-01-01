// Eklentiler / Modlar: yüklü dosyalar, güncelleme ve Modrinth'ten kurma.
import { html, useEffect, useRef, useState } from '../vendor/preact.js';
import { call, desktop, native, openLink, upload, watch } from '../api.js';
import { t } from '../i18n.js';
import { running } from '../state.js';
import { Button, Card, Empty, Progress, Select, Tabs } from '../widgets.js';
import { ask, error, info, warn } from '../dialogs.js';
import { ResourcePack, SpyMods } from '../packs.js';

const size = (n) => (n >= 1048576 ? `${(n / 1048576).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`);
const short = (n) => new Intl.NumberFormat(document.documentElement.lang, { notation: 'compact', maximumFractionDigits: 1 }).format(n);

function Installed({ s, d, setD }) {
  const [pick, setPick] = useState(null);
  const [found, setFound] = useState(null);
  const [job, setJob] = useState(null);
  const [busy, setBusy] = useState('');
  const file = useRef();
  const mods = d.modded;
  const args = { server: s.id };
  const it = d.items.find((x) => x.file === pick);
  const on = d.items.filter((x) => x.on).length;

  const change = (method) => call(method, { ...args, file: it.file }).then(setD, error);
  const remove = async () => (await ask(t('Onay'), t("'{name}' silinsin mi?", { name: it.name }), { danger: true })) && change('server.plugin_remove');
  const add = async (e) => {
    const files = [...e.target.files];
    e.target.value = '';
    let n = 0;
    for (const f of files) {
      setBusy(t('{name} yükleniyor…', { name: f.name }));
      try {
        const r = await call('server.upload_check', { ...args, name: f.name });
        if (r.exists && !(await ask(t('Onay'), t("'{name}' zaten var. Üzerine yazılsın mı?", { name: f.name })))) continue;
        setD(await upload(s.id, f));
        n += 1;
      } catch (x) {
        await error(x);
      }
    }
    setBusy('');
    if (n && running(s)) info(mods ? t('Mod Ekle') : t('Eklenti Ekle'), mods ? t('Mod eklendi. Yüklenmesi için sunucuyu yeniden başlatın.') : t('Eklenti eklendi. Yüklenmesi için sunucuyu yeniden başlatın.'));
  };
  const check = async (apply) => {
    const title = t('Güncelleme');
    setBusy(apply ? t('Güncelleniyor…') : t('Güncellemeler denetleniyor…'));
    try {
      const r = await watch(await call('server.plugin_updates', { ...args, apply }), (x) => apply && setJob(x));
      if (!apply) {
        setFound(r);
        if (r.length) await info(title, t('{n} güncelleme var:', { n: r.length }) + '\n' + r.map(([n, a, b]) => `${n}: ${a} → ${b}`).join('\n'));
        else await info(title, t("Tüm dosyalar güncel ya da Modrinth'te bulunamadı."));
      } else {
        setFound(null);
        setD(await call('server.plugins', args));
        if (r.failed.length) await warn(title, t('Bazı güncellemeler kurulamadı:') + '\n' + r.failed.join('\n'));
        else await info(title, t('{n} dosya güncellendi. Değişiklik sunucu yeniden başlatılınca geçerli olur.', { n: r.done }));
      }
    } catch (x) {
      error(x);
    }
    setJob(null);
    setBusy('');
  };
  const why = (x) => x.auto && t('Minecraft {mc} ile uyumsuz olduğu için panel kapattı (modun desteklediği: {rng}). Güncellemeleri denetle ile uyumlu sürüm aranır; mod uyumlu olunca kendiliğinden açılır.', { mc: x.auto.mc, rng: x.auto.range || '?' });
  return html`<${Card} class="fill" title=${mods ? t('Yüklü Modlar') : t('Yüklü Eklentiler')}
      sub=${mods ? t('Devre dışı bırakılan modlar .jar.disabled olarak saklanır. Oyuncuların da aynı modları kurması gerekebilir.') : t('Devre dışı bırakılan eklentiler .jar.disabled olarak saklanır')}
      actions=${html`<${Button} kind="primary" disabled=${!!busy} onClick=${() => file.current.click()}>${mods ? t('Mod Ekle') : t('Eklenti Ekle')}</${Button}><input type="file" accept=".jar" multiple hidden ref=${file} onChange=${add} />
        ${desktop && html`<${Button} onClick=${() => native('open_folder', { path: `${s.path}/${mods ? 'mods' : 'plugins'}` }).catch(() => error(t('Klasör bulunamadı')))}>${t('Klasörü Aç')}</${Button}>`}`}>
    <div class="table-box grow">${d.items.length ? html`<table class="table pick"><thead><tr><th>${mods ? t('Mod') : t('Eklenti')}</th><th>${t('Boyut')}</th><th>${t('Durum')}</th></tr></thead><tbody>
      ${d.items.map((x) => html`<tr key=${x.file} title=${why(x)} class=${x.on ? '' : 'dim'} onClick=${() => setPick(x.file)}><td class="name"><label><input type="radio" name="plugin" checked=${x.file === pick} onChange=${() => setPick(x.file)} /> ${x.name}</label></td>
        <td>${size(x.size)}</td><td><b class=${x.on ? 'accent' : x.auto ? 'warn' : 'muted-c'}>${x.on ? t('Etkin') : x.auto ? t('Uyumsuz sürüm') : t('Devre dışı')}</b></td></tr>`)}</tbody></table>`
      : html`<${Empty} icon="package" title=${mods ? t('Henüz mod yok') : t('Henüz eklenti yok')} />`}</div>
    ${job && html`<${Progress} ...${job} />`}
    <div class="row wrap"><${Button} disabled=${!it || !!busy} onClick=${() => change('server.plugin_toggle')}>${t('Etkinleştir / Devre Dışı')}</${Button}><${Button} kind="danger" disabled=${!it || !!busy} onClick=${remove}>${t('Sil')}</${Button}>
      <${Button} disabled=${!d.items.length || !!busy} onClick=${() => check(false)}>${t('Güncellemeleri denetle')}</${Button}>${found?.length > 0 && html`<${Button} kind="primary" disabled=${!!busy} onClick=${() => check(true)}>${t('Tümünü güncelle')}</${Button}>`}
      <span class="muted grow end" role="status">${busy || (mods ? t('{n} mod · {on} etkin', { n: d.items.length, on }) : t('{n} eklenti · {on} etkin', { n: d.items.length, on }))}</span></div>
  </${Card}>`;
}

/** pack verilirse kaynak paketleri listelenir ve seçilen sürüm ona bildirilir. */
function Modrinth({ s, d, setD, pack }) {
  const [q, setQ] = useState('');
  const [f, setF] = useState({ mc: d.mc, loaders: d.loaders, sort: 'relevance' });
  const [r, setR] = useState({ hits: [], total: 0 });
  const [state, setState] = useState('');
  const [pick, setPick] = useState(null);
  const [versions, setVersions] = useState(null); // null: alınıyor, metin: hata
  const [ver, setVer] = useState('');
  const [job, setJob] = useState(null);
  const mine = useRef(0);
  const filter = { mc: f.mc.trim(), loaders: pack ? [] : f.loaders, type: pack ? 'resourcepack' : d.type };

  const search = async (more) => {
    const n = ++mine.current;
    setState(t('Aranıyor…'));
    try {
      const x = await call('server.modrinth', { server: s.id, q, ...filter, sort: f.sort, offset: more ? r.hits.length : 0 });
      if (n !== mine.current) return;
      const hits = more ? [...r.hits, ...x.hits.filter((h) => !r.hits.some((o) => o.id === h.id))] : x.hits;
      setR({ hits, total: x.total });
      setState(hits.length ? t('{n} / {total} sonuç', { n: hits.length, total: short(x.total) }) : t("Sonuç yok. Sürüm filtresini 'Tüm sürümler' yapmayı dene."));
      if (!more) setPick(x.hits[0] ?? null);
    } catch (e) {
      if (n === mine.current) setState(e.message || t("Spypaper'a ulaşılamıyor."));
    }
  };
  useEffect(() => { search(); }, [f]);
  const load = (h) => call(pack ? 'server.pack_versions' : 'server.modrinth_versions', { server: s.id, id: h.id, ...filter });
  useEffect(() => {
    if (!pick) return;
    let on = true;
    setVersions(null);
    load(pick).then((v) => {
      if (!on) return;
      setVersions(v);
      setVer((v.find((x) => x.kind === 'release') ?? v[0])?.id ?? '');
    }, (e) => on && setVersions(e.message));
    return () => { on = false; };
  }, [pick]);

  const v = Array.isArray(versions) ? versions.find((x) => x.id === ver) : null;
  const install = async () => {
    if (pack) return pack(v, pick.title);
    setJob({});
    try {
      const x = await watch(await call('server.modrinth_install', { server: s.id, id: pick.id, version: ver, ...filter }), setJob);
      setD(await call('server.plugins', { server: s.id }));
      setVersions(await load(pick));
      await info(pick.title, t('Yüklendi: {files}', { files: x.files.join(', ') }) + '\n' + t('Değişiklik sunucu yeniden başlatılınca geçerli olur.')
        + (x.missing.length ? '\n\n' + t('Uygun sürümü bulunamayan bağımlılıklar (elle kurman gerekir): {list}', { list: x.missing.join(', ') }) : ''));
    } catch (e) {
      error(e);
    }
    setJob(null);
  };
  const side = { required: t('gerekli'), optional: t('isteğe bağlı'), unsupported: t('desteklenmiyor') };
  const loaders = [[d.loaders.join(), d.loaders.join(' / ')], ...d.all_loaders.filter((l) => d.loaders.join() !== l).map((l) => [l, l])];
  return html`<form class="row wrap" onSubmit=${(e) => { e.preventDefault(); search(); }}>
      <input type="search" class="grow" value=${q} onInput=${(e) => setQ(e.target.value)} placeholder=${t("Modrinth'te ara…")} aria-label=${t("Modrinth'te ara…")} />
      <input class="mc" list="mc-list" value=${f.mc} placeholder=${t('Tüm sürümler')} title=${t('Minecraft sürümü')} aria-label=${t('Minecraft sürümü')} onChange=${(e) => setF({ ...f, mc: e.target.value })} /><datalist id="mc-list">${d.mc && html`<option value=${d.mc} />`}</datalist>
      ${!pack && html`<${Select} value=${f.loaders.join()} options=${loaders} onChange=${(l) => setF({ ...f, loaders: l.split(',') })} aria-label=${t('Yazılım')} />`}
      <${Select} value=${f.sort} options=${d.sorts.map(([k, n]) => [k, t(n)])} onChange=${(sort) => setF({ ...f, sort })} aria-label=${t('Sırala')} />
      <${Button} kind="primary" type="submit">${t('Ara')}</${Button}></form>
    <div class="store"><${Card}><div class="hits">${r.hits.map((h) => html`<button type="button" key=${h.id} aria-pressed=${h.id === pick?.id} onClick=${() => setPick(h)}>
          ${h.icon ? html`<img src=${h.icon} alt="" width="40" height="40" loading="lazy" />` : html`<span class="server-icon small">${h.title[0]}</span>`}
          <span class="grow"><b>${h.title}</b> <small class="muted">${short(h.downloads)} ↓</small><span class="muted clip">${h.description}</span></span></button>`)}</div>
        <div class="row wrap"><span class="muted grow" role="status">${state}</span>${r.hits.length < r.total && html`<${Button} onClick=${() => search(true)}>${t('Daha Fazla')}</${Button}>`}</div></${Card}>
      <${Card}>${!pick ? html`<p class="muted">${t('Bir sonuç seç')}</p>` : html`<h2>${pick.title}</h2>
        <p class="muted">${[t('{author} tarafından', { author: pick.author }), t('{n} indirme', { n: short(pick.downloads) }), pick.type === 'mod' && t('Sunucu: {s} · İstemci: {c}', { s: side[pick.server_side] ?? '?', c: side[pick.client_side] ?? '?' }), pick.license && t('Lisans: {l}', { l: pick.license })].filter(Boolean).join(' · ')}</p>
        <p>${pick.description}</p>
        <label class="field">${t('Sürüm')}${Array.isArray(versions) && versions.length ? html`<${Select} value=${ver} onChange=${setVer} options=${versions.map((x) => [x.id, `${x.number}${x.kind === 'release' ? '' : ` (${x.kind})`}  ·  ${x.mc.slice(-3).join(', ')}  ·  ${x.date}`])} />`
          : html`<span>${versions === null ? t('Sürümler yükleniyor…') : versions.length ? versions : t('Bu sürüm ve yükleyici için dosya yok')}</span>`}</label>
        ${v && html`<p class="muted pre">${[t('Dosya: {name} ({size} MB)', { name: v.file, size: (v.size / 1048576).toFixed(1) }), v.deps > 0 && t('Gerekli {n} bağımlılık da kurulacak.', { n: v.deps }), v.installed && t('Bu dosya zaten yüklü.'),
          pick.type === 'mod' && pick.client_side === 'required' && t('Oyuncuların da bu modu kurması gerekir.'), pack && t('Değişiklik sunucu yeniden başlatılınca geçerli olur.'),
          pack && v.size > 250 * 1048576 && t('Kaynak paketi çok büyük (en fazla 250 MB).')].filter(Boolean).join('\n')}</p>`}
        ${job && html`<${Progress} ...${job} />`}
        <div class="row wrap"><${Button} kind="primary" disabled=${!v || !!job} onClick=${install}>${pack ? t('Sunucu paketi yap') : t('Yükle')}</${Button}><${Button} icon="external-link" onClick=${() => openLink(`https://modrinth.com/${pick.type}/${pick.slug || pick.id}`)}>${t("Modrinth'te Aç")}</${Button}></div>`}</${Card}></div>`;
}

export function PluginsPage({ s }) {
  const [d, setD] = useState(null);
  const [tab, setTab] = useState('have');
  useEffect(() => { call('server.plugins', { server: s.id }).then(setD, error); }, [s.id, tab, s.state]);
  if (!d) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  return html`<div class="stack tall"><${Tabs} value=${tab} onChange=${setTab} items=${[['have', t('Yüklü')], ['store', 'Modrinth'], ['pack', t('Kaynak Paketi')], ['spy', t('Spypaper Modları')]]} />
    ${tab === 'have' ? html`<${Installed} s=${s} d=${d} setD=${setD} />` : tab === 'store' ? html`<${Modrinth} key="store" s=${s} d=${d} setD=${setD} />`
      : tab === 'pack' ? html`<${ResourcePack} s=${s} store=${(use) => html`<${Modrinth} key="pack" s=${s} d=${d} pack=${use} />`} />` : html`<${SpyMods} s=${s} />`}</div>`;
}
