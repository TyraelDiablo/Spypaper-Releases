// Notlar: her sunucu için kullanıcının kendi notları.
import { html, useEffect, useRef, useState } from '../vendor/preact.js';
import { call } from '../api.js';
import { t } from '../i18n.js';
import { Card } from '../widgets.js';
import { error } from '../dialogs.js';

export function NotesPage({ s }) {
  const [text, setText] = useState(null);
  const [state, setState] = useState('');
  const pending = useRef(null);
  const save = async () => {
    if (!pending.current) return;
    const { value, timer } = pending.current;
    clearTimeout(timer);
    pending.current = null;
    await call('server.set_notes', { server: s.id, text: value });
    setState(t('Kaydedildi · {time}', { time: new Date().toTimeString().slice(0, 5) }));
  };
  useEffect(() => {
    call('server.notes', { server: s.id }).then((v) => setText(v || ''), error);
    return () => save().catch(error); // sayfadan çıkarken bekleyen yazı kaybolmasın
  }, [s.id]);
  const input = (e) => {
    clearTimeout(pending.current?.timer);
    pending.current = { value: e.target.value, timer: setTimeout(() => save().catch(error), 800) };
    setText(e.target.value);
    setState(t('Yazılıyor…'));
  };
  return html`<${Card} class="fill" title=${t('Sunucu Notları')} sub=${t("Yazdıkların kendiliğinden kaydedilir. Parola yazma: config.json'da düz metin durur.")}
    actions=${html`<span class="muted" role="status">${state}</span>`}>
    <textarea class="grow" value=${text ?? ''} disabled=${text === null} maxlength="100000" onInput=${input} aria-label=${t('Sunucu Notları')}
      placeholder=${t('Örn. eklenti ayarları, yapılacaklar, oyuncularla ilgili notlar…')}></textarea></${Card}>`;
}
