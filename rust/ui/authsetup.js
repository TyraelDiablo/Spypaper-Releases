// Panel Doğrulaması: şifre, güvenlik sorusu ve kimlik doğrulama uygulamasını kurma.
import { html, useState } from './vendor/preact.js';
import { call } from './api.js';
import { t } from './i18n.js';
import { Button, Toggle } from './widgets.js';
import { Frame, error, info, open } from './dialogs.js';
import { copy } from './actions.js';

const NAMES = { password: 'Şifre', question: 'Güvenlik sorusu', totp: 'Kimlik doğrulama uygulaması' };

/** Kilidi açan alanlar: şifre (ya da güvenlik sorusu) ve uygulama kodu. */
export function LockFields({ lock, f, put }) {
  const [forgot, setForgot] = useState(!lock.password && !!lock.question);
  const swap = () => {
    setForgot(!forgot);
    put('password')({ target: { value: '' } });
    put('answer')({ target: { value: '' } });
  };
  return html`${forgot ? html`<label class="field">${t(lock.question)}<input autofocus value=${f.answer} autocomplete="off" onInput=${put('answer')} /></label>`
    : lock.password && html`<label class="field">${t('Şifre')}<input autofocus type="password" autocomplete="current-password" value=${f.password} onInput=${put('password')} /></label>`}
    ${lock.totp && html`<label class="field">${t('Doğrulama kodu')}<input autofocus=${!lock.password && !forgot} inputmode="numeric" autocomplete="one-time-code" value=${f.code} onInput=${put('code')} /></label>`}
    ${lock.password && lock.question && html`<${Button} kind="flat" onClick=${swap}>${forgot ? t('Şifreyle aç') : t('Şifremi unuttum')}</${Button}>`}`;
}

function Confirm({ lock, done }) {
  const [f, setF] = useState({ password: '', answer: '', code: '' });
  const put = (k) => (e) => setF((o) => ({ ...o, [k]: e.target.value }));
  return html`<${Frame} title=${t('Panel Doğrulaması')} onClose=${() => done(null)} footer=${html`<${Button} onClick=${() => done(null)}>${t('İptal')}</${Button}>
      <${Button} kind="primary" type="submit" form="auth-now">${t('Tamam')}</${Button}>`}>
    <p class="muted">${t('Değişiklik için önce mevcut doğrulamayı geç.')}</p>
    <form id="auth-now" class="stack" onSubmit=${(e) => { e.preventDefault(); done(f); }}><${LockFields} lock=${lock} f=${f} put=${put} /></form></${Frame}>`;
}

/** Değişiklik yapar; gerekirse geçerli doğrulamayı sorar. Vazgeçilirse null. */
async function change(params) {
  let r = await call('auth_set', params);
  if (r.need) {
    const current = await open((done) => html`<${Confirm} lock=${r.need} done=${done} />`);
    if (!current) return null;
    r = await call('auth_set', { ...params, current });
  }
  return r;
}

