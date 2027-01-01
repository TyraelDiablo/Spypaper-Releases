// Takımlar (/team): oluşturma, silme, üyeler ve ayarlar. Değişiklikler komutla yapılır; sunucu açık olmalı.
import { html, useEffect, useRef, useState } from '../vendor/preact.js';
import { call } from '../api.js';
import { t } from '../i18n.js';
import { useEvent } from '../state.js';
import { Button, Card, Empty, Select, Toggle } from '../widgets.js';
import { ask, error, prompt } from '../dialogs.js';
import { command } from '../actions.js';

const KEYS = ['display', 'color', 'prefix', 'suffix', 'friendly_fire', 'see_invisible', 'nametag', 'death', 'collision'];
const options = (x) => Object.fromEntries(KEYS.map((k) => [k, x[k]]));
const named = (list) => list.map(([k, n]) => [k, t(n)]);

function Settings({ d, team, up, act }) {
  const [f, setF] = useState(options(team));
  const put = (key) => (v) => setF((o) => ({ ...o, [key]: v?.target ? v.target.value : v }));
  const field = (key, label, extra) => html`<label for=${'tm-' + key}>${label}</label><input id=${'tm-' + key} maxlength="128" value=${f[key]} onInput=${put(key)} ...${extra} />`;
  const pick = (key, label, list) => html`<label for=${'tm-' + key}>${label}</label><${Select} id=${'tm-' + key} value=${f[key]} options=${named(list)} onChange=${put(key)} />`;
  const save = (e) => {
    e.preventDefault();
    act({ do: 'modify', old: options(team), new: f });
  };
  return html`<${Card} title=${t('Takım Ayarları')}><p class="big">${team.name}</p><form class="stack" onSubmit=${save}><div class="form">
      ${field('display', t('Görünen ad'))}${pick('color', t('Renk'), d.colors)}
      <label for="tm-prefix">${t('Ad öneki / soneki')}</label><div class="row"><input id="tm-prefix" class="grow" maxlength="64" value=${f.prefix} placeholder=${t('ör. [Kırmızı]')} onInput=${put('prefix')} />
        <input class="grow" maxlength="64" aria-label=${t('Ad öneki / soneki')} value=${f.suffix} onInput=${put('suffix')} /></div>
      ${pick('nametag', t('İsim etiketi görünür'), d.visibility)}${pick('death', t('Ölüm mesajları görünür'), d.visibility)}${pick('collision', t('Çarpışma (itme)'), d.collision)}</div>
    <${Toggle} label=${t('Takım arkadaşları birbirine hasar verebilir')} checked=${f.friendly_fire} onChange=${put('friendly_fire')} />
    <${Toggle} label=${t('Görünmez takım arkadaşları yarı saydam görünür')} checked=${f.see_invisible} onChange=${put('see_invisible')} />
    <div class="row wrap"><${Button} kind="primary" type="submit" disabled=${!up || JSON.stringify(f) === JSON.stringify(options(team))}>${t('Ayarları Uygula')}</${Button}>
      <${Button} kind="warn" disabled=${!up || !team.players.length} onClick=${() => act({ do: 'empty' }, t("'{name}' takımındaki herkes çıkarılsın mı?", { name: team.display }))}>${t('Takımı Boşalt')}</${Button}>
      <${Button} kind="danger" disabled=${!up} onClick=${() => act({ do: 'remove' }, t("'{name}' takımı silinsin mi?", { name: team.display }))}>${t('Takımı Sil')}</${Button}></div></form></${Card}>`;
}

function Members({ d, team, up, act }) {
  const [who, setWho] = useState('');
  const join = async (e) => {
    e.preventDefault();
    if (who.trim() && (await act({ do: 'join', player: who.trim() }))) setWho('');
  };
  return html`<${Card} title=${t('Üyeler')}>${team.players.length ? html`<ul class="members">${team.players.map((p) => html`<li key=${p}><span class="grow">${p}</span>
      <${Button} disabled=${!up} onClick=${() => act({ do: 'leave', player: p })}>${t('Takımdan Çıkar')}</${Button}></li>`)}</ul>` : html`<p class="muted none">${t('(boş)')}</p>`}
    <form class="row wrap" onSubmit=${join}><input class="grow" list="tm-players" value=${who} spellcheck=${false} placeholder=${t('Oyuncu adı')} aria-label=${t('Oyuncu adı')} onInput=${(e) => setWho(e.target.value)} />
      <datalist id="tm-players">${d.players.filter((p) => !team.players.includes(p)).map((p) => html`<option key=${p} value=${p} />`)}</datalist>
      <${Button} kind="primary" type="submit" disabled=${!up || !who.trim()}>${t('Takıma Ekle')}</${Button}></form></${Card}>`;
}

export function TeamsPage({ s }) {
  const [d, setD] = useState(null);
  const [pick, setPick] = useState('');
  const timer = useRef();
  const up = s.state === 'running';
  const load = () => call('server.teams', { server: s.id }).then(setD, error);
  useEffect(() => {
    load();
    return () => clearTimeout(timer.current);
  }, [s.id]);
  useEvent('state', (e) => e.s === s.id && load(), [s.id]);
  if (!d) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  const team = d.teams.find((x) => x.name === pick) ?? d.teams[0];
  const act = async (args, question) => {
    if (question && !(await ask(t('Onay'), question, { danger: true }))) return false;
    const r = await command(s, 'server.team_act', { team: team?.name, ...args });
    if (!r) return false;
    clearTimeout(timer.current);
    timer.current = setTimeout(load, 1500); // takımlar dosyaya dünya kaydedilince yazılır
    return true;
  };
  const create = async () => {
    const name = (await prompt(t('Yeni Takım'), t('Takım adı (boşluksuz; harf, rakam, _ . + -):')))?.trim();
    if (name && (await act({ do: 'add', team: name }))) setPick(name);
  };
  const hex = Object.fromEntries(d.colors.map(([k, , c]) => [k, c]));
  const key = team && team.name + JSON.stringify(options(team));
  return html`<div class="players"><${Card} class="player-list" title=${t('Takımlar')} actions=${html`<${Button} kind="primary" disabled=${!up} onClick=${create}>${t('Yeni Takım')}</${Button}>`}>
      <ul>${d.teams.map((x) => html`<li key=${x.name}><button type="button" title=${x.name} aria-pressed=${x === team} onClick=${() => setPick(x.name)}><i class="swatch" style=${hex[x.color] && { background: hex[x.color] }}></i><span class="grow">${x.display}</span><small class="muted">${x.players.length}</small></button></li>`)}</ul>
      <p class="muted">${d.teams.length ? t('{n} takım', { n: d.teams.length }) : t('Henüz takım yok. Sunucu açıkken Yeni Takım ile oluştur.')}</p></${Card}>
    <div class="stack">${!up && html`<p class="muted">${t('Sunucu kapalı: takımlar yalnızca görüntülenir. Değiştirmek için sunucuyu başlat.')}</p>`}
      ${team ? html`<${Settings} key=${key} ...${{ d, team, up, act }} /><${Members} key=${'m' + team.name} ...${{ d, team, up, act }} />` : html`<${Card}><p class="muted none">${t('Takım seçin')}</p></${Card}>`}</div></div>`;
}
