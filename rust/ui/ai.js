// Yapay zeka sağlayıcısı, modeli ve anahtarı; Esplora, oyun içi yapay zeka ve dil sihirbazı kullanır.
import { html, useState } from './vendor/preact.js';
import { call, watch } from './api.js';
import { t } from './i18n.js';
import { Button, Select } from './widgets.js';
import { Frame, error, open } from './dialogs.js';

function Form({ d, done }) {
  const [f, setF] = useState({ provider: d.provider, model: d.model, base_url: d.base_url, key: '' });
  const [saved, setSaved] = useState(d.key);
  const [models, setModels] = useState([]);
  const [msg, setMsg] = useState(null);
  const [busy, setBusy] = useState(false);
  const put = (key) => (e) => setF((o) => ({ ...o, [key]: e.target.value }));
  const usual = (key) => d.providers.find(([k]) => k === key)[2];
  const provider = (v) => {
    setModels([]);
    setF((o) => ({ ...o, provider: v, model: !o.model || o.model === usual(o.provider) ? usual(v) : o.model }));
  };
  const save = async (more) => {
    const r = await call('ai_save', { ...f, ...more });
    setSaved(r.key);
    setF((o) => ({ ...o, key: '' }));
    return r;
  };
  const run = (text, fn) => async () => {
    setBusy(true);
    setMsg(['muted', text]);
    try {
      await save();
      setMsg(['accent', await fn()]);
    } catch (e) {
      setMsg(['danger', e.message]);
    }
    setBusy(false);
  };
  const test = run(t('Test ediliyor…'), async () => {
    const model = await watch(await call('ai_test'), () => {});
    if (model) setF((o) => ({ ...o, model }));
    return t('Bağlantı başarılı.') + (model ? ' ' + t('Eski model kapatılmış; {model} modeline geçildi.', { model }) : '');
  });
  const fetchModels = run(t('Modeller alınıyor…'), async () => {
    const all = await watch(await call('ai_models'), () => {});
    setModels(all);
    setF((o) => (all.length && !all.includes(o.model) ? { ...o, model: all[0] } : o));
    return t('{n} model bulundu.', { n: all.length });
  });
  const ok = () => save().then(() => done(true), (e) => setMsg(['danger', e.message]));
  return html`<${Frame} title=${t('Yapay Zeka Ayarları')} onClose=${() => done()} footer=${html`<${Button} disabled=${busy} onClick=${test}>${t('Bağlantıyı Test Et')}</${Button}><span class="grow"></span>
      <${Button} onClick=${() => done()}>${t('İptal')}</${Button}><${Button} kind="primary" disabled=${busy} onClick=${ok}>${t('Kaydet')}</${Button}>`}>
    <p class="muted">${t('Spypaper bir yapay zeka sağlayıcısı değildir. Sağlayıcıya ve modele kendi hesabınızdan, kendi ücretinizle bağlanırsınız; Spypaper yalnızca bu bağlantıyı kolaylaştırır.')}</p>
    <form class="form" onSubmit=${(e) => { e.preventDefault(); ok(); }}>
      <label for="ai-provider">${t('Sağlayıcı')}</label><${Select} id="ai-provider" value=${f.provider} options=${d.providers.map(([k, n]) => [k, t(n)])} onChange=${provider} />
      <label for="ai-model">${t('Model')}</label><div class="row wrap"><input id="ai-model" class="grow mono" spellcheck=${false} list="ai-models" value=${f.model} onInput=${put('model')} />
        <datalist id="ai-models">${models.map((m) => html`<option key=${m} value=${m} />`)}</datalist><${Button} disabled=${busy} title=${t('Bu anahtarla kullanılabilen modelleri listeler')} onClick=${fetchModels}>${t('Modelleri Getir')}</${Button}></div>
      ${models.length > 0 && html`<span></span><${Select} aria-label=${t('Model')} value=${f.model} options=${models.map((m) => [m, m])} onChange=${(model) => setF((o) => ({ ...o, model }))} />`}
      ${f.provider === 'openai' && html`<label for="ai-base">${t('Sunucu adresi')}</label><input id="ai-base" class="mono" spellcheck=${false} placeholder="https://api.openai.com/v1" value=${f.base_url} onInput=${put('base_url')} />
        <span></span><p class="muted">Ollama: <span class="mono">http://localhost:11434/v1</span></p>`}
      <label for="ai-key">${t('API anahtarı')}</label><div class="row"><input id="ai-key" class="grow mono" type="password" autocomplete="off" placeholder=${saved ? t('Kayıtlı: {k}', { k: saved }) : 'sk-…'} value=${f.key} onInput=${put('key')} />
        ${saved && html`<${Button} kind="danger" onClick=${() => save({ forget: true }).catch((e) => setMsg(['danger', e.message]))}>${t('Sil')}</${Button}>`}</div>
    </form>
    ${msg && html`<p class=${msg[0]} role="status">${msg[1]}</p>`}</${Frame}>`;
}

/** Kaydedildiyse true. */
export async function aiSettings() {
  const d = await call('ai').catch(error);
  return d?.providers && open((done) => html`<${Form} d=${d} done=${done} />`);
}