function Setup({ first, done }) {
  const [d, setD] = useState(first);
  const [f, setF] = useState({ p1: '', p2: '', question: '', answer: '', code: '' });
  const [totp, setTotp] = useState(null);
  const [msg, setMsg] = useState(null);
  const put = (k) => (e) => setF((o) => ({ ...o, [k]: e.target.value }));
  const run = async (params, said, clear = {}) => {
    try {
      const r = await change(params);
      if (!r) return null;
      setD(r.state);
      setF((o) => ({ ...o, ...clear }));
      setMsg(said && ['accent', said]);
      return r;
    } catch (e) {
      setMsg(['danger', e.message]);
      return null;
    }
  };
  const on = { password: d.lock.password, question: d.has_question, totp: d.lock.totp };
  const remove = (method) => html`<${Button} disabled=${!on[method]} onClick=${() => run({ do: 'remove', method }, t('Kaldırıldı.'))}>${t('Kaldır')}</${Button}>`;
  const password = (e) => {
    e.preventDefault();
    if (f.p1 !== f.p2) return setMsg(['danger', t('Şifreler eşleşmiyor.')]);
    run({ do: 'password', password: f.p1 }, t('Şifre kaydedildi.'), { p1: '', p2: '' });
  };
  const question = (e) => {
    e.preventDefault();
    const known = d.questions.find((q) => t(q) === f.question.trim()); // hazır soru dile göre çevrilsin
    run({ do: 'question', question: known ?? f.question, answer: f.answer }, t('Güvenlik sorusu kaydedildi.'), { question: '', answer: '' });
  };
  const connect = async () => setTotp(await run({ do: 'totp' }));
  const finish = async (e) => {
    e.preventDefault();
    const r = await run({ do: 'totp_code', code: f.code }, t('Kimlik doğrulama uygulaması bağlandı.'), { code: '' });
    if (!r) return;
    setTotp(null);
    const text = r.codes.join('\n');
    copy(text);
    info(t('Kurtarma kodları'), t('Telefonunu kaybedersen bu kodlardan biriyle girebilirsin. Her kod bir kez çalışır. Güvenli bir yere kaydet (panoya da kopyalandı):') + '\n\n' + text);
  };
  const when = (key, v) => run({ do: 'when', on_start: d.on_start, on_sleep: d.on_sleep, [key]: v });
  const names = Object.keys(NAMES).filter((k) => on[k]).map((k) => t(NAMES[k]));
  return html`<${Frame} title=${t('Panel Doğrulaması')} wide onClose=${done} footer=${html`<span class="grow ${msg?.[0] ?? ''}" role="status">${msg && html`<b class=${msg[0]}>${msg[1]}</b>`}</span><${Button} onClick=${() => done()}>${t('Kapat')}</${Button}>`}>
    <p class="muted">${t("Spypaper'ı başkası kullanamasın diye açılışta ve uyku modundan çıkarken doğrulama ister. Şifre ve uygulama kodu birlikte açılırsa ikisi de sorulur; güvenlik sorusu şifreyi unutursan kurtarma yoludur. Sunucuların kendi PIN'leri ayrıca geçerlidir.")}</p>
    <p><b>${names.length ? t('Açık: {list}', { list: names.join(', ') }) : t('Panel doğrulaması kapalı.')}</b></p>
    <form class="stack" onSubmit=${password}><h3>${t('Şifre')}</h3><div class="fields"><input type="password" autocomplete="new-password" placeholder=${t('Yeni şifre')} aria-label=${t('Yeni şifre')} value=${f.p1} onInput=${put('p1')} />
        <input type="password" autocomplete="new-password" placeholder=${t('Yeni şifre tekrar')} aria-label=${t('Yeni şifre tekrar')} value=${f.p2} onInput=${put('p2')} /></div>
      <div class="row wrap"><${Button} kind="primary" type="submit" disabled=${!f.p1}>${t('Şifreyi Kaydet')}</${Button}>${remove('password')}<span class="muted">${t('En az {n} karakter, en az bir harf ve bir rakam.', { n: d.min })}</span></div></form>
    <form class="stack" onSubmit=${question}><h3>${t('Güvenlik sorusu')}</h3><div class="fields"><input list="auth-q" placeholder=${t('Güvenlik sorusu')} aria-label=${t('Güvenlik sorusu')} value=${f.question} onInput=${put('question')} />
        <datalist id="auth-q">${d.questions.map((q) => html`<option key=${q} value=${t(q)} />`)}</datalist>
        <input autocomplete="off" placeholder=${t('Cevap')} aria-label=${t('Cevap')} value=${f.answer} onInput=${put('answer')} /></div>
      <div class="row wrap"><${Button} kind="primary" type="submit" disabled=${!f.question.trim()}>${t('Soruyu Kaydet')}</${Button}>${remove('question')}</div>
      <p class="muted">${t('Büyük-küçük harf ve fazladan boşluk fark etmez. Cevabı başkalarının bilemeyeceği bir soru seç.')}</p></form>
    <div class="stack"><h3>${t('Kimlik doğrulama uygulaması')}</h3><p class="muted">${t('Google Authenticator, Microsoft Authenticator, Aegis gibi bir uygulamayla 6 haneli kod. İnternet gerekmez.')}</p>
      ${totp ? html`<form class="totp" onSubmit=${finish}>${totp.qr ? html`<img width="200" height="200" alt="QR" src=${'data:image/svg+xml,' + encodeURIComponent(totp.qr)} />` : html`<p>${t('QR gösterilemiyor; anahtarı elle gir.')}</p>`}
          <div class="stack"><p>${t('Uygulamayla QR kodu tara ya da anahtarı elle gir, sonra uygulamanın gösterdiği kodu yaz.')}</p><p class="mono select">${t('Anahtar: {k}', { k: totp.secret.match(/.{1,4}/g).join(' ') })}</p>
            <div class="row"><input autofocus inputmode="numeric" autocomplete="one-time-code" maxlength="7" placeholder="123456" aria-label=${t('Doğrulama kodu')} value=${f.code} onInput=${put('code')} /><${Button} kind="primary" type="submit">${t('Doğrula ve Aç')}</${Button}></div></div></form>`
        : html`<div class="row wrap"><${Button} kind="primary" onClick=${connect}>${t('Uygulamayı Bağla')}</${Button}>${remove('totp')}</div>`}</div>
    <div class="stack"><h3>${t('Ne zaman sorulsun')}</h3><${Toggle} label=${t('Spypaper açılırken')} checked=${d.on_start} onChange=${(v) => when('on_start', v)} />
      <${Toggle} label=${t("Uyku modundan çıkarken (uyku PIN'inin yerine)")} checked=${d.on_sleep} onChange=${(v) => when('on_sleep', v)} /></div>
  </${Frame}>`;
}

export async function authSetup() {
  const first = await call('auth').catch(error);
  if (first?.questions) await open((done) => html`<${Setup} first=${first} done=${done} />`);
}
