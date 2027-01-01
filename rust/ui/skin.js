// Oyuncular → Skin Değiştir: SkinsRestorer ile oyuncunun bu sunucudaki skin'i.
import { html, useEffect, useState } from './vendor/preact.js';
import { call, watch } from './api.js';
import { t } from './i18n.js';
import { Button, Progress, Select } from './widgets.js';
import { Frame, error, info, open } from './dialogs.js';
import { command } from './actions.js';
import { forgetSkin } from './faces.js';

function Form({ s, p, done }) {
  const [d, setD] = useState(null);
  const [value, setValue] = useState('');
  const [arm, setArm] = useState('');
  const [job, setJob] = useState(null);
  const args = { server: s.id, uuid: p.uuid, name: p.name };
  const load = () => call('server.skin_state', args).then((r) => { setD(r); setValue((v) => v || r.value || ''); }, error);
  useEffect(() => { load(); }, []);
  const up = s.state === 'running';
  const [file, on] = d?.file ?? [];
  const ready = d?.supported && on && up;
  const text = !d ? '' : !d.supported ? t('SkinsRestorer bu sunucu türünde çalışmıyor ({soft}). Paper, Purpur, Spigot, Folia, Fabric ve NeoForge desteklenir.', { soft: d.software })
    : !file ? t('SkinsRestorer kurulu değil. Kurduktan sonra sunucuyu yeniden başlat.')
      : !on ? t('SkinsRestorer devre dışı ({file}). Eklentiler sayfasından etkinleştir.', { file })
        : !up ? t('SkinsRestorer kurulu ({file}). Skin değiştirmek için sunucu açık olmalı.', { file }) : t('SkinsRestorer kurulu ({file}).', { file });
  const install = async () => {
    setJob({});
    try {
      const files = await watch(await call('server.skin_install', { server: s.id }), setJob);
      await load();
      info(t('Skin Değiştir'), t('Kuruldu: {files}', { files }) + '\n' + t('Değişiklik sunucu yeniden başlatılınca geçerli olur.'));
    } catch (e) {
      error(e);
    }
    setJob(null);
  };
  const apply = async (v) => {
    if (!(await command(s, 'server.skin_set', { uuid: p.uuid, name: p.name, value: v, arm }))) return;
    forgetSkin(s, p);
    done();
  };
  const link = /^https?:\/\//i.test(value.trim());
  return html`<${Frame} title=${t('Skin Değiştir: {name}', { name: p.name })} onClose=${() => done()} footer=${html`<${Button} disabled=${!ready} onClick=${() => apply('')}>${t("Skin'i sıfırla")}</${Button}><span class="grow"></span>
      <${Button} onClick=${() => done()}>${t('Kapat')}</${Button}><${Button} kind="primary" type="submit" form="skin-form" disabled=${!ready || !value.trim()}>${t('Uygula')}</${Button}>`}>
    <p class="muted">${t("Skin yalnızca bu sunucuda değişir. Değiştirmeyi sunucudaki SkinsRestorer eklentisi yapar; oyuncunun bir şey kurması gerekmez. Çevrimdışı oyuncunun skin'i girişte uygulanır.")}</p>
    <p>${text}</p>
    ${d?.supported && !file && (job ? html`<${Progress} ...${job} />` : html`<div class="row"><${Button} kind="primary" onClick=${install}>${t('Kur (Modrinth: SkinsRestorer)')}</${Button}></div>`)}
    <form id="skin-form" class="stack" onSubmit=${(e) => { e.preventDefault(); apply(value.trim()); }}>
      <input value=${value} disabled=${!ready} spellcheck=${false} onInput=${(e) => setValue(e.target.value)} placeholder=${t('Oyuncu adı (ör. Notch) ya da skin bağlantısı (https://…png)')} aria-label=${t('Oyuncu adı (ör. Notch) ya da skin bağlantısı (https://…png)')} />
      <div class="row fit"><${Select} aria-label=${t('Kol: otomatik')} disabled=${!ready || !link} value=${arm} onChange=${setArm} options=${[['', t('Kol: otomatik')], ['classic', t('Kol: klasik (4 piksel)')], ['slim', t('Kol: ince (3 piksel)')]]} /></div></form>
    <p class="muted">${t("Oyuncu adı yazarsan o oyuncunun Mojang skin'i kopyalanır. Bağlantı, bir PNG skin dosyasının internetten açılabilen adresi olmalı (ör. NameMC ya da Imgur bağlantısı).")}</p>
  </${Frame}>`;
}

export const skinForm = (s, p) => open((done) => html`<${Form} s=${s} p=${p} done=${done} />`);
